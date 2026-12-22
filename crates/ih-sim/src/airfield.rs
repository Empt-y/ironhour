//! Airfields, from `ParkingPlaceBehavior.cpp`: parking places, runway
//! reservations, repairs of parked aircraft, and the production exit that puts
//! new aircraft in their hangars.
//!
//! An airfield keeps a grid of places, one runway per column. A place is held
//! by an aircraft (parked or, usually, flying) or reserved for one still in
//! production; its door stays open while it is held. A runway serves one
//! aircraft at a time, with one more allowed to wait beside it for take-off.
//!
//! Not ported: aircraft carriers (`FlightDeckBehavior`), and handing parked
//! aircraft over with a captured airfield (buildings cannot change hands yet).
use crate::{Simulation, templates::Template};

/// `DOOR_NONE_NEEDED`: helicopters appear on the helipad.
pub const DOOR_NONE_NEEDED: u32 = u32::MAX - 1;
/// `HEAL_RATE_FRAMES`.
const HEAL_RATE_FRAMES: u32 = 30 / 5;
/// `APPROACH_DIST`: how far beyond the runway's end aircraft line up.
const APPROACH_DIST: f32 = 0.75;

/// `ParkingPlaceBehaviorModuleData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParkingData {
    pub rows: u32,
    pub cols: u32,
    pub approach_height: f32,
    pub deck_offset: f32,
    pub has_runways: bool,
    pub park_in_hangars: bool,
    pub heal_per_second: f32,
}
impl ParkingData {
    pub fn from_module(class: &str, b: &ih_ini::Block) -> Option<Self> {
        if class != "ParkingPlaceBehavior" {
            return None;
        }
        let mut d = Self::default();
        for f in b.fields() {
            let v = f.values();
            let num = || {
                v.first()
                    .and_then(|s| ih_ini::values::scan_real(s.trim_end_matches('%').as_bytes()).ok())
                    .unwrap_or(0.0)
            };
            let yes = || v.first().is_some_and(|s| s.eq_ignore_ascii_case("yes"));
            match f.name.as_str() {
                "NumRows" => d.rows = num().max(0.0) as u32,
                "NumCols" => d.cols = num().max(0.0) as u32,
                "ApproachHeight" => d.approach_height = num(),
                "LandingDeckHeightOffset" => d.deck_offset = num(),
                "HasRunways" => d.has_runways = yes(),
                "ParkInHangars" => d.park_in_hangars = yes(),
                "HealAmountPerSecond" => d.heal_per_second = num(),
                _ => {}
            }
        }
        Some(d)
    }
}

/// `ParkingPlaceInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Space {
    /// `m_objectInSpace` (0 when free).
    pub object: u32,
    pub reserved_for_exit: bool,
    pub door: u32,
    pub runway: usize,
    pub location: [f32; 3],
    pub angle: f32,
    pub prep: [f32; 3],
    pub hangar: [f32; 3],
    pub hangar_angle: f32,
}

/// `RunwayInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Runway {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub in_use_by: u32,
    pub next_in_line: u32,
    pub was_in_line: bool,
}

/// `ParkingPlaceBehavior` state. The helicopter rally point is the exit's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parking {
    pub data: ParkingData,
    /// `m_gotInfo`: the building is up and its places are known.
    pub built: bool,
    pub spaces: Vec<Space>,
    pub runways: Vec<Runway>,
    pub healing: Vec<u32>,
    pub next_heal: u32,
}
impl Parking {
    pub fn new(data: ParkingData) -> Self {
        Self { data, next_heal: u32::MAX, ..Default::default() }
    }
    pub(crate) fn hash(&self, h: &mut crate::state_hash::StateHash) {
        h.u32(u32::from(self.built));
        for s in &self.spaces {
            h.u32(s.object);
            h.u32(u32::from(s.reserved_for_exit));
        }
        for r in &self.runways {
            h.u32(r.in_use_by);
            h.u32(r.next_in_line);
            h.u32(u32::from(r.was_in_line));
        }
        for id in &self.healing {
            h.u32(*id);
        }
        h.u32(self.next_heal);
    }
}

