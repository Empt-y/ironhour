//! Aircraft that live at airfields, from `JetAIUpdate.cpp`: taxiing, taking
//! off, landing, reloading and returning to base.
//!
//! A `JetAIUpdate` unit is an ordinary AI unit with extra states around its
//! flights ([`JetState`], entered as [`AiState::Jet`]) and a second locomotor
//! for the ground. An order given on the ground is kept until the aircraft is
//! in the air; one that uses up its return-to-base weapons flies home, waits
//! for the runway, lands, taxis to its place, turns and reloads. Without an
//! airfield it circles, losing health, until it finds one.
//!
//! These units are always aircraft to the rest of the simulation (they never
//! path on the ground or take part in traffic), and their locomotor runs once a
//! frame, here, toward [`LocoGoal`], as `AIUpdateInterface::doLocomotor` does.
//!
//! Not ported: aircraft carriers (`FlightDeckBehavior`), countermeasures, the
//! detour around tall buildings (`getAircraftPath`), the lock-on cursor, and
//! the wheel screech, low-fuel voice and afterburner sounds.
use crate::{
    SimError, Simulation,
    ai::{AiState, Outcome},
    attack::Ret,
    locomotion::{Body, LocoState},
    templates::{Locomotor, Template},
    terrain::Waypoint,
};
use std::collections::VecDeque;

/// `HOW_OFTEN_TO_CHECK` for a new airfield while circling.
const CHECK_AIRFIELD: u32 = 30;
const NORMAL: &str = "SET_NORMAL";
const TAXIING: &str = "SET_TAXIING";

/// `JetAIUpdateModuleData`.
#[derive(Clone, Debug, PartialEq)]
pub struct JetData {
    pub out_of_ammo_damage: f32,
    pub needs_runway: bool,
    pub keeps_space: bool,
    pub takeoff_pause: u32,
    pub min_height: f32,
    pub parking_offset: f32,
    pub sneaky_offset: f32,
    pub attack_set: String,
    pub attack_persist: u32,
    pub miss_persist: u32,
    pub return_set: String,
    pub lockon_time: u32,
    pub idle_return: u32,
    /// `KINDOF_PRODUCED_AT_HELIPAD`.
    pub helipad: bool,
}
impl JetData {
    pub fn of(t: &Template) -> Option<Self> {
        let m = t.modules.iter().find(|m| m.class == "JetAIUpdate")?;
        let mut d = Self {
            out_of_ammo_damage: 0.0,
            needs_runway: true,
            keeps_space: true,
            takeoff_pause: 0,
            min_height: 0.0,
            parking_offset: 0.0,
            sneaky_offset: 0.0,
            attack_set: NORMAL.into(),
            attack_persist: 0,
            miss_persist: 0,
            return_set: NORMAL.into(),
            lockon_time: 0,
            idle_return: 0,
            helipad: t.has_kind("PRODUCED_AT_HELIPAD"),
        };
        for f in m.block.fields() {
            let v = f.values();
            let num = || {
                v.first()
                    .and_then(|s| ih_ini::values::scan_real(s.trim_end_matches('%').as_bytes()).ok())
                    .unwrap_or(0.0)
            };
            let frames = || crate::death::duration(num());
            let yes = || v.first().is_some_and(|s| s.eq_ignore_ascii_case("yes"));
            let set = || v.first().map_or(NORMAL.into(), |s| s.to_ascii_uppercase());
            match f.name.as_str() {
                "OutOfAmmoDamagePerSecond" => d.out_of_ammo_damage = num() / 100.0,
                "NeedsRunway" => d.needs_runway = yes(),
                "KeepsParkingSpaceWhenAirborne" => d.keeps_space = yes(),
                "TakeoffPause" => d.takeoff_pause = frames(),
                "MinHeight" => d.min_height = num(),
                "ParkingOffset" => d.parking_offset = num(),
                "SneakyOffsetWhenAttacking" => d.sneaky_offset = num(),
                "AttackLocomotorType" => d.attack_set = set(),
                "AttackLocomotorPersistTime" => d.attack_persist = frames(),
                "AttackersMissPersistTime" => d.miss_persist = frames(),
                "ReturnForAmmoLocomotorType" => d.return_set = set(),
                "LockonTime" => d.lockon_time = frames(),
                "ReturnToBaseIdleTime" => d.idle_return = frames(),
                _ => {}
            }
        }
        Some(d)
    }
}

/// `JetAIStateType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum JetState {
    TaxiFromHangar = 1001,
    TakeoffClearance = 1002,
    TaxiToTakeoff = 1003,
    PauseBeforeTakeoff = 1004,
    TakingOff = 1005,
    LandingClearance = 1006,
    Landing = 1007,
    TaxiFromLanding = 1008,
    Orient = 1009,
    Reload = 1010,
    Returning = 1011,
    ReturnToDeadAirfield = 1012,
    CirclingDeadAirfield = 1013,
}

/// `LocoGoalType` with its data; it stays until changed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LocoGoal {
    #[default]
    None,
    /// `POSITION_EXPLICIT`.
    Point([f32; 3]),
    /// `POSITION_ON_PATH`: along `Jet::path`.
    Path,
    Angle(f32),
}

/// An order kept for later (`AICommandParmsStorage`).
#[derive(Clone, Debug, PartialEq)]
pub enum JetCommand {
    Idle,
    Move {
        target: [f32; 2],
        state: AiState,
        remaining: Vec<[f32; 2]>,
    },
    Attack {
        victim: Option<u32>,
        position: [f32; 3],
    },
    Guard([f32; 2]),
    /// `AICMD_ENTER` and `AICMD_GET_REPAIRED`: land at an airfield.
    Land(u32),
    // The rest only helicopters keep (`chinook`).
    Evacuate,
    Enter {
        target: u32,
        from_ai: bool,
    },
    Dock {
        dock: u32,
        from_ai: bool,
    },
    Face {
        position: Option<[f32; 2]>,
        object: Option<u32>,
    },
    CombatDrop {
        target: Option<u32>,
        position: [f32; 2],
    },
}
impl JetCommand {
    pub(crate) fn hash(&self, h: &mut crate::state_hash::StateHash) {
        let command = match self {
            JetCommand::Idle => 0,
            JetCommand::Move { .. } => 1,
            JetCommand::Attack { .. } => 2,
            JetCommand::Guard(_) => 3,
            JetCommand::Land(_) => 4,
            JetCommand::Evacuate => 5,
            JetCommand::Enter { .. } => 6,
            JetCommand::Dock { .. } => 7,
            JetCommand::Face { .. } => 8,
            JetCommand::CombatDrop { .. } => 9,
        };
        h.u32(command);
        match self {
            JetCommand::Idle | JetCommand::Evacuate => {}
            JetCommand::Move { target, remaining, .. } => {
                for v in std::iter::once(target).chain(remaining).flatten() {
                    h.float(*v);
                }
            }
            JetCommand::Attack { victim, position } => {
                h.u32(victim.unwrap_or(0));
                for v in position {
                    h.float(*v);
                }
            }
            JetCommand::Guard(p) => {
                h.float(p[0]);
                h.float(p[1]);
            }
            JetCommand::Land(id) => h.u32(*id),
            JetCommand::Enter { target: id, from_ai } | JetCommand::Dock { dock: id, from_ai } => {
                h.u32(*id);
                h.u32(u32::from(*from_ai));
            }
            JetCommand::Face { position, object: target } => {
                h.u32(target.unwrap_or(0));
                for v in position.unwrap_or_default() {
                    h.float(v);
                }
            }
            JetCommand::CombatDrop { target, position } => {
                h.u32(target.unwrap_or(0));
                h.float(position[0]);
                h.float(position[1]);
            }
        }
    }
}

