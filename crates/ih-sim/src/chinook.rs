//! Transport helicopters, from `ChinookAIUpdate.cpp`: landing to load, unload
//! and be repaired, taking off again, and combat drops.
//!
//! A `ChinookAIUpdate` unit is a supply truck (`supply`) and an ordinary flying
//! unit with a [`FlightStatus`] and a few states of its own ([`ChinookState`],
//! entered as [`AiState::Jet`]). It lands when someone wants to get in or out,
//! stays down while they do, and lifts off again; any other order given on the
//! ground is kept until it is in the air. Sent to an airfield it lands beside
//! it, is repaired and takes off. In those states its locomotor flies straight
//! at a point; otherwise it moves like every other flyer.
//!
//! Also here: `AIRappelState`, the way down a combat drop's ropes
//! (`AIStates.cpp`), and `ActionManager::canGetRepairedAt` for aircraft.
//!
//! Differences: an order kept by a unit without a container (Contra's Air Force
//! Comanche) is carried out once it flies, where the original forgets it; a
//! repaired unit is done with its airfield when it lifts off, so that loading it
//! afterwards does not make it bounce. Not ported: moving to a point to unload
//! there (`MOVE_TO_AND_EVAC` and its leave-the-map variant, which only
//! reinforcement scripts use), riders on a Helix's back, the drawn ropes and the
//! rotor wash.
use crate::{
    SimError, Simulation,
    ai::{AiState, Outcome},
    attack::Ret,
    disabled::DisabledReason,
    jets::{JetCommand, LocoGoal},
    locomotion::{DEFAULT_GRAVITY, LocoState},
    supply::Ret as MoveRet,
    templates::{Locomotor, Template},
    terrain::Waypoint,
    weapons::Relationship,
};

/// How near its point a take-off, landing or drop approach must come (`THRESH`).
const THRESH: f32 = 3.0;
const SUPPLY_LINES: &str = "Upgrade_AmericaSupplyLines";

/// `ChinookAIUpdateModuleData` (its supply truck half is `supply::Truck`).
#[derive(Clone, Debug, PartialEq)]
pub struct ChinookData {
    pub ropes: usize,
    pub rope_delay: [u32; 2],
    pub wait_for_ropes: bool,
    pub min_drop_height: f32,
    pub rope_final_height: f32,
    /// Speeds are per frame.
    pub rope_drop_speed: f32,
    pub rappel_speed: f32,
    pub supply_boost: u32,
    /// Whether the unit has a container at all (`getContain`).
    pub carries: bool,
}
impl ChinookData {
    pub fn of(t: &Template) -> Option<Self> {
        let m = t.modules.iter().find(|m| m.class == "ChinookAIUpdate")?;
        let mut d = Self {
            ropes: 4,
            rope_delay: [0x7fff_ffff; 2],
            wait_for_ropes: true,
            min_drop_height: 30.0,
            rope_final_height: 0.0,
            rope_drop_speed: 1e10,
            rappel_speed: DEFAULT_GRAVITY.abs() * 30.0 * 0.5,
            supply_boost: 0,
            carries: t.modules.iter().any(|m| m.class.ends_with("Contain")),
        };
        for f in m.block.fields() {
            let v = f.values();
            let num = || v.first().and_then(|s| ih_ini::values::scan_real(s.as_bytes()).ok()).unwrap_or(0.0);
            match f.name.as_str() {
                "NumRopes" => d.ropes = num().max(0.0) as usize,
                "PerRopeDelayMin" => d.rope_delay[0] = crate::death::duration(num()),
                "PerRopeDelayMax" => d.rope_delay[1] = crate::death::duration(num()),
                "WaitForRopesToDrop" => {
                    d.wait_for_ropes = v.first().is_some_and(|s| s.eq_ignore_ascii_case("yes"));
                }
                "MinDropHeight" => d.min_drop_height = num(),
                "RopeFinalHeight" => d.rope_final_height = num(),
                "RopeDropSpeed" => d.rope_drop_speed = num() / 30.0,
                "RappelSpeed" => d.rappel_speed = num() / 30.0,
                "UpgradedSupplyBoost" => d.supply_boost = num().max(0.0) as u32,
                _ => {}
            }
        }
        Some(d)
    }
}

/// `ChinookFlightStatus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum FlightStatus {
    TakingOff = 0,
    /// The first one, even for a unit that starts on the ground.
    Flying = 1,
    CombatDrop = 2,
    Landing = 3,
    Landed = 4,
}

/// `ChinookAIStateType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ChinookState {
    TakingOff = 1001,
    Landing = 1002,
    MoveToAndLand = 1003,
    MoveToCombatDrop = 1012,
    DoCombatDrop = 1013,
}