/// `ParkingPlaceBehaviorInterface::PPInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceInfo {
    pub space: [f32; 3],
    pub angle: f32,
    pub prep: [f32; 3],
    pub start: [f32; 3],
    pub end: [f32; 3],
    /// `runwayApproach`, also `runwayExit`.
    pub approach: [f32; 3],
    pub takeoff_dist: f32,
}

fn helipad(t: &Template) -> bool {
    t.has_kind("PRODUCED_AT_HELIPAD")
}

impl Simulation {
    /// `getPP`: a working airfield.
    pub(crate) fn airfield(&self, id: u32) -> Option<u32> {
        let o = self.objects.get(&id)?;
        let sold = o.status & crate::construction::status_bits(&["SOLD"]) != 0;
        let usable =
            !o.dead && !sold && o.parking.is_some() && self.templates.objects[&o.template].has_kind("FS_AIRFIELD");
        usable.then_some(id)
    }
    fn parking_mut(&mut self, id: u32) -> Option<&mut Parking> {
        self.objects.get_mut(&id)?.parking.as_mut()
    }

    /// A bone of the airfield in the world, with its facing; the airfield's own
    /// place if the model does not have it.
    fn parking_bone(&self, id: u32, name: &str) -> ([f32; 3], f32) {
        let o = &self.objects[&id];
        let name = name.to_ascii_lowercase();
        let at = self.templates.condition_bones.get(&o.template).and_then(|b| b[0].get(&name));
        let turn = self.templates.bone_angles.get(&o.template).and_then(|b| b.get(&name)).copied().unwrap_or(0.0);
        match at {
            Some(p) => {
                (crate::production::transform(o.position, o.angle, *p), ih_math::angle_delta(0.0, o.angle + turn))
            }
            None => (o.position, o.angle),
        }
    }

    /// `buildInfo`: read the places once the airfield stands.
    fn parking_build(&mut self, id: u32) {
        let Some(o) = self.objects.get(&id) else { return };
        let Some(p) = &o.parking else { return };
        let sold = o.status & crate::construction::status_bits(&["SOLD"]) != 0;
        if p.built || sold || self.under_construction(id) {
            return;
        }
        let d = p.data;
        let mut spaces = Vec::new();
        for row in 1..=d.rows {
            for col in 1..=d.cols {
                let (hangar, hangar_angle) = self.parking_bone(id, &format!("Runway{col}Park{row}Han"));
                let (location, angle) = self.parking_bone(id, &format!("Runway{col}Parking{row}"));
                let (prep, _) = self.parking_bone(id, &format!("Runway{col}Prep{row}"));
                spaces.push(Space {
                    door: spaces.len() as u32,
                    runway: col as usize - 1,
                    location,
                    angle,
                    prep,
                    hangar,
                    hangar_angle,
                    ..Default::default()
                });
            }
        }
        let mut runways = Vec::new();
        if d.has_runways {
            for col in 1..=d.cols {
                let start = self.parking_bone(id, &format!("RunwayStart{col}")).0;
                let end = self.parking_bone(id, &format!("RunwayEnd{col}")).0;
                runways.push(Runway { start, end, ..Default::default() });
            }
        }
        let p = self.parking_mut(id).unwrap();
        p.spaces = spaces;
        p.runways = runways;
        p.built = true;
    }