/// `JetAIUpdate` state.
#[derive(Clone, Debug, PartialEq)]
pub struct Jet {
    pub data: JetData,
    /// `getProducerID`: the home airfield (0 for none).
    pub producer: u32,
    pub state: Option<JetState>,
    /// `HAS_PRODUCER_LOCATION` and `m_producerLocation`.
    pub located: bool,
    pub producer_location: [f32; 3],
    /// `ALLOW_AIR_LOCO`: in the air, or allowed to be.
    pub allow_air: bool,
    pub takeoff: bool,
    pub landing: bool,
    pub taxi: bool,
    pub allow_circling: bool,
    /// `USE_SPECIAL_RETURN_LOCO`.
    pub special_return: bool,
    /// `ALLOW_INTERRUPT_AND_RESUME_OF_CUR_STATE_FOR_RELOAD`.
    pub resume: bool,
    /// `HAS_PENDING_COMMAND`: `command` waits for the aircraft to fly.
    pub pending: bool,
    /// `m_mostRecentCommand`.
    pub command: JetCommand,
    pub attack_loco_until: u32,
    pub miss_until: u32,
    pub untargetable_until: u32,
    pub return_frame: u32,
    pub targeted_by: Vec<u32>,
    /// `m_landingPosForHelipadStuff`.
    pub landing_pos: [f32; 3],
    /// The current locomotor set, and its runtime settings.
    pub set: String,
    pub max_lift: f32,
    pub max_speed: f32,
    pub precise_z: bool,
    pub ultra_accurate: bool,
    pub goal: LocoGoal,
    /// The path being flown, from its last passed point.
    pub path: Vec<[f32; 3]>,
    /// `getPathExtraDistance`.
    pub extra: f32,
    /// The points of a take-off or landing still ahead, and the current one.
    pub legs: VecDeque<[f32; 3]>,
    /// Timers of the current state (`m_when`, `m_whenTransfer`, `m_reloadTime`,
    /// `m_reloadDoneFrame`, `m_checkAirfield`).
    pub when: u32,
    pub transfer: u32,
    pub waited: bool,
    pub reload_time: u32,
    pub afterburner: bool,
    /// `OBJECT_STATUS_AIRBORNE_TARGET`.
    pub airborne: bool,
}
impl Jet {
    pub fn new(data: JetData) -> Self {
        Self {
            data,
            producer: 0,
            state: None,
            located: false,
            producer_location: [0.0; 3],
            allow_air: false,
            takeoff: false,
            landing: false,
            taxi: false,
            allow_circling: false,
            special_return: false,
            resume: false,
            pending: false,
            command: JetCommand::Idle,
            attack_loco_until: 0,
            miss_until: 0,
            untargetable_until: 0,
            return_frame: 0,
            targeted_by: Vec::new(),
            landing_pos: [0.0; 3],
            set: NORMAL.into(),
            max_lift: f32::MAX,
            max_speed: f32::MAX,
            precise_z: false,
            ultra_accurate: false,
            goal: LocoGoal::None,
            path: Vec::new(),
            extra: 0.0,
            legs: VecDeque::new(),
            when: 0,
            transfer: 0,
            waited: false,
            reload_time: 0,
            afterburner: false,
            airborne: false,
        }
    }
    pub(crate) fn hash(&self, h: &mut crate::state_hash::StateHash) {
        h.u32(self.producer);
        h.u32(self.state.map_or(0, |s| s as u32));
        for (i, f) in [
            self.located,
            self.allow_air,
            self.takeoff,
            self.landing,
            self.taxi,
            self.allow_circling,
            self.special_return,
            self.resume,
            self.pending,
            self.precise_z,
            self.ultra_accurate,
            self.waited,
            self.airborne,
        ]
        .into_iter()
        .enumerate()
        {
            h.u32((i as u32) << 1 | u32::from(f));
        }
        for v in [
            self.attack_loco_until,
            self.miss_until,
            self.untargetable_until,
            self.return_frame,
            self.when,
            self.transfer,
            self.reload_time,
        ] {
            h.u32(v);
        }
        h.text(&self.set);
        h.float(self.max_lift);
        h.float(self.max_speed);
        h.float(self.extra);
        let (kind, data) = match self.goal {
            LocoGoal::None => (0, [0.0; 3]),
            LocoGoal::Point(p) => (1, p),
            LocoGoal::Path => (2, [0.0; 3]),
            LocoGoal::Angle(a) => (3, [a, 0.0, 0.0]),
        };
        h.u32(kind);
        for v in data.iter().chain(&self.landing_pos).chain(&self.producer_location) {
            h.float(*v);
        }
        for p in self.path.iter().chain(&self.legs) {
            for v in p {
                h.float(*v);
            }
        }
        self.command.hash(h);
        for id in &self.targeted_by {
            h.u32(*id);
        }
    }
    /// The next state (`defineState`); `None` is `AI_IDLE`.
    fn next(&self, from: JetState, success: bool) -> Option<JetState> {
        use JetState::*;
        match (from, success) {
            (Returning, true) => Some(LandingClearance),
            (Returning, false) | (ReturnToDeadAirfield, false) => Some(ReturnToDeadAirfield),
            (ReturnToDeadAirfield, true) => Some(CirclingDeadAirfield),
            (_, false) => None,
            (TakeoffClearance, _) if self.data.needs_runway => Some(TaxiToTakeoff),
            (TakeoffClearance, _) => Some(TakingOff),
            (TaxiToTakeoff, _) => Some(PauseBeforeTakeoff),
            (PauseBeforeTakeoff, _) => Some(TakingOff),
            (LandingClearance, _) if self.data.needs_runway => Some(Landing),
            (LandingClearance, _) => Some(Orient),
            (Landing, _) if self.data.needs_runway => Some(TaxiFromLanding),
            (Landing, _) => Some(Reload),
            (TaxiFromLanding, _) => Some(Orient),
            (TaxiFromHangar, _) if self.data.needs_runway => Some(Orient),
            (Orient, _) if self.data.needs_runway => Some(Reload),
            (Orient, _) => Some(Landing),
            _ => None,
        }
    }
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    ih_math::length([a[0] - b[0], a[1] - b[1]])
}

/// `Path::computeFlightDistToGoal`: how far along the path is still ahead, and
/// the point to fly at. Points already passed are dropped.
fn flight_dist(path: &mut Vec<[f32; 3]>, pos: [f32; 3]) -> (f32, [f32; 3]) {
    let mut goal = path.first().copied().unwrap_or(pos);
    let (mut distance, mut passed, mut searching) = (0.0, 0, true);
    for i in 1..path.len() {
        let (from, to) = (path[i - 1], path[i]);
        if searching {
            goal = to;
        }
        let along = ih_math::normalized([to[0] - from[0], to[1] - from[1]]);
        let dot = (to[0] - pos[0]) * along[0] + (to[1] - pos[1]) * along[1];
        if dot >= 0.0 {
            distance += dot;
            searching = false;
        } else if searching {
            passed = i;
        }
    }
    // The last point stays, as the current node with nothing after it.
    path.drain(..passed);
    (distance, goal)
}