/// `ChinookCombatDropState::RopeInfo`.
#[derive(Clone, Debug, PartialEq)]
pub struct Rope {
    /// Where the rappellers start.
    pub start: [f32; 3],
    pub speed: f32,
    pub len: f32,
    pub max: f32,
    pub next_drop: u32,
    pub rappellers: Vec<u32>,
}

/// `ChinookAIUpdate` state.
#[derive(Clone, Debug, PartialEq)]
pub struct Chinook {
    pub data: ChinookData,
    pub status: FlightStatus,
    pub state: Option<ChinookState>,
    /// `m_hasPendingCommand`, `m_pendingCommand`.
    pub pending: bool,
    pub command: JetCommand,
    /// `m_airfieldForHealing` (0 for none).
    pub healing: u32,
    /// `m_destLoc`: where a take-off or landing ends.
    pub dest: [f32; 3],
    /// On the ground locomotor (`LOCOMOTORSET_TAXIING`).
    pub taxi: bool,
    /// The combat drop's goal, and the height it is flown at.
    pub drop_target: Option<u32>,
    pub drop_position: [f32; 2],
    pub drop_height: f32,
    pub ropes: Vec<Rope>,
}
impl Chinook {
    pub fn new(data: ChinookData) -> Self {
        Self {
            data,
            status: FlightStatus::Flying,
            state: None,
            pending: false,
            command: JetCommand::Idle,
            healing: 0,
            dest: [0.0; 3],
            taxi: false,
            drop_target: None,
            drop_position: [0.0; 2],
            drop_height: 0.0,
            ropes: Vec::new(),
        }
    }
    pub(crate) fn hash(&self, h: &mut crate::state_hash::StateHash) {
        h.u32(self.status as u32);
        h.u32(self.state.map_or(0, |s| s as u32));
        h.u32(u32::from(self.pending));
        if self.pending {
            self.command.hash(h);
        }
        h.u32(self.healing);
        h.u32(u32::from(self.taxi));
        h.u32(self.drop_target.unwrap_or(0));
        for v in self.dest.iter().chain(&self.drop_position).chain([&self.drop_height]) {
            h.float(*v);
        }
        for r in &self.ropes {
            for v in r.start.iter().chain([&r.speed, &r.len, &r.max]) {
                h.float(*v);
            }
            h.u32(r.next_drop);
            h.u32(r.rappellers.len() as u32);
            for id in &r.rappellers {
                h.u32(*id);
            }
        }
    }
}

/// `AIRappelState`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rappel {
    pub target: Option<u32>,
    /// `m_rappelRate`: downward, so negative.
    pub rate: f32,
    pub dest_z: f32,
    /// `m_targetIsBldg`.
    pub building: bool,
}

impl Simulation {
    pub(crate) fn chinook(&self, id: u32) -> Option<&Chinook> {
        self.objects.get(&id)?.chinook.as_deref()
    }
    fn chinook_ref(&self, id: u32) -> &Chinook {
        self.chinook(id).expect("a ChinookAIUpdate unit")
    }
    fn chinook_mut(&mut self, id: u32) -> &mut Chinook {
        self.objects.get_mut(&id).and_then(|o| o.chinook.as_deref_mut()).expect("a ChinookAIUpdate unit")
    }
    /// Standing on the ground, where it is in the way like any other vehicle.
    pub(crate) fn chinook_landed(&self, id: u32) -> bool {
        self.chinook(id).is_some_and(|c| c.status == FlightStatus::Landed)
    }

    /// `hasObjectsWantingToEnterOrExit`: units in `AI_ENTER` or `AI_EXIT` with
    /// this container.
    pub(crate) fn wanted_to_enter_or_exit(&self, id: u32) -> bool {
        self.objects.values().any(|o| {
            o.ai.enter == Some(id) && !o.dead && !o.ai.dead && matches!(o.ai.state, AiState::Enter | AiState::Exit)
        })
    }

    /// `ChinookAIUpdate::isIdle`'s extra part: down and waiting for passengers.
    pub(crate) fn chinook_waiting(&self, id: u32) -> bool {
        self.chinook_landed(id) && self.wanted_to_enter_or_exit(id)
    }

    /// `ChinookAIUpdate::isAvailableForSupplying`; other trucks always are.
    pub(crate) fn available_for_supplying(&self, id: u32) -> bool {
        self.chinook(id).is_none()
            || self.objects[&id].contain.as_ref().is_some_and(|c| c.riders.is_empty())
                && !self.wanted_to_enter_or_exit(id)
    }