    /// `purgeDead`: give up what lost aircraft held.
    fn parking_purge(&mut self, id: u32) {
        self.parking_build(id);
        let Some(p) = self.objects.get(&id).and_then(|o| o.parking.as_ref()) else { return };
        let gone = |o: u32| o != 0 && self.objects.get(&o).is_none_or(|o| o.dead);
        let mut p = p.clone();
        let mut doors = Vec::new();
        for s in p.spaces.iter_mut().filter(|s| gone(s.object)) {
            s.object = 0;
            s.reserved_for_exit = false;
            doors.push(s.door);
        }
        for r in &mut p.runways {
            if gone(r.in_use_by) {
                r.in_use_by = 0;
                r.was_in_line = false;
            }
            if gone(r.next_in_line) {
                r.next_in_line = 0;
            }
        }
        let count = p.healing.len();
        p.healing.retain(|h| !gone(*h));
        if p.healing.len() != count {
            p.next_heal = if p.healing.is_empty() { u32::MAX } else { self.frame + HEAL_RATE_FRAMES };
        }
        *self.parking_mut(id).unwrap() = p;
        for door in doors {
            self.hold_door_open(id, door, false);
        }
    }

    pub(crate) fn has_reserved_space(&self, airfield: u32, id: u32) -> bool {
        id != 0
            && self
                .objects
                .get(&airfield)
                .and_then(|o| o.parking.as_ref())
                .is_some_and(|p| p.spaces.iter().any(|s| s.object == id))
    }

    /// `hasAvailableSpaceFor` (the places must be known already).
    pub(crate) fn has_space_for(&self, airfield: u32, t: &Template) -> bool {
        let Some(p) = self.objects.get(&airfield).and_then(|o| o.parking.as_ref()).filter(|p| p.built) else {
            return false;
        };
        helipad(t)
            || p.spaces
                .iter()
                .any(|s| !s.reserved_for_exit && (s.object == 0 || self.objects.get(&s.object).is_none_or(|o| o.dead)))
    }

    /// `reserveSpace`: the aircraft's place, or a free one.
    pub(crate) fn reserve_space(&mut self, airfield: u32, id: u32, offset: f32) -> Option<PlaceInfo> {
        self.parking_purge(airfield);
        let p = self.parking_mut(airfield)?;
        let i = p
            .spaces
            .iter()
            .position(|s| s.object == id)
            .or_else(|| p.spaces.iter().position(|s| s.object == 0 && !s.reserved_for_exit))?;
        let s = &mut p.spaces[i];
        s.object = id;
        s.reserved_for_exit = false;
        let (door, angle) = (s.door, s.angle);
        let mut info = self.place_info(airfield, id)?;
        info.space[0] += offset * ih_math::cos(angle);
        info.space[1] += offset * ih_math::sin(angle);
        self.hold_door_open(airfield, door, true);
        Some(info)
    }

    /// `calcPPInfo`.
    pub(crate) fn place_info(&self, airfield: u32, id: u32) -> Option<PlaceInfo> {
        let p = self.objects.get(&airfield)?.parking.as_ref()?;
        let s = p.spaces.iter().find(|s| s.object == id)?;
        // A field without runways has none to index; its place stands in.
        let r = p.runways.get(s.runway).copied().unwrap_or(Runway { start: s.prep, end: s.prep, ..Default::default() });
        let along = [r.end[0] - r.start[0], r.end[1] - r.start[1], r.end[2] - r.start[2]];
        let mut info = PlaceInfo {
            space: if p.data.park_in_hangars { s.hangar } else { s.location },
            angle: if p.data.park_in_hangars { s.hangar_angle } else { s.angle },
            prep: s.prep,
            start: r.start,
            end: r.end,
            approach: [
                r.end[0] + along[0] * APPROACH_DIST,
                r.end[1] + along[1] * APPROACH_DIST,
                r.end[2] + p.data.approach_height + p.data.deck_offset,
            ],
            takeoff_dist: ih_math::sqrt(along[0] * along[0] + along[1] * along[1] + along[2] * along[2]),
        };
        if p.runways.iter().any(|r| r.in_use_by == id && r.was_in_line) {
            info.start = info.prep;
        }
        Some(info)
    }