/// The distance left along a path from its point nearest `pos`
/// (`computePointOnPath`).
fn along_dist(path: &[[f32; 3]], pos: [f32; 3]) -> f32 {
    let (mut total, mut best, mut at) = (0.0, f32::MAX, 0.0);
    for w in path.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
        let (len, dir) = (ih_math::length(d), ih_math::normalized(d));
        let t = ((pos[0] - w[0][0]) * dir[0] + (pos[1] - w[0][1]) * dir[1]).clamp(0.0, len);
        let off = ih_math::length([w[0][0] + dir[0] * t - pos[0], w[0][1] + dir[1] * t - pos[1]]);
        if off < best {
            best = off;
            at = total + t;
        }
        total += len;
    }
    total - at
}

/// `intersectInfiniteLine2D`.
fn intersect_lines(a: [f32; 3], ao: f32, c: [f32; 3], co: f32) -> Option<[f32; 2]> {
    let b = [a[0] + ih_math::cos(ao), a[1] + ih_math::sin(ao)];
    let d = [c[0] + ih_math::cos(co), c[1] + ih_math::sin(co)];
    let denom = (b[0] - a[0]) * (d[1] - c[1]) - (b[1] - a[1]) * (d[0] - c[0]);
    if denom == 0.0 {
        return None;
    }
    let r = ((a[1] - c[1]) * (d[0] - c[0]) - (a[0] - c[0]) * (d[1] - c[1])) / denom;
    Some([a[0] + r * (b[0] - a[0]), a[1] + r * (b[1] - a[1])])
}

impl Simulation {
    pub(crate) fn jet(&self, id: u32) -> Option<&Jet> {
        self.objects.get(&id)?.jet.as_deref()
    }
    fn jet_ref(&self, id: u32) -> &Jet {
        self.jet(id).expect("a JetAIUpdate unit")
    }
    fn jet_mut(&mut self, id: u32) -> &mut Jet {
        self.objects.get_mut(&id).and_then(|o| o.jet.as_deref_mut()).expect("a JetAIUpdate unit")
    }
    fn home(&self, id: u32) -> Option<u32> {
        self.airfield(self.jet_ref(id).producer)
    }

    /// The locomotor an object uses now: aircraft change theirs with
    /// `chooseLocomotorSet`, everything else keeps its normal one.
    pub fn active_locomotor(&self, o: &crate::simulation::Object) -> Option<&Locomotor> {
        let t = &self.templates.objects[&o.template];
        let set = match (&o.jet, &o.chinook) {
            (Some(j), _) => t.locomotor_sets.get(&j.set),
            (_, Some(c)) if c.taxi => t.locomotor_sets.get(TAXIING),
            _ => None,
        };
        let set = set.map(String::as_str);
        set.or_else(|| t.locomotor()).and_then(|n| self.templates.locomotors.get(n))
    }

    /// The locomotor with its runtime limits (`setMaxLift`, `setMaxSpeed`,
    /// `setUsePreciseZPos`, `setUltraAccurate`, and those of a crash).
    fn flight_locomotor(&self, id: u32) -> Option<Locomotor> {
        let o = &self.objects[&id];
        let mut l = self.active_locomotor(o)?.clone();
        if let Some(j) = o.jet.as_ref().filter(|_| !o.dead) {
            l.lift = l.lift.min(j.max_lift);
            l.speed = l.speed.min(j.max_speed);
            l.precise_z = j.precise_z;
            l.ultra_accurate = j.ultra_accurate;
            if l.ultra_accurate {
                // getMaxTurnRate
                l.turn_rate *= 2.0;
            }
        }
        if let Some(c) = &o.crash {
            l.lift = l.lift.min(c.max_lift);
            l.turn_rate = l.turn_rate.min(c.max_turn);
            l.braking = l.braking.min(c.max_braking);
        }
        Some(l)
    }

    /// `JetAIUpdate::chooseLocomotorSet`.
    fn jet_choose_set(&mut self, id: u32, wanted: &str) {
        let j = self.jet_ref(id);
        let set = if !j.allow_air {
            TAXIING
        } else if j.attack_loco_until != 0 {
            &j.data.attack_set
        } else if j.special_return {
            &j.data.return_set
        } else {
            wanted
        };
        if set == j.set {
            return;
        }
        let set = set.to_string();
        let t = &self.templates.objects[&self.objects[&id].template];
        let Some(l) = t.locomotor_sets.get(&set).and_then(|n| self.templates.locomotors.get(n)).cloned() else {
            return;
        };
        // A new Locomotor.
        let loco = LocoState::new(&l, self.frame, &mut self.rng);
        let o = self.objects.get_mut(&id).unwrap();
        o.loco = loco;
        let j = o.jet.as_mut().unwrap();
        j.set = set;
        j.max_lift = f32::MAX;
        j.max_speed = f32::MAX;
        j.precise_z = false;
        j.ultra_accurate = false;
    }

    /// `JetAIUpdate::setLocomotorGoalNone`: on the runway, straight on instead.
    pub(crate) fn jet_goal_none(&mut self, id: u32) {
        let Some(o) = self.objects.get_mut(&id) else { return };
        let (p, angle) = (o.position, o.angle);
        let Some(j) = o.jet.as_mut() else { return };
        j.goal = if (j.takeoff || j.landing) && j.allow_air && !j.allow_circling {
            LocoGoal::Point([p[0] + ih_math::cos(angle) * 1000.0, p[1] + ih_math::sin(angle) * 1000.0, p[2]])
        } else {
            LocoGoal::None
        };
    }
    /// `setLocomotorGoalPositionExplicit`.
    pub(crate) fn jet_goal_point(&mut self, id: u32, p: [f32; 3]) {
        self.jet_mut(id).goal = LocoGoal::Point(p);
    }
    /// `setLocomotorGoalOrientation`.
    pub(crate) fn jet_goal_angle(&mut self, id: u32, angle: f32) {
        self.jet_mut(id).goal = LocoGoal::Angle(angle);
    }
    /// `friend_setPath`, from where the aircraft is.
    fn jet_set_path(&mut self, id: u32, points: impl IntoIterator<Item = [f32; 3]>, extra: f32) {
        self.jet_goal_none(id);
        let pos = self.objects[&id].position;
        let j = self.jet_mut(id);
        j.path = std::iter::once(pos).chain(points).collect();
        j.extra = extra;
    }

    /// `AIInternalMoveToState::update`: true once the path has been flown.
    fn jet_follow(&mut self, id: u32) -> bool {
        let close = self
            .active_locomotor(&self.objects[&id])
            .map_or((1.0, false), |l| (l.close_enough_dist, l.close_enough_3d));
        let pos = self.objects[&id].position;
        let j = self.jet_mut(id);
        j.goal = LocoGoal::Path;
        let last = j.path.last().copied().unwrap_or(pos);
        let straight = dist2(pos, last);
        let left = if close.1 {
            ih_math::sqrt(straight * straight + (pos[2] - last[2]).powi(2))
        } else if j.taxi {
            // getTreatAsAircraftForLocoDistToGoal is false while taxiing.
            let d = along_dist(&j.path, pos);
            if d < crate::navigation::CELL { straight } else { d.max(straight) }
        } else {
            flight_dist(&mut j.path, pos).0.min(straight)
        };
        left < close.0
    }

    /// `drive` for a `JetAIUpdate` unit: an ordinary move, along `Object::path`.
    pub(crate) fn jet_drive(&mut self, id: u32) {
        let o = &self.objects[&id];
        let Some(target) = o.target else { return };
        // setPathExtraDistance, as in `steer`.
        let extra = match o.ai.remaining.front() {
            Some(n) if o.ai.state == AiState::FollowPath => {
                ih_math::length([n[0] - target[0], n[1] - target[1]])
                    + if o.ai.remaining.len() > 1 { 4.0 * crate::navigation::CELL } else { 0.0 }
            }
            _ => 0.0,
        };
        let points: Vec<[f32; 3]> =
            o.path.iter().map(|w| [w.position[0], w.position[1], self.grid.height_at(&self.map, *w)]).collect();
        let j = self.jet_mut(id);
        j.path = points;
        j.extra = extra;
        if self.jet_follow(id) {
            let o = self.objects.get_mut(&id).unwrap();
            o.path.clear();
            o.target = None;
            if o.ai.state == AiState::MoveTo {
                self.jet_goal_none(id);
            }
        }
    }