    /// `ChinookAIUpdate::getUpgradedSupplyBoost`.
    pub(crate) fn supply_boost(&self, id: u32) -> u32 {
        let done = |p: &crate::production::Player| p.upgrades.completed.contains(SUPPLY_LINES);
        self.chinook(id)
            .filter(|_| self.players.get(&self.objects[&id].owner).is_some_and(done))
            .map_or(0, |c| c.data.supply_boost)
    }

    /// `getAiFreeToExit`: false while passengers have to wait for the ground.
    pub(crate) fn free_to_exit(&self, container: u32, rider: u32) -> bool {
        self.chinook(container).is_none_or(|c| match c.status {
            FlightStatus::Landed => true,
            FlightStatus::CombatDrop => self.can_rappel(rider),
            _ => false,
        })
    }
    fn can_rappel(&self, id: u32) -> bool {
        self.templates.objects[&self.objects[&id].template].has_kind("CAN_RAPPEL")
    }

    /// `ActionManager::canGetRepairedAt` for a helicopter and an airfield.
    pub fn can_get_repaired_at(&self, id: u32, field: u32) -> bool {
        let Some(o) = self.objects.get(&id).filter(|o| !o.dead) else { return false };
        let t = &self.templates.objects[&o.template];
        o.chinook.is_some()
            && self.airfield(field).is_some()
            && self.relationship(id, field) == Relationship::Allies
            && !self.under_construction(id)
            && !self.under_construction(field)
            && t.has_kind("VEHICLE")
            && t.has_kind("AIRCRAFT")
            && self.height_above_terrain(id) > 0.0
            && o.health.as_ref().is_some_and(|h| h.current != h.max)
    }

    /// `setAirfieldForHealing`.
    fn chinook_heal_at(&mut self, id: u32, field: u32) {
        let old = self.chinook_ref(id).healing;
        if old != 0 && old != field {
            self.set_healee(old, id, false);
        }
        self.chinook_mut(id).healing = field;
    }

    /// `ChinookAIUpdate::update`, before the supply truck's and the AI's.
    pub(crate) fn chinook_prepare(&mut self, id: u32) {
        // A state left behind by something that did not go through an order.
        if self.objects[&id].ai.state != AiState::Jet {
            self.chinook_leave_state(id);
        }
        let c = self.chinook_ref(id);
        let landed = c.status == FlightStatus::Landed;
        let (field, pending, carries) = (c.healing, c.pending, c.data.carries);
        if self.airfield(field).is_none() {
            self.chinook_mut(id).healing = 0;
        } else {
            let healthy = self.objects[&id].health.as_ref().is_none_or(|h| h.current == h.max);
            if landed && !pending && healthy {
                self.chinook_heal_at(id, 0);
                self.set_chinook_state(id, ChinookState::TakingOff);
            } else {
                self.set_healee(field, id, landed);
            }
        }
        if !self.objects[&id].ai.active() {
            let c = self.chinook_ref(id);
            let (status, healing) = (c.status, c.healing);
            if c.pending {
                self.chinook_run(id);
            } else if carries {
                let waiting = self.wanted_to_enter_or_exit(id);
                let next = match status {
                    FlightStatus::Landed if !waiting && healing == 0 => Some(ChinookState::TakingOff),
                    FlightStatus::Landed => None,
                    _ => waiting.then_some(ChinookState::Landing),
                };
                if let Some(next) = next {
                    self.objects.get_mut(&id).unwrap().ai.cmd_from_ai = true;
                    self.set_chinook_state(id, next);
                }
            }
        }
        if self.frame % 10 == 1 && carries {
            self.passengers_join_attack(id);
        }
    }

    /// Passengers who may fire out attack what their helicopter attacks.
    fn passengers_join_attack(&mut self, id: u32) {
        let Some(victim) = self.objects[&id].ai.attack.as_ref().and_then(|a| a.victim) else { return };
        for r in self.riders_of(id) {
            if self.objects[&r].ai.attack.is_none()
                && self.has_ai(r)
                && self.passenger_allowed_to_fire(r)
                && let Some(at) = self.objects.get(&victim).map(|v| v.position)
                && self.begin_attack(r, Some(victim), at).is_ok()
            {
                self.objects.get_mut(&r).unwrap().ai.cmd_from_ai = true;
            }
        }
    }

    /// `privateAttackObject`, `privateAttackPosition`: a player's order goes to
    /// the infantry who can fire out, too.
    pub(crate) fn passengers_attack_too(&mut self, id: u32, victim: Option<u32>, position: [f32; 3]) {
        if self.chinook(id).is_none() || self.objects[&id].ai.cmd_from_ai {
            return;
        }
        for r in self.riders_of(id) {
            let infantry = self.templates.objects[&self.objects[&r].template].has_kind("INFANTRY");
            if infantry && self.has_ai(r) && self.passenger_allowed_to_fire(r) {
                // An unarmed passenger just sits there.
                let _ = self.begin_attack(r, victim, position);
            }
        }
    }