    pub(crate) fn release_space(&mut self, airfield: u32, id: u32) {
        self.parking_purge(airfield);
        let Some(p) = self.parking_mut(airfield) else { return };
        let mut doors = Vec::new();
        for s in p.spaces.iter_mut().filter(|s| s.object == id) {
            s.object = 0;
            s.reserved_for_exit = false;
            doors.push(s.door);
        }
        for door in doors {
            self.hold_door_open(airfield, door, false);
        }
    }

    /// `reserveRunway`: true once the aircraft has its runway.
    pub(crate) fn reserve_runway(&mut self, airfield: u32, id: u32, landing: bool) -> bool {
        self.parking_purge(airfield);
        let Some(p) = self.parking_mut(airfield) else { return false };
        let Some(runway) = p.spaces.iter().find(|s| s.object == id).map(|s| s.runway) else { return false };
        // No runway to wait for.
        let Some(r) = p.runways.get_mut(runway) else { return true };
        if r.in_use_by == id {
            return true;
        }
        if r.in_use_by == 0 {
            r.in_use_by = id;
            r.was_in_line = r.next_in_line == id;
            if r.was_in_line {
                r.next_in_line = 0;
            }
            return true;
        }
        if !landing && r.next_in_line == 0 {
            r.next_in_line = id;
        }
        false
    }

    /// `transferRunwayReservationToNextInLineForTakeoff`.
    pub(crate) fn transfer_runway(&mut self, airfield: u32, id: u32) {
        self.parking_purge(airfield);
        let Some(p) = self.parking_mut(airfield) else { return };
        for r in p.runways.iter_mut().filter(|r| r.in_use_by == id && r.next_in_line != 0) {
            r.in_use_by = r.next_in_line;
            r.was_in_line = true;
            r.next_in_line = 0;
        }
    }

    pub(crate) fn release_runway(&mut self, airfield: u32, id: u32) {
        self.parking_purge(airfield);
        let Some(p) = self.parking_mut(airfield) else { return };
        for r in &mut p.runways {
            if r.in_use_by == id {
                r.in_use_by = 0;
                r.was_in_line = false;
            }
            if r.next_in_line == id {
                r.next_in_line = 0;
            }
        }
    }

    /// `setHealee`.
    pub(crate) fn set_healee(&mut self, airfield: u32, id: u32, add: bool) {
        let next = self.frame + HEAL_RATE_FRAMES;
        let Some(p) = self.parking_mut(airfield) else { return };
        if p.healing.contains(&id) == add {
            return;
        }
        if add {
            p.healing.push(id);
        } else {
            p.healing.retain(|h| *h != id);
        }
        p.next_heal = if p.healing.is_empty() { u32::MAX } else { next };
    }

    /// `ParkingPlaceBehavior::update`.
    pub(crate) fn parking_update(&mut self, id: u32) -> u32 {
        self.parking_purge(id);
        let now = self.frame;
        let Some(p) = self.parking_mut(id) else { return 1 };
        if now >= p.next_heal {
            p.next_heal = now + HEAL_RATE_FRAMES;
            let amount = HEAL_RATE_FRAMES as f32 * p.data.heal_per_second * (1.0 / 30.0);
            for healee in p.healing.clone() {
                self.attempt_healing(healee, amount, id);
            }
        }
        1
    }

    /// `killAllParkedUnits`: the airfield died or is being sold.
    // Also on the airfield's own death and sale (`ParkingPlaceBehavior::onDie`).
    pub(crate) fn kill_parked(&mut self, id: u32) {
        self.parking_purge(id);
        let Some(p) = self.objects.get(&id).and_then(|o| o.parking.as_ref()) else { return };
        let parked: Vec<u32> = p.spaces.iter().map(|s| s.object).filter(|o| *o != 0).collect();
        for unit in parked {
            let Some(o) = self.objects.get(&unit).filter(|o| !o.dead) else { continue };
            let on_runway = o.jet.as_ref().is_some_and(|j| j.takeoff || j.landing);
            if self.height_above_terrain(unit) > 0.0 && !on_runway {
                continue;
            }
            self.kill(unit, crate::body::DAMAGE_UNRESISTABLE, crate::body::DEATH_NORMAL);
        }
        self.parking_purge(id);
    }