    /// `AIUpdateInterface::doLocomotor`.
    fn jet_locomotor(&mut self, id: u32) {
        let Some(l) = self.flight_locomotor(id) else { return };
        let goal = self.jet(id).filter(|_| !self.objects[&id].dead).map_or(LocoGoal::None, |j| j.goal);
        self.run_locomotor(id, &l, goal);
    }
    /// One frame of a locomotor towards a goal.
    pub(crate) fn run_locomotor(&mut self, id: u32, l: &Locomotor, goal: LocoGoal) {
        let o = &self.objects[&id];
        let z = self.heights_at(id);
        let radii = {
            let t = &self.templates.objects[&o.template];
            (t.number("GeometryMajorRadius", 5.0) * t.number("Scale", 1.0), t.collision_radius())
        };
        let frame = self.frame;
        let o = self.objects.get_mut(&id).unwrap();
        // Locomotor::setPhysicsOptions
        o.physics.extra_friction = l.extra_2d_friction + if l.ultra_accurate { 0.5 } else { 0.0 };
        o.physics.stick_to_ground = l.stick_to_ground;
        o.physics.airborne_friction = l.apply_2d_friction_when_airborne;
        let pos = o.position;
        let mut body = Body {
            position: &mut o.position,
            angle: &mut o.angle,
            physics: &mut o.physics,
            loco: &mut o.loco,
            major_radius: radii.0,
            bounding_radius: radii.1,
            frame,
        };
        let anywhere = |_: [f32; 2]| true;
        let slide = match goal {
            LocoGoal::None => {
                body.maintain_current_position(l, z);
                [0.0; 2]
            }
            LocoGoal::Point(p) => body.move_towards_position(l, p, 0.0, l.speed, &mut false, &anywhere, false, z),
            LocoGoal::Path => {
                let j = o.jet.as_mut().unwrap();
                let (left, to) = flight_dist(&mut j.path, pos);
                body.move_towards_position(l, to, left + j.extra, l.speed, &mut false, &anywhere, false, z)
            }
            LocoGoal::Angle(a) => {
                body.turn_to_angle(l, a, z);
                [0.0; 2]
            }
        };
        // Pivot turns move the body along with the slide, as in `steer`.
        let turned = [o.position[0] - pos[0], o.position[1] - pos[1]];
        o.position[0] = pos[0];
        o.position[1] = pos[1];
        o.slide = [slide[0] + turned[0], slide[1] + turned[1]];
        let airborne = pos[2] - z.ground > l.airborne_targeting_height;
        if let Some(j) = o.jet.as_mut() {
            j.airborne = airborne;
        }
    }

    /// `doLocomotor` for the dead: only a locomotor that works when dead.
    pub(crate) fn dead_locomotor(&mut self, id: u32) {
        let works = self.active_locomotor(&self.objects[&id]).is_some_and(|l| l.works_when_dead);
        if works && !self.objects[&id].disabled.any() {
            self.jet_locomotor(id);
        }
    }

    /// `isOutOfSpecialReloadAmmo`: every return-to-base weapon is empty.
    pub(crate) fn out_of_base_ammo(&mut self, id: u32) -> bool {
        let now = self.frame;
        let templates = self.templates.clone();
        let mut any = false;
        for w in self.objects.get_mut(&id).unwrap().weapon_set.weapons.iter_mut().flatten() {
            if templates.weapons.get(&w.template).is_some_and(|t| t.return_to_base) {
                any = true;
                if w.status(now) != crate::weapons::Status::OutOfAmmo {
                    return false;
                }
            }
        }
        any
    }

    /// `findSuitableAirfield`: the closest allied one with a place, which it takes.
    fn suitable_airfield(&mut self, id: u32) -> Option<u32> {
        let pos = self.objects[&id].position;
        let mut fields: Vec<(f32, u32)> = self
            .objects
            .values()
            .filter(|o| {
                o.id != id
                    && self.airfield(o.id).is_some()
                    && !self.under_construction(o.id)
                    && self.relationship(id, o.id) == crate::weapons::Relationship::Allies
            })
            .map(|o| (dist2(o.position, pos), o.id))
            .collect();
        fields.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        fields.into_iter().map(|(_, f)| f).find(|f| self.reserve_space(*f, id, 0.0).is_some())
    }

    /// `getProducerLocation`: on first use, whether the aircraft starts parked.
    fn jet_locate(&mut self, id: u32) {
        if self.jet_ref(id).located {
            return;
        }
        let producer = self.jet_ref(id).producer;
        let at = self.objects.get(&producer).unwrap_or(&self.objects[&id]).position;
        let parked = self.airfield(producer).is_some_and(|f| self.has_reserved_space(f, id));
        let j = self.jet_mut(id);
        j.producer_location = at;
        j.located = true;
        j.allow_air = !parked;
        self.jet_choose_set(id, NORMAL);
    }

    /// `JetAIUpdate::update`: every frame.
    pub(crate) fn jet_update(&mut self, id: u32) {
        if self.objects[&id].ai.dead {
            self.update_dead(id);
            return;
        }
        if self.objects[&id].disabled.any() {
            return;
        }
        self.jet_locate(id);
        self.jet_prepare(id);
        self.update_ai_inner(id);
        if self.objects.get(&id).is_some_and(|o| !o.ai.dead) {
            self.jet_locomotor(id);
        }
    }

    /// The part of `JetAIUpdate::update` before the AI update proper.
    fn jet_prepare(&mut self, id: u32) {
        let now = self.frame;
        let home = self.home(id);
        let state = self.objects[&id].ai.state;
        let reloading = self.jet_ref(id).state == Some(JetState::Reload);
        if state == AiState::Idle || reloading {
            if let Some(home) = home {
                let j = self.jet_ref(id);
                let healthy = self.objects[&id].health.as_ref().is_none_or(|h| h.current == h.max);
                if !j.allow_air && !j.pending && j.data.helipad && healthy {
                    // Repaired: helicopters do not stay on the ground.
                    self.set_healee(home, id, false);
                    self.jet_mut(id).allow_air = true;
                    self.set_jet_state(id, JetState::TakeoffClearance);
                } else {
                    let parked = !j.allow_air;
                    self.set_healee(home, id, parked);
                }
            }
            let empty = self.out_of_base_ammo(id);
            let reloading = self.jet_ref(id).state == Some(JetState::Reload);
            let j = self.jet_mut(id);
            if empty && j.allow_air {
                j.return_frame = 0;
                j.special_return = true;
                self.prune_targeters(id);
                self.set_jet_state(id, JetState::Returning);
            } else if j.pending && !reloading {
                j.return_frame = 0;
                j.pending = false;
                let command = j.command.clone();
                self.jet_run(id, command);
            } else if j.return_frame != 0 && now >= j.return_frame && j.allow_air {
                j.return_frame = 0;
                j.special_return = false;
                self.set_jet_state(id, JetState::Returning);
            } else if j.return_frame == 0 && j.data.idle_return > 0 && j.allow_air {
                j.return_frame = now + j.data.idle_return;
            }
        } else {
            if let Some(home) = home {
                self.set_healee(home, id, false);
            }
            self.jet_mut(id).return_frame = 0;
            let j = self.jet_ref(id);
            if j.resume && j.allow_air && self.out_of_base_ammo(id) {
                // The guard goes on after reloading.
                let j = self.jet_mut(id);
                j.special_return = true;
                j.pending = true;
                j.resume = false;
                self.set_jet_state(id, JetState::Returning);
            }
        }
        let attacking = self.objects[&id].ai.attack.is_some();
        let j = self.jet_mut(id);
        if attacking {
            j.attack_loco_until = now + j.data.attack_persist;
            j.miss_until = now + j.data.miss_persist;
        }
        for until in [&mut j.attack_loco_until, &mut j.miss_until, &mut j.untargetable_until] {
            if *until != 0 && now >= *until && !attacking {
                *until = 0;
            }
        }
        if j.attack_loco_until != 0 || j.special_return {
            // jet_choose_set picks the attack or return set.
            self.jet_choose_set(id, NORMAL);
        }
    }