    /// `ChinookAIUpdate::aiDoCommand`: true when the order was kept or carried
    /// out here; false when the caller should carry it out now.
    pub(crate) fn chinook_order(&mut self, id: u32, command: JetCommand) -> bool {
        if self.objects[&id].ai.dead {
            return false;
        }
        self.chinook_heal_at(id, 0);
        let c = self.chinook_mut(id);
        // In the middle of something, or first off (or on) the ground.
        let (keep, first) = match (&command, c.status) {
            (_, FlightStatus::TakingOff | FlightStatus::Landing | FlightStatus::CombatDrop) => (true, None),
            (JetCommand::Idle, _) => (false, None),
            (JetCommand::Evacuate, FlightStatus::Landed) => (false, None),
            (JetCommand::Evacuate, _) => (true, Some(ChinookState::Landing)),
            (_, FlightStatus::Flying) => (false, None),
            _ => (true, Some(ChinookState::TakingOff)),
        };
        c.pending = keep;
        if keep {
            c.command = command;
            if let Some(state) = first {
                self.set_chinook_state(id, state);
            }
            return true;
        }
        self.chinook_leave_state(id);
        match command {
            JetCommand::Land(field) => self.chinook_land_at(id, field),
            JetCommand::CombatDrop { target, position } => {
                let c = self.chinook_mut(id);
                c.drop_target = target;
                c.drop_position = position;
                self.set_chinook_state(id, ChinookState::MoveToCombatDrop);
            }
            _ => return false,
        }
        true
    }

    /// Carries out the kept order.
    fn chinook_run(&mut self, id: u32) {
        let c = self.chinook_mut(id);
        c.pending = false;
        let r = match c.command.clone() {
            // Already idle.
            JetCommand::Idle => Ok(()),
            JetCommand::Evacuate => self.evacuate(id, self.objects[&id].ai.cmd_from_ai),
            JetCommand::Enter { target, from_ai } => self.begin_enter(id, target, from_ai),
            JetCommand::Dock { dock, from_ai } => {
                self.begin_dock(id, dock, from_ai);
                Ok(())
            }
            JetCommand::Face { position, object } => self.begin_face(id, position, object),
            order @ (JetCommand::Land(_) | JetCommand::CombatDrop { .. }) => {
                self.chinook_order(id, order);
                Ok(())
            }
            order => {
                self.jet_run(id, order);
                Ok(())
            }
        };
        if let Err(e) = r {
            self.events.push(format!("frame {}: helicopter {id}: {e}", self.frame));
        }
    }

    /// `ChinookAIUpdate::privateGetRepaired`: to a free spot beside the airfield.
    fn chinook_land_at(&mut self, id: u32, field: u32) {
        if self.airfield(field).is_none() {
            return;
        }
        self.chinook_heal_at(id, field);
        let at = self.objects[&field].position;
        let radius = Self::bounding(&self.templates.objects[&self.objects[&field].template]).0;
        let to = self.find_position_around(at, 0.0, radius * 100.0, None, None, 1e10).unwrap_or(at);
        self.chinook_mut(id).dest = to;
        self.set_chinook_state(id, ChinookState::MoveToAndLand);
    }

    /// `aiCombatDrop`: rappel everyone who can into a building, or at a point.
    pub(crate) fn begin_combat_drop(
        &mut self,
        id: u32,
        target: Option<u32>,
        position: [f32; 2],
    ) -> Result<(), SimError> {
        self.validate_mobile_quiet(id)?;
        if self.chinook(id).is_none() {
            return Err(SimError(format!("object {id} has no ropes")));
        }
        if let Some(t) = target
            && !self.can_combat_drop_into(id, t)
        {
            return Err(SimError(format!("object {id} cannot drop troops into {t}")));
        }
        let mut to = position;
        match target {
            Some(t) => to = [self.objects[&t].position[0], self.objects[&t].position[1]],
            None => {
                // Not onto a structure.
                let z = self.map.ground_height(to[0], to[1]);
                let radius = Self::bounding(&self.templates.objects[&self.objects[&id].template]).0;
                if let Some(p) = self.find_position_around([to[0], to[1], z], 0.0, radius * 100.0, None, None, 1e10) {
                    to = [p[0], p[1]];
                }
            }
        }
        self.jet_order(id, JetCommand::CombatDrop { target, position: to });
        self.wake_ai(id);
        Ok(())
    }

    /// Whether the combat drop button is of use: someone aboard can go down a rope.
    pub fn can_combat_drop(&self, id: u32) -> bool {
        self.chinook(id).is_some() && self.potential_rappeller(id).is_some()
    }