    /// `reserveDoorForExit`.
    pub(crate) fn reserve_parking_door(&mut self, id: u32, unit: &str) -> Option<u32> {
        self.parking_purge(id);
        if helipad(self.templates.objects.get(unit)?) {
            return Some(DOOR_NONE_NEEDED);
        }
        let s = self.parking_mut(id)?.spaces.iter_mut().find(|s| s.object == 0 && !s.reserved_for_exit)?;
        s.reserved_for_exit = true;
        Some(s.door)
    }

    /// `unreserveDoorForExit`.
    pub(crate) fn unreserve_parking_door(&mut self, id: u32, door: u32) {
        if let Some(s) = self.parking_mut(id).and_then(|p| p.spaces.iter_mut().find(|s| s.door == door)) {
            s.object = 0;
            s.reserved_for_exit = false;
        }
    }

    /// `ParkingPlaceBehavior::exitObjectViaDoor`: a jet starts in its hangar and
    /// taxis to its place; a helicopter lifts off from the helipad.
    pub(crate) fn exit_airfield(&mut self, id: u32, unit: &str, door: u32) -> Result<u32, crate::SimError> {
        let owner = self.objects[&id].owner;
        let field = self.objects[&id].position;
        if door == DOOR_NONE_NEEDED {
            let (at, angle) = self.parking_bone(id, "HeliPark01");
            let new = self.create_object(unit, at, angle, 0, owner)?;
            if let Some(j) = self.objects.get_mut(&new).unwrap().jet.as_mut() {
                j.producer = id;
            }
            let rally = self.objects[&id].exit.as_ref().and_then(|e| e.rally).unwrap_or([at[0], at[1]]);
            if self.has_ai(new) {
                // aiMoveToPosition(CMD_FROM_AI)
                let r = self.begin_move_ignoring(new, rally, crate::ai::AiState::MoveTo, Default::default(), Some(id));
                match r {
                    Ok(()) => self.objects.get_mut(&new).unwrap().ai.cmd_from_ai = true,
                    Err(e) => self.events.push(format!("frame {}: produced {new} cannot exit: {e}", self.frame)),
                }
            }
            return Ok(new);
        }
        let space = self
            .parking_mut(id)
            .and_then(|p| p.spaces.iter().position(|s| s.object == 0 && s.reserved_for_exit && s.door == door));
        let Some(space) = space else {
            return Err(crate::SimError(format!("airfield {id} has no place kept at door {door}")));
        };
        let s = self.objects[&id].parking.as_ref().unwrap().spaces[space];
        let new = self.create_object(unit, s.hangar, s.hangar_angle, 0, owner)?;
        let s = &mut self.parking_mut(id).unwrap().spaces[space];
        s.object = new;
        s.reserved_for_exit = false;
        let offset = self.objects[&new].jet.as_ref().map_or(0.0, |j| j.data.parking_offset);
        let place = self.reserve_space(id, new, offset).map_or(field, |i| i.space);
        if let Some(j) = self.objects.get_mut(&new).unwrap().jet.as_mut() {
            j.producer = id;
            self.jet_leave_hangar(new);
        } else if self.has_ai(new) {
            // aiFollowExitProductionPath(CMD_FROM_AI)
            let to = [place[0], place[1]];
            let _ = self.begin_move_ignoring(new, to, crate::ai::AiState::FollowPath, Default::default(), Some(id));
            self.objects.get_mut(&new).unwrap().ai.cmd_from_ai = true;
        }
        Ok(new)
    }

    /// `Object::getHeightAboveTerrain`.
    pub(crate) fn height_above_terrain(&self, id: u32) -> f32 {
        let o = &self.objects[&id];
        let at = crate::terrain::Waypoint { position: [o.position[0], o.position[1]], layer: o.layer };
        o.position[2] - self.grid.height_at(&self.map, at)
    }
}