    /// Carries out a kept order.
    pub(crate) fn jet_run(&mut self, id: u32, command: JetCommand) {
        let r = match command {
            JetCommand::Idle => {
                self.jet_order(id, JetCommand::Idle);
                Ok(())
            }
            JetCommand::Move { target, state, remaining } => self.begin_move(id, target, state, remaining.into()),
            JetCommand::Attack { victim, position } => {
                if victim.is_some_and(|v| self.objects.get(&v).is_none_or(|o| o.dead)) {
                    // The victim died while the aircraft took off.
                    return;
                }
                self.begin_attack(id, victim, position)
            }
            JetCommand::Guard(p) => self.begin_guard(id, p),
            JetCommand::Land(field) => {
                self.jet_order(id, JetCommand::Land(field));
                Ok(())
            }
            // Never given to a jet.
            JetCommand::Evacuate
            | JetCommand::Enter { .. }
            | JetCommand::Dock { .. }
            | JetCommand::Face { .. }
            | JetCommand::CombatDrop { .. } => Ok(()),
        };
        if let Err(e) = r {
            self.events.push(format!("frame {}: aircraft {id}: {e}", self.frame));
        }
    }

    /// `JetAIUpdate::aiDoCommand`: true when the order was kept, replaced or
    /// ignored; false when the caller should carry it out now.
    pub(crate) fn jet_order(&mut self, id: u32, command: JetCommand) -> bool {
        if self.chinook(id).is_some() {
            return self.chinook_order(id, command);
        }
        if self.jet(id).is_none() || self.objects[&id].ai.dead {
            return false;
        }
        self.jet_locate(id);
        let idle = command == JetCommand::Idle;
        let j = self.jet_mut(id);
        j.command = command.clone();
        if j.takeoff || j.landing || (idle && j.state == Some(JetState::Reload)) {
            j.pending = true;
            return true;
        }
        if idle && j.airborne && !j.data.helipad {
            // clear(): the current order ends here.
            self.objects.get_mut(&id).unwrap().ai.cmd_from_ai = true;
            self.set_jet_state(id, JetState::Returning);
            return true;
        }
        if !j.allow_air && !idle {
            // isParkedAt
            if let JetCommand::Land(field) = command
                && !j.data.helipad
                && j.producer == field
                && self.airfield(field).is_some()
            {
                return true;
            }
            self.jet_mut(id).pending = true;
            self.set_jet_state(id, JetState::TakeoffClearance);
            return true;
        }
        let j = self.jet_mut(id);
        j.resume = matches!(command, JetCommand::Guard(_));
        j.pending = false;
        if let JetCommand::Land(field) = command {
            self.jet_land_at(id, field);
            return true;
        }
        self.jet_leave_state(id);
        self.jet_goal_none(id);
        false
    }

    /// `doLandingCommand`.
    fn jet_land_at(&mut self, id: u32, field: u32) {
        if self.airfield(field).is_none() {
            return;
        }
        let data = &self.jet_ref(id).data;
        let (helipad, offset) = (data.helipad, data.parking_offset);
        if helipad {
            let at = self.objects[&field].position;
            let radius = Self::bounding(&self.templates.objects[&self.objects[&field].template]).0;
            let to = self.find_position_around(at, 0.0, radius * 10.0, None, None, 1e10).unwrap_or(at);
            self.jet_mut(id).landing_pos = to;
        }
        if !helipad && self.reserve_space(field, id, offset).is_none() {
            return;
        }
        if let Some(old) = self.home(id).filter(|old| *old != field) {
            self.release_space(old, id);
        }
        let j = self.jet_mut(id);
        j.producer = field;
        j.special_return = false;
        j.resume = false;
        self.set_jet_state(id, JetState::Returning);
    }

    /// `aiFollowExitProductionPath`: out of the hangar to the parking place.
    pub(crate) fn jet_leave_hangar(&mut self, id: u32) {
        self.jet_locate(id);
        self.objects.get_mut(&id).unwrap().ai.cmd_from_ai = true;
        self.set_jet_state(id, JetState::TaxiFromHangar);
    }

    /// `StateMachine::setState` with a state of the jet's own.
    pub(crate) fn set_jet_state(&mut self, id: u32, state: JetState) {
        self.jet_leave_state(id);
        let frame = self.frame;
        let o = self.objects.get_mut(&id).unwrap();
        o.ai.begin(AiState::Jet, frame);
        o.target = None;
        o.path.clear();
        self.jet_goal_none(id);
        self.jet_enter_from(id, state);
    }

    /// Enters a state, following immediate successes and failures.
    fn jet_enter_from(&mut self, id: u32, state: JetState) {
        let mut next = Some(state);
        // The dead-airfield state fails into itself; the original's machine
        // gives up after a few nested transitions.
        for _ in 0..20 {
            let Some(state) = next else { break };
            self.jet_mut(id).state = Some(state);
            let ret = self.jet_enter(id, state);
            if ret == Ret::Continue {
                return;
            }
            self.jet_exit(id, state);
            next = self.jet_ref(id).next(state, ret == Ret::Success);
        }
        self.jet_mut(id).state = None;
        self.jet_idle(id);
    }

    /// Back to `AI_IDLE` from one of the jet's states; a kept order keeps its source.
    fn jet_idle(&mut self, id: u32) {
        let from_ai = self.objects[&id].ai.cmd_from_ai;
        self.end_order(id, Outcome::Success);
        self.objects.get_mut(&id).unwrap().ai.cmd_from_ai = from_ai;
    }

    /// Leaves the current jet state, if any (`onExit`).
    pub(crate) fn jet_leave_state(&mut self, id: u32) {
        if let Some(state) = self.jet_mut(id).state.take() {
            self.jet_exit(id, state);
        }
    }

    /// `AI_IDLE`, reached from any order (`AIIdleState::onEnter`).
    pub(crate) fn jet_order_ended(&mut self, id: u32) {
        self.jet_leave_state(id);
        self.jet_goal_none(id);
    }

    /// The jet machine's update.
    pub(crate) fn jet_state_update(&mut self, id: u32) {
        let Some(state) = self.jet_ref(id).state else {
            self.jet_idle(id);
            return;
        };
        let ret = self.jet_tick(id, state);
        // Damage from circling can kill it.
        if ret == Ret::Continue || self.objects.get(&id).is_none_or(|o| o.ai.dead) {
            return;
        }
        self.jet_exit(id, state);
        match self.jet_ref(id).next(state, ret == Ret::Success) {
            Some(next) => self.jet_enter_from(id, next),
            None => {
                self.jet_mut(id).state = None;
                self.jet_idle(id);
            }
        }
    }