    /// `canEnterObject(COMBATDROP_INTO)`: anything one can be in, but no
    /// faction's structure.
    pub fn can_combat_drop_into(&self, id: u32, target: u32) -> bool {
        let (Some(o), Some(t)) = (self.objects.get(&id), self.objects.get(&target)) else { return false };
        let tt = &self.templates.objects[&t.template];
        o.chinook.is_some()
            && id != target
            && !t.dead
            && t.contain.is_some()
            && !self.under_construction(id)
            && !self.under_construction(target)
            && t.status & crate::construction::status_bits(&["SOLD"]) == 0
            && !t.disabled.has(DisabledReason::Subdued)
            && !tt.has_kind("IGNORED_IN_GUI")
            && !tt.values("KindOf").iter().any(|k| k.to_ascii_uppercase().starts_with("FS_"))
    }

    /// The first passenger who can go down a rope.
    fn potential_rappeller(&self, id: u32) -> Option<u32> {
        self.objects.get(&id)?.contain.as_ref()?.riders.iter().copied().find(|r| self.can_rappel(*r))
    }

    /// `StateMachine::setState` with a state of the helicopter's own.
    fn set_chinook_state(&mut self, id: u32, state: ChinookState) {
        self.chinook_leave_state(id);
        let frame = self.frame;
        let o = self.objects.get_mut(&id).unwrap();
        o.ai.begin(AiState::Jet, frame);
        o.target = None;
        o.path.clear();
        self.chinook_enter(id, state);
        self.wake_ai(id);
    }
    fn chinook_enter(&mut self, id: u32, state: ChinookState) {
        self.chinook_mut(id).state = Some(state);
        match self.chinook_on_enter(id, state) {
            Ret::Continue => {}
            ret => self.chinook_finish(id, state, ret == Ret::Success),
        }
    }
    /// The state ended: on to the next one, or idle.
    fn chinook_finish(&mut self, id: u32, state: ChinookState, success: bool) {
        self.chinook_leave_state(id);
        let next = match state {
            ChinookState::MoveToAndLand if success => Some(ChinookState::Landing),
            ChinookState::MoveToCombatDrop if success => Some(ChinookState::DoCombatDrop),
            _ => None,
        };
        match next {
            Some(next) => self.chinook_enter(id, next),
            // A kept order keeps its source (`end_order` leaves a truck's alone).
            None => self.end_order(id, if success { Outcome::Success } else { Outcome::Failure }),
        }
    }
    /// `AiState::Jet` for a helicopter.
    pub(crate) fn chinook_state_update(&mut self, id: u32) {
        let Some(state) = self.chinook_ref(id).state else {
            self.end_order(id, Outcome::Success);
            return;
        };
        let ret = self.chinook_tick(id, state);
        if ret != Ret::Continue {
            self.chinook_finish(id, state, ret == Ret::Success);
        }
    }

    /// `ai->loseOneBox()` until there are none.
    fn lose_boxes(&mut self, id: u32) {
        if let Some(t) = self.objects.get_mut(&id).unwrap().truck.as_mut() {
            t.boxes = 0;
        }
    }

    /// `chooseLocomotorSet`: the ground locomotor is a new one each time.
    fn chinook_taxi(&mut self, id: u32, taxi: bool) {
        if self.chinook_ref(id).taxi == taxi {
            return;
        }
        // The cells a unit on the ground takes up are not an aircraft's.
        self.forget_cells(id);
        self.chinook_mut(id).taxi = taxi;
        if let Some(l) = self.active_locomotor(&self.objects[&id]).cloned() {
            let loco = LocoState::new(&l, self.frame, &mut self.rng);
            self.objects.get_mut(&id).unwrap().loco = loco;
        }
        self.update_pos(id);
    }

    /// The locomotor as a state of the helicopter's own sets it up: exact, and
    /// at the drop's height on the way there. `None` in every other state.
    pub(crate) fn chinook_locomotor(&self, id: u32) -> Option<Locomotor> {
        let c = self.chinook(id)?;
        let state = c.state.filter(|s| *s != ChinookState::MoveToAndLand)?;
        let mut l = self.active_locomotor(&self.objects[&id])?.clone();
        l.ultra_accurate = true;
        // getMaxTurnRate
        l.turn_rate *= 2.0;
        match state {
            ChinookState::MoveToCombatDrop => l.preferred_height = c.drop_height,
            _ => l.precise_z = true,
        }
        Some(l)
    }

    /// `onEnter`.
    fn chinook_on_enter(&mut self, id: u32, state: ChinookState) -> Ret {
        match state {
            ChinookState::TakingOff | ChinookState::Landing => {
                let landing = state == ChinookState::Landing;
                if landing {
                    // A helicopter on transport duty loses its supplies.
                    self.lose_boxes(id);
                }
                self.chinook_mut(id).status = if landing { FlightStatus::Landing } else { FlightStatus::TakingOff };
                let o = self.objects.get_mut(&id).unwrap();
                o.physics.vel = [0.0, 0.0, o.physics.vel[2]];
                self.chinook_taxi(id, false);
                let from = self.objects[&id].position;
                let mut to = [from[0], from[1]];
                let ground = self.grid.destination(&self.map, to);
                let mut z = self.grid.height_at(&self.map, ground);
                let mut layer = 0;
                if landing {
                    let radius = Self::bounding(&self.templates.objects[&self.objects[&id].template]).0;
                    let around = [to[0], to[1], z];
                    if let Some(p) = self.find_position_around(around, 0.0, radius * 100.0, None, None, 1e10) {
                        to = [p[0], p[1]];
                        self.adjust_to_landing(id, &mut to);
                    }
                    let spot = self.grid.destination(&self.map, to);
                    z = self.grid.height_at(&self.map, spot);
                    layer = spot.layer;
                } else {
                    z += self.active_locomotor(&self.objects[&id]).map_or(0.0, |l| l.preferred_height);
                }
                self.objects.get_mut(&id).unwrap().layer = layer;
                self.chinook_mut(id).dest = [to[0], to[1], z];
                Ret::Continue
            }
            ChinookState::MoveToAndLand => {
                let to = self.chinook_ref(id).dest;
                move_ret(self.internal_move_enter(id, to, true))
            }
            ChinookState::MoveToCombatDrop => {
                let c = self.chinook_ref(id);
                let (target, mut to, clearance) = (c.drop_target, c.drop_position, c.data.min_drop_height);
                let usual = self.active_locomotor(&self.objects[&id]).map_or(0.0, |l| l.preferred_height);
                let mut height = usual;
                if let Some(b) = self.drop_building(target) {
                    to = [b.position[0], b.position[1]];
                    height = usual.max(b.body.top + clearance);
                }
                let c = self.chinook_mut(id);
                c.drop_height = height;
                c.dest = [to[0], to[1], 0.0];
                self.set_physics_options(id);
                let ret = move_ret(self.internal_move_enter(id, [to[0], to[1], 0.0], true));
                self.chinook_mut(id).dest[2] = self.map.ground_height(to[0], to[1]) + height;
                ret
            }
            ChinookState::DoCombatDrop => self.start_combat_drop(id),
        }
    }

    /// `update`, and `doLocomotor` for the states that fly at a point.
    fn chinook_tick(&mut self, id: u32, state: ChinookState) -> Ret {
        match state {
            ChinookState::TakingOff | ChinookState::Landing => {
                let to = self.chinook_ref(id).dest;
                let p = self.objects[&id].position;
                let d = [to[0] - p[0], to[1] - p[1], to[2] - p[2]];
                if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= THRESH * THRESH {
                    return Ret::Success;
                }
                if let Some(l) = self.chinook_locomotor(id) {
                    self.run_locomotor(id, &l, LocoGoal::Point(to));
                }
                Ret::Continue
            }
            ChinookState::MoveToAndLand => move_ret(self.internal_move_update(id)),
            ChinookState::MoveToCombatDrop => {
                // The move ends when it is over the spot; it must be high enough, too.
                let ret = move_ret(self.internal_move_update(id));
                let off = (self.objects[&id].position[2] - self.chinook_ref(id).dest[2]).abs();
                if off > THRESH { Ret::Continue } else { ret }
            }
            ChinookState::DoCombatDrop => self.update_combat_drop(id),
        }
    }

    /// Leaves the current state, if any (`onExit`).
    pub(crate) fn chinook_leave_state(&mut self, id: u32) {
        let Some(state) = self.chinook_mut(id).state.take() else { return };
        match state {
            ChinookState::TakingOff | ChinookState::Landing => {
                let landing = state == ChinookState::Landing;
                self.chinook_mut(id).status = if landing { FlightStatus::Landed } else { FlightStatus::Flying };
                if landing {
                    self.chinook_taxi(id, true);
                } else {
                    self.objects.get_mut(&id).unwrap().layer = 0;
                }
                self.set_physics_options(id);
            }
            ChinookState::MoveToAndLand => {}
            ChinookState::MoveToCombatDrop => self.set_physics_options(id),
            ChinookState::DoCombatDrop => {
                let c = self.chinook_mut(id);
                c.status = FlightStatus::Flying;
                let ropes = std::mem::take(&mut c.ropes);
                let o = self.objects.get_mut(&id).unwrap();
                o.disabled.clear(DisabledReason::Held);
                if o.dead {
                    // Those on the ropes fall.
                    for r in ropes.iter().flat_map(|r| &r.rappellers) {
                        if self.objects.get(r).is_some_and(|o| !o.dead && o.ai.active()) {
                            self.end_order(*r, Outcome::Interrupted);
                        }
                    }
                }
                self.set_physics_options(id);
            }
        }
        let o = self.objects.get_mut(&id).unwrap();
        o.target = None;
        o.path.clear();
    }