    /// The states' `onEnter`.
    fn jet_enter(&mut self, id: u32, state: JetState) -> Ret {
        use JetState::*;
        let now = self.frame;
        let home = self.home(id);
        let j = self.jet_ref(id);
        let (helipad, runway, offset) = (j.data.helipad, j.data.needs_runway, j.data.parking_offset);
        match state {
            TakeoffClearance | LandingClearance => {
                // SuccessState for helicopters.
                if !runway {
                    return Ret::Success;
                }
                let j = self.jet_mut(id);
                j.takeoff = state == TakeoffClearance;
                j.landing = state == LandingClearance;
                j.allow_circling = true;
                Ret::Continue
            }
            TaxiFromHangar | TaxiToTakeoff | TaxiFromLanding => {
                let j = self.jet_mut(id);
                j.takeoff = state != TaxiFromLanding;
                j.landing = state == TaxiFromLanding;
                j.taxi = true;
                j.allow_air = false;
                self.jet_choose_set(id, TAXIING);
                let Some(home) = home else { return Ret::Success };
                let Some(p) = self.reserve_space(home, id, offset) else { return Ret::Failure };
                let orient = ih_math::atan2(p.prep[1] - p.space[1], p.prep[0] - p.space[0]);
                let pi = std::f32::consts::PI;
                let bend = (ih_math::angle_delta(p.angle, orient).abs() > pi / 128.0)
                    .then(|| intersect_lines(p.space, p.angle, p.prep, p.angle + pi / 2.0))
                    .flatten()
                    .map(|b| [b[0], b[1], (p.space[2] + p.prep[2]) * 0.5]);
                let route: Vec<[f32; 3]> = match state {
                    TaxiFromLanding => [Some(p.prep), bend, Some(p.space)].into_iter().flatten().collect(),
                    TaxiToTakeoff => [bend, Some(p.prep), Some(p.start)].into_iter().flatten().collect(),
                    _ => vec![p.space],
                };
                self.jet_set_path(id, route, 0.0);
                let j = self.jet_mut(id);
                j.precise_z = true;
                j.ultra_accurate = true;
                Ret::Continue
            }
            PauseBeforeTakeoff => {
                let j = self.jet_mut(id);
                j.takeoff = true;
                j.landing = false;
                j.when = 0;
                j.transfer = 0;
                j.waited = false;
                let Some(home) = home else { return Ret::Success };
                if self.reserve_space(home, id, offset).is_none() { Ret::Success } else { Ret::Continue }
            }
            TakingOff | Landing => {
                let landing = state == Landing;
                let j = self.jet_mut(id);
                j.takeoff = !landing;
                j.landing = landing;
                j.allow_air = true;
                self.jet_choose_set(id, NORMAL);
                let min_speed = self.active_locomotor(&self.objects[&id]).map_or(0.0, |l| l.min_speed);
                let j = self.jet_mut(id);
                j.precise_z = true;
                j.ultra_accurate = true;
                if runway {
                    j.max_lift = if landing { f32::MAX } else { 0.0 };
                    if landing {
                        j.max_speed = min_speed;
                    }
                }
                let Some(home) = home else { return Ret::Success };
                if !runway {
                    return self.jet_enter_heli(id, home, landing, helipad, offset);
                }
                let Some(p) = self.reserve_space(home, id, offset) else { return Ret::Failure };
                if landing && !self.reserve_runway(home, id, true) {
                    return Ret::Failure;
                }
                let legs = if landing {
                    vec![p.approach, p.end, p.start]
                } else {
                    vec![[p.end[0], p.end[1], p.approach[2]], p.approach]
                };
                self.jet_mut(id).legs = legs.into();
                self.jet_start_leg(id);
                Ret::Continue
            }
            Orient => {
                if helipad {
                    return Ret::Success;
                }
                let j = self.jet_mut(id);
                j.takeoff = false;
                j.landing = true;
                Ret::Continue
            }
            Reload => {
                let mut time = 0i32;
                for w in self.objects[&id].weapon_set.weapons.iter().flatten() {
                    let Some(wt) = self.templates.weapons.get(&w.template) else { continue };
                    // getClipReloadTime(bonus)
                    let rof = self.weapon_bonus(id, wt)[crate::veterancy::RATE_OF_FIRE];
                    let mut t = (wt.clip_reload as f32 / rof).floor() as i32;
                    if wt.clip_size > 0 {
                        t = t * (wt.clip_size - w.ammo) / wt.clip_size;
                    }
                    time = time.max(t);
                }
                let j = self.jet_mut(id);
                j.takeoff = false;
                j.landing = false;
                j.special_return = false;
                j.reload_time = time.max(1) as u32;
                j.when = now + j.reload_time;
                Ret::Continue
            }
            Returning => {
                let home = match home {
                    Some(home) => home,
                    None => {
                        self.jet_mut(id).producer = 0;
                        let Some(field) = self.suitable_airfield(id) else { return Ret::Failure };
                        self.jet_mut(id).producer = field;
                        field
                    }
                };
                let goal = if helipad {
                    self.jet_ref(id).landing_pos
                } else {
                    let Some(p) = self.reserve_space(home, id, offset) else { return Ret::Failure };
                    if runway { p.approach } else { p.space }
                };
                self.jet_set_path(id, [goal], 0.0);
                Ret::Continue
            }
            ReturnToDeadAirfield => {
                let to = self.jet_ref(id).producer_location;
                let w = self.choose_goal(id, [to[0], to[1]], AiState::MoveTo, true);
                self.jet_set_path(id, [[w.position[0], w.position[1], to[2]]], 0.0);
                Ret::Continue
            }
            CirclingDeadAirfield => {
                if !self.out_of_base_ammo(id) && self.jet_ref(id).producer == 0 {
                    return Ret::Failure;
                }
                self.jet_goal_none(id);
                self.jet_mut(id).when = now + CHECK_AIRFIELD;
                Ret::Continue
            }
        }
    }

    /// `HeliTakeoffOrLandingState::onEnter`: straight up from, or down to, a spot.
    fn jet_enter_heli(&mut self, id: u32, home: u32, landing: bool, helipad: bool, offset: f32) -> Ret {
        let (spot, height) = if helipad {
            let d = self.objects[&home].parking.as_ref().unwrap().data;
            let spot = if landing { self.jet_ref(id).landing_pos } else { self.objects[&id].position };
            (spot, d.approach_height + d.deck_offset)
        } else {
            let Some(p) = self.reserve_space(home, id, offset) else { return Ret::Failure };
            (p.space, p.approach[2] - p.end[2])
        };
        let above = [spot[0], spot[1], spot[2] + height];
        self.jet_mut(id).legs = if landing { [above, spot] } else { [spot, above] }.into();
        Ret::Continue
    }

    /// The next point of a take-off or landing becomes the path
    /// (`AIFollowPathState`).
    fn jet_start_leg(&mut self, id: u32) {
        let j = self.jet_ref(id);
        let Some(to) = j.legs.front().copied() else { return };
        let mut extra = 0.0;
        if let Some(next) = j.legs.get(1) {
            extra = dist2(to, *next) + if j.legs.len() > 2 { 4.0 * crate::navigation::CELL } else { 0.0 };
        }
        self.jet_set_path(id, [to], extra);
    }