    /// `Locomotor::setPhysicsOptions` for the locomotor in use now.
    fn set_physics_options(&mut self, id: u32) {
        let l = self.chinook_locomotor(id).or_else(|| self.active_locomotor(&self.objects[&id]).cloned());
        let Some(l) = l else { return };
        let p = &mut self.objects.get_mut(&id).unwrap().physics;
        p.extra_friction = l.extra_2d_friction + if l.ultra_accurate { 0.5 } else { 0.0 };
        p.stick_to_ground = l.stick_to_ground;
        p.airborne_friction = l.apply_2d_friction_when_airborne;
    }

    // --- combat drops ---

    fn drop_building(&self, target: Option<u32>) -> Option<&crate::simulation::Object> {
        self.objects.get(&target?).filter(|b| !b.dead && self.templates.objects[&b.template].has_kind("STRUCTURE"))
    }

    /// `ChinookCombatDropState::onEnter`.
    fn start_combat_drop(&mut self, id: u32) -> Ret {
        let frame = self.frame;
        self.lose_boxes(id);
        let o = self.objects.get_mut(&id).unwrap();
        o.disabled.set(DisabledReason::Held, frame, None);
        o.physics.vel = [0.0; 3];
        let c = self.chinook_mut(id);
        c.status = FlightStatus::CombatDrop;
        let d = c.data.clone();
        let mut ropes = Vec::new();
        for i in 1..=d.ropes {
            let (Some(top), Some(start)) =
                (self.logical_bone(id, &format!("ropestart{i:02}")), self.logical_bone(id, &format!("ropeend{i:02}")))
            else {
                break;
            };
            let under = self.grid.destination(&self.map, [top[0], top[1]]);
            let max = top[2] - self.grid.height_at(&self.map, under) - d.rope_final_height;
            let wait = self.rope_delay(&d) - d.rope_delay[0];
            ropes.push(Rope { start, speed: 0.0, len: 1.0, max, next_drop: frame + wait, rappellers: Vec::new() });
        }
        if ropes.is_empty() {
            return Ret::Failure;
        }
        self.chinook_mut(id).ropes = ropes;
        Ret::Continue
    }
    fn rope_delay(&mut self, d: &ChinookData) -> u32 {
        let [min, max] = d.rope_delay;
        self.rng.integer(min as i32, max.max(min) as i32) as u32
    }

    /// `ChinookCombatDropState::update`.
    fn update_combat_drop(&mut self, id: u32) -> Ret {
        if self.objects[&id].dead {
            return Ret::Failure;
        }
        let now = self.frame;
        let c = self.chinook_ref(id);
        let (d, target) = (c.data.clone(), c.drop_target);
        let mut ropes = c.ropes.clone();
        let mut in_use = false;
        for rope in &mut ropes {
            // removeDoneRappellers: down, inside, or dead.
            rope.rappellers.retain(|r| {
                self.objects.get(r).is_some_and(|o| !o.dead && o.contained_by.is_none())
                    && self.height_above_terrain(*r) > 0.0
            });
            if rope.len < rope.max {
                rope.speed = (rope.speed + DEFAULT_GRAVITY.abs()).min(d.rope_drop_speed);
                rope.len += rope.speed;
                if d.wait_for_ropes {
                    rope.next_drop += 1;
                    continue;
                }
            }
            if now >= rope.next_drop
                && let Some(r) = self.potential_rappeller(id)
            {
                self.exit_object_via_door(id, r);
                let angle = self.objects[&id].angle;
                let o = self.objects.get_mut(&r).unwrap();
                o.position = rope.start;
                o.previous_position = rope.start;
                o.angle = angle;
                self.begin_rappel(r, target, d.rappel_speed);
                rope.rappellers.push(r);
                rope.next_drop = now.saturating_add(self.rope_delay(&d));
            }
            in_use |= !rope.rappellers.is_empty();
        }
        // Ropes still falling do not count as in use, but someone is waiting then.
        self.chinook_mut(id).ropes = ropes;
        if !in_use && self.potential_rappeller(id).is_none() { Ret::Success } else { Ret::Continue }
    }