    /// The states' `update`.
    fn jet_tick(&mut self, id: u32, state: JetState) -> Ret {
        use JetState::*;
        let now = self.frame;
        let home = self.home(id);
        let (runway, offset) = {
            let d = &self.jet_ref(id).data;
            (d.needs_runway, d.parking_offset)
        };
        match state {
            TakeoffClearance | LandingClearance => {
                let Some(home) = home else { return Ret::Success };
                if self.reserve_space(home, id, offset).is_none() {
                    return Ret::Failure;
                }
                if self.reserve_runway(home, id, state == LandingClearance) {
                    return Ret::Success;
                }
                self.jet_goal_none(id);
                Ret::Continue
            }
            TaxiFromHangar | TaxiToTakeoff | TaxiFromLanding | Returning | ReturnToDeadAirfield => {
                if self.jet_follow(id) { Ret::Success } else { Ret::Continue }
            }
            PauseBeforeTakeoff => {
                // AIFaceState toward the runway's end.
                let to = home.and_then(|f| self.place_info(f, id)).map(|p| p.end);
                let mut facing = true;
                if let Some(to) = to {
                    let o = &self.objects[&id];
                    let d = [to[0] - o.position[0], to[1] - o.position[1]];
                    let rel = ih_math::angle_delta(o.angle, ih_math::atan2(d[1], d[0]));
                    facing = rel.abs() < 0.035;
                    if !facing {
                        let angle = o.angle + rel;
                        self.jet_goal_angle(id, angle);
                    }
                }
                // findWaiter: let the one taxiing up line up first.
                let waiter = home.is_some_and(|f| {
                    self.objects[&f].parking.as_ref().unwrap().runways.iter().any(|r| {
                        r.in_use_by != id && self.jet(r.in_use_by).is_some_and(|j| j.state == Some(TaxiToTakeoff))
                    })
                });
                let j = self.jet_mut(id);
                if waiter {
                    j.waited = true;
                    return Ret::Continue;
                }
                if j.when == 0 {
                    j.when = now + j.data.takeoff_pause;
                    j.transfer = now + if j.waited { 2 } else { 1 };
                }
                j.afterburner = true;
                let (when, transfer) = (j.when, j.transfer);
                if let Some(home) = home
                    && now >= transfer
                {
                    self.transfer_runway(home, id);
                }
                if now >= when && facing { Ret::Success } else { Ret::Continue }
            }
            TakingOff | Landing if runway => {
                if state == Landing {
                    self.jet_mut(id).max_lift = f32::MAX;
                } else if let Some(home) = home {
                    self.transfer_runway(home, id);
                    if let Some(p) = self.place_info(home, id) {
                        // The lift grows as the runway runs out.
                        let pos = self.objects[&id].position;
                        let d = [p.end[0] - pos[0], p.end[1] - pos[1], p.end[2] - pos[2]];
                        let dist = ih_math::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                        let ratio = 1.0 - dist / p.takeoff_dist;
                        let lift = self.active_locomotor(&self.objects[&id]).map_or(0.0, |l| l.lift);
                        self.jet_mut(id).max_lift = lift * (ratio * ratio).clamp(0.0, 1.0);
                    }
                }
                if !self.jet_follow(id) {
                    return Ret::Continue;
                }
                let pos = self.objects[&id].position;
                let legs = &mut self.jet_mut(id).legs;
                legs.pop_front();
                while legs.front().is_some_and(|p| dist2(*p, pos) < crate::navigation::CELL) {
                    legs.pop_front();
                }
                if legs.is_empty() {
                    return Ret::Success;
                }
                self.jet_start_leg(id);
                Ret::Continue
            }
            TakingOff | Landing => {
                let Some(mut to) = self.jet_ref(id).legs.front().copied() else { return Ret::Success };
                if self.jet_ref(id).data.helipad || state == TakingOff {
                    // Helicopters make room for each other.
                    let mut p = [to[0], to[1]];
                    self.adjust_destination(id, &mut p, 0);
                    self.update_goal(id, p, 0);
                    to = [p[0], p[1], to[2]];
                    self.jet_mut(id).legs[0] = to;
                }
                self.jet_goal_point(id, to);
                let pos = self.objects[&id].position;
                let d = [to[0] - pos[0], to[1] - pos[1], to[2] - pos[2]];
                let j = self.jet_mut(id);
                if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= 9.0 {
                    j.legs.pop_front();
                }
                if j.legs.is_empty() { Ret::Success } else { Ret::Continue }
            }
            Orient => {
                let Some(p) = home.and_then(|f| self.reserve_space(f, id, offset)) else { return Ret::Failure };
                let o = self.objects.get_mut(&id).unwrap();
                if ih_math::angle_delta(o.angle, p.angle).abs() <= 0.001 {
                    return Ret::Success;
                }
                o.physics.vel[0] = 0.0;
                o.physics.vel[1] = 0.0;
                o.position[0] = p.space[0];
                o.position[1] = p.space[1];
                self.jet_goal_angle(id, p.angle);
                Ret::Continue
            }
            Reload => {
                let j = self.jet_ref(id);
                let full =
                    if now >= j.when { 1.0 } else { (j.reload_time - (j.when - now)) as f32 / j.reload_time as f32 };
                if self.fill_clips(id, full) { Ret::Success } else { Ret::Continue }
            }
            CirclingDeadAirfield => {
                self.jet_goal_none(id);
                let rate = self.jet_ref(id).data.out_of_ammo_damage;
                if rate > 0.0 {
                    let max = self.objects[&id].health.as_ref().map_or(0.0, |h| h.max);
                    let info = crate::body::DamageInfo::new(
                        0,
                        crate::body::DAMAGE_UNRESISTABLE,
                        crate::body::DEATH_NORMAL,
                        rate / 30.0 * max,
                    );
                    self.attempt_damage(id, info);
                }
                if now >= self.jet_ref(id).when && !self.objects[&id].dead {
                    self.jet_mut(id).when = now + CHECK_AIRFIELD;
                    if let Some(field) = self.suitable_airfield(id) {
                        self.jet_mut(id).producer = field;
                        return Ret::Success;
                    }
                }
                Ret::Continue
            }
        }
    }

    /// The states' `onExit`.
    fn jet_exit(&mut self, id: u32, state: JetState) {
        use JetState::*;
        let home = self.home(id);
        let helipad = self.jet_ref(id).data.helipad;
        match state {
            TakeoffClearance | LandingClearance => {
                let j = self.jet_mut(id);
                j.takeoff = false;
                j.landing = false;
                j.allow_circling = false;
            }
            TaxiFromHangar | TaxiToTakeoff | TaxiFromLanding => {
                let j = self.jet_mut(id);
                j.precise_z = false;
                j.ultra_accurate = false;
                j.takeoff = false;
                j.landing = false;
                j.taxi = false;
                // AIMoveOutOfTheWayState::onExit: destroyPath.
                j.path.clear();
                self.jet_goal_none(id);
            }
            TakingOff | Landing => {
                let j = self.jet_mut(id);
                j.takeoff = false;
                j.landing = false;
                j.afterburner = false;
                j.precise_z = false;
                j.ultra_accurate = false;
                j.max_lift = f32::MAX;
                j.legs.clear();
                let (runway, keeps) = (j.data.needs_runway, j.data.keeps_space);
                if !runway && state == Landing {
                    j.allow_air = false;
                    self.jet_choose_set(id, TAXIING);
                }
                if let Some(home) = home {
                    if state == TakingOff && !keeps {
                        self.release_space(home, id);
                    }
                    if runway {
                        self.release_runway(home, id);
                    }
                }
            }
            Orient if helipad => {}
            PauseBeforeTakeoff | Orient | Reload => {
                let j = self.jet_mut(id);
                j.takeoff = false;
                j.landing = false;
            }
            Returning | ReturnToDeadAirfield | CirclingDeadAirfield => {}
        }
    }

    /// `setClipPercentFull` for every weapon; true when all are full.
    fn fill_clips(&mut self, id: u32, full: f32) -> bool {
        let now = self.frame;
        let templates = self.templates.clone();
        let mut done = true;
        for w in self.objects.get_mut(&id).unwrap().weapon_set.weapons.iter_mut().flatten() {
            let Some(t) = templates.weapons.get(&w.template) else { continue };
            // A weapon without a clip never runs out (the original compares its
            // ammunition to a clip of 0 and would wait for ever).
            if t.clip_size <= 0 {
                continue;
            }
            let ammo = (t.clip_size as f32 * full).floor() as i32;
            if ammo > w.ammo {
                w.ammo = ammo;
                w.status = crate::weapons::Status::OutOfAmmo;
                w.last_reload_started = now;
                w.fire_again_frame = now;
            }
            done &= w.ammo == t.clip_size;
        }
        done
    }

    /// `notifyVictimIsDead`: jets go home after a kill.
    pub(crate) fn jet_victim_died(&mut self, id: u32) {
        let now = self.frame;
        if let Some(j) = self.objects.get_mut(&id).and_then(|o| o.jet.as_mut())
            && j.data.needs_runway
        {
            j.return_frame = now;
        }
    }

    /// `getSneakyTargetingOffset`: shots at an attacking bomber fall behind it.
    pub(crate) fn sneaky_offset(&self, id: u32) -> Option<[f32; 2]> {
        let o = self.objects.get(&id)?;
        let j = o.jet.as_ref()?;
        (j.miss_until != 0 && self.frame < j.miss_until)
            .then(|| [ih_math::cos(o.angle) * j.data.sneaky_offset, ih_math::sin(o.angle) * j.data.sneaky_offset])
    }

    fn prune_targeters(&mut self, id: u32) {
        let mut list = std::mem::take(&mut self.jet_mut(id).targeted_by);
        list.retain(|t| self.objects.contains_key(t));
        self.jet_mut(id).targeted_by = list;
    }
    /// `addTargeter`: a jet with a lock-on time cannot be hit until it has passed.
    pub(crate) fn add_targeter(&mut self, target: u32, by: u32, add: bool) {
        let now = self.frame;
        let Some(j) = self.objects.get_mut(&target).and_then(|o| o.jet.as_mut()) else { return };
        if j.data.lockon_time == 0 || j.targeted_by.contains(&by) == add {
            return;
        }
        if add {
            j.targeted_by.push(by);
            if j.untargetable_until == 0 && j.targeted_by.len() == 1 {
                j.untargetable_until = now + j.data.lockon_time;
            }
        } else {
            j.targeted_by.retain(|t| *t != by);
            if j.targeted_by.is_empty() {
                j.untargetable_until = 0;
            }
        }
    }
    /// `isTemporarilyPreventingAimSuccess`.
    pub(crate) fn prevents_aim(&self, target: u32) -> bool {
        self.jet(target).is_some_and(|j| j.untargetable_until != 0 && self.frame < j.untargetable_until)
    }

    /// `JetAIUpdate::onDelete`.
    pub(crate) fn jet_on_delete(&mut self, id: u32) {
        if let Some(home) = self.jet(id).map(|j| j.producer).and_then(|p| self.airfield(p)) {
            self.release_space(home, id);
        }
    }

    /// `Weapon::computeApproachTarget` for an aircraft: a point just inside its
    /// range, or, too close to shoot, one beyond the target (the way it already
    /// flies) to come round again.
    pub(crate) fn aircraft_approach(&self, id: u32, victim: Option<u32>, target: [f32; 3]) -> [f32; 2] {
        let o = &self.objects[&id];
        let cur = o.weapon_set.current as usize;
        let here = [o.position[0], o.position[1]];
        let Some(wt) = o.weapon_set.weapons[cur].as_ref().and_then(|w| self.templates.weapons.get(&w.template)) else {
            return [target[0], target[1]];
        };
        let range = wt.attack_range_with(self.weapon_bonus(id, wt)[crate::veterancy::RANGE]);
        let min = wt.minimum_range();
        // getVectorTo(FROM_BOUNDINGSPHERE_2D)
        let dist = ih_math::sqrt(self.attack_distance_sqr(id, None, victim, target));
        let mut dir = ih_math::normalized([here[0] - target[0], here[1] - target[1]]);
        let mut radii = Self::bounding(&self.templates.objects[&o.template]).0;
        if let Some(v) = victim.and_then(|v| self.objects.get(&v)) {
            radii += Self::bounding(&self.templates.objects[&v.template]).0;
        }
        let reach = if min > crate::navigation::CELL && dist < min {
            if self.height_above_terrain(id) > 0.0 {
                let to_target = ih_math::atan2(-dir[1], -dir[0]);
                if ih_math::angle_delta(to_target, o.angle).abs() < std::f32::consts::FRAC_PI_2 {
                    dir = [-dir[0], -dir[1]];
                }
            }
            (range + min) / 2.0 + radii
        } else if dist < 0.001 {
            return here;
        } else if wt.is_contact() {
            return [target[0], target[1]];
        } else {
            // ATTACK_RANGE_APPROACH_FUDGE
            range * 0.9
        };
        // clipToTerrainExtent
        let size =
            [self.grid.width as f32 * crate::navigation::CELL, self.grid.height as f32 * crate::navigation::CELL];
        let mut to = [target[0] + dir[0] * reach, target[1] + dir[1] * reach];
        for i in 0..2 {
            to[i] = to[i].clamp(0.0, size[i]);
        }
        // isAircraftThatAdjustsDestination: a free spot, if it is in range too.
        let mut free = to;
        if self.adjust_destination(id, &mut free, 0) && self.within_attack_range(id, cur, Some(free), victim, target) {
            to = free;
        }
        to
    }

    /// Whether an aircraft may land at this airfield (`canEnterObject` and
    /// `canGetRepairedAt` for aircraft).
    pub fn can_land_at(&self, id: u32, field: u32) -> bool {
        let Some(o) = self.objects.get(&id).filter(|o| !o.dead) else { return false };
        let t = &self.templates.objects[&o.template];
        t.has_kind("AIRCRAFT")
            && self.airfield(field).is_some()
            && !self.under_construction(field)
            && self.objects[&field].owner == o.owner
            && self.height_above_terrain(id) > 0.0
            && (self.has_reserved_space(field, id) || self.has_space_for(field, t))
    }

    /// The order to land at an airfield (`MSG_ENTER`, `MSG_GET_REPAIRED`).
    pub(crate) fn begin_landing(&mut self, id: u32, field: u32) -> Result<(), SimError> {
        // privateEnter ignores the order while the aircraft is landing.
        if self.jet_ref(id).landing || self.jet_order_parked_at(id, field) {
            return Ok(());
        }
        if !self.can_land_at(id, field) {
            return Err(SimError(format!("object {id} cannot land at {field}")));
        }
        self.jet_order(id, JetCommand::Land(field));
        self.wake_ai(id);
        Ok(())
    }
    fn jet_order_parked_at(&self, id: u32, field: u32) -> bool {
        let j = self.jet_ref(id);
        j.located && !j.allow_air && !j.data.helipad && j.producer == field
    }

    /// `getLayerForDestination` heights where an object stands.
    fn heights_at(&self, id: u32) -> crate::locomotion::Heights {
        let o = &self.objects[&id];
        let at = Waypoint { position: [o.position[0], o.position[1]], layer: o.layer };
        crate::simulation::heights(&self.grid, &self.map, at.position, at.layer)
    }
}