    /// `aiRappelInto` (`AIRappelState::onEnter`).
    fn begin_rappel(&mut self, id: u32, target: Option<u32>, speed: f32) {
        if !self.has_ai(id) {
            return;
        }
        let frame = self.frame;
        self.remove_goal(id);
        let top = self.drop_building(target).map(|b| b.body.top);
        let p = self.objects[&id].position;
        let under = self.grid.destination(&self.map, [p[0], p[1]]);
        let dest_z = self.grid.height_at(&self.map, under) + top.unwrap_or(0.0);
        let rate = -speed.min(DEFAULT_GRAVITY.abs() * 30.0 * 2.5);
        let o = self.objects.get_mut(&id).unwrap();
        o.ai.begin(AiState::Rappel, frame);
        o.ai.cmd_from_ai = true;
        o.ai.rappel = Some(Rappel { target, rate, dest_z, building: top.is_some() });
        o.target = None;
        o.path.clear();
        // resetDynamicPhysics
        o.physics.vel = [0.0; 3];
        o.physics.accel = [0.0; 3];
        o.physics.allow_to_fall = true;
        o.physics.woken = true;
        if top.is_none() {
            o.layer = under.layer;
        }
        self.wake_ai(id);
        self.wake_physics(id);
    }

    /// `AIRappelState::update`.
    pub(crate) fn update_rappel(&mut self, id: u32) -> u32 {
        let Some(mut r) = self.objects[&id].ai.rappel else {
            self.end_order(id, Outcome::Failure);
            return 1;
        };
        let p = self.objects[&id].position;
        r.building &= self.drop_building(r.target).is_some();
        if !r.building {
            // Uneven ground, or the building went while they were on the rope.
            let layer = self.objects[&id].layer;
            r.dest_z = self.grid.height_at(&self.map, Waypoint { position: [p[0], p[1]], layer });
        }
        let o = self.objects.get_mut(&id).unwrap();
        o.ai.rappel = Some(r);
        // Gravity does the falling, no faster than the rope allows.
        o.physics.vel = [0.0, 0.0, o.physics.vel[2].max(r.rate)];
        if p[2] > r.dest_z {
            return 1;
        }
        o.position[2] = r.dest_z;
        o.physics.allow_to_fall = false;
        o.physics.vel = [0.0; 3];
        if r.building
            && let Some(b) = r.target
        {
            self.storm_building(id, b);
        }
        // Going in, dying or walking off has changed the state already.
        if self.objects.get(&id).is_some_and(|o| o.ai.state == AiState::Rappel && !o.ai.dead) {
            self.end_order(id, Outcome::Success);
        }
        1
    }

    /// Down on the roof: up to two enemies inside are killed, at the price of
    /// one's own life for the second; otherwise the soldier goes in.
    fn storm_building(&mut self, id: u32, building: u32) {
        const MAX_TO_KILL: u32 = 2;
        let normal = crate::body::DEATH_NORMAL;
        let mut killed = 0;
        while killed < MAX_TO_KILL {
            let enemy =
                self.riders_of(building).into_iter().find(|r| self.relationship(id, *r) == Relationship::Enemies);
            let Some(enemy) = enemy else { break };
            self.remove_from_contain(building, enemy);
            self.score_the_kill(id, enemy);
            self.kill(enemy, crate::body::DAMAGE_UNRESISTABLE, normal);
            killed += 1;
        }
        if killed == MAX_TO_KILL {
            self.kill(id, crate::body::DAMAGE_UNRESISTABLE, normal);
            return;
        }
        if self.valid_container_for(building, id, true) {
            self.end_order(id, Outcome::Success);
            self.add_to_contain(building, id);
            return;
        }
        // Full: they are put down beside it.
        let t = |i: u32| Self::bounding(&self.templates.objects[&self.objects[&i].template]).0;
        let offset = t(id).min(t(building));
        let angle = self.rng.real(std::f32::consts::PI, ih_math::TAU);
        let b = &self.objects[&building];
        let (at, facing) = (b.position, b.angle);
        let start = [at[0] + offset * ih_math::cos(angle), at[1] + offset * ih_math::sin(angle)];
        let start = [start[0], start[1], self.map.ground_height(start[0], start[1])];
        let o = self.objects.get_mut(&id).unwrap();
        o.position = start;
        o.previous_position = start;
        o.angle = facing;
        self.update_pos(id);
        if let Some(to) = self.find_position_around(start, 0.0, 200.0, None, None, 1e10) {
            let to = [to[0], to[1]];
            if self.begin_move_ignoring(id, to, AiState::FollowPath, Default::default(), Some(building)).is_ok() {
                self.objects.get_mut(&id).unwrap().ai.cmd_from_ai = true;
            }
        }
    }
}

fn move_ret(r: MoveRet) -> Ret {
    match r {
        MoveRet::Continue => Ret::Continue,
        MoveRet::Success => Ret::Success,
        MoveRet::Failure => Ret::Failure,
    }
}
