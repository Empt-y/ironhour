//! Faction build plans from AI::parseSkirmishBuildList and AISkirmishPlayer.
use super::*;
use crate::navigation::CELL;

/// `SUPPLY_CENTER_CLOSE_DIST`.
const SUPPLY_CENTER_CLOSE: f32 = 20.0 * CELL;

/// The AI's outward search around a place: the edges of growing squares, up to
/// half `limit` away. `stride` 2 is the skirmish base spacing, with its
/// original offsets. The original carries on past a hit on the first pair of
/// edges and may lose it; this takes the first.
fn widening_search(at: [f32; 2], limit: f32, stride: f32, legal: impl Fn([f32; 2]) -> bool) -> Option<[f32; 2]> {
    let skirmish = stride > 1.0;
    let mut size = 0.0;
    while size < limit {
        if skirmish {
            size += 2.0 * CELL;
        }
        let offset = size / 2.0;
        for vertical in [false, true] {
            let mut along = -offset;
            while along <= offset {
                if skirmish {
                    along += CELL;
                }
                for across in [-offset, size - offset] {
                    let d = if vertical { [across, along] } else { [along, across] };
                    let p = [at[0] + d[0], at[1] + d[1]];
                    if legal(p) {
                        return Some(p);
                    }
                }
                along += CELL;
            }
        }
        size += 2.0 * CELL;
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct Building {
    pub template: String,
    pub position: [f32; 2],
    pub angle: f32,
    pub object: Option<u32>,
    /// Asked for by a script. The original never clears this, so a lost building
    /// is replaced however few `Rebuilds` it has: those limit automatic builds
    /// only, which its skirmish AI never starts except for power.
    pub priority: bool,
    pub automatic: bool,
    /// `m_objectTimestamp`: when the building was lost (0 if it was not).
    pub lost_frame: u32,
}
#[derive(Clone, Debug, Default)]
pub struct Base {
    pub buildings: Vec<Building>,
    pub enabled: bool,
    pub units: bool,
    pub next_frame: u32,
    pub gatherers: u32,
    pub center: [f32; 2],
    pub radius: f32,
    pub defense: String,
    /// `SideInfo`'s `SkillSet1` to `SkillSet5`: the sciences to buy.
    pub skills: Vec<Vec<String>>,
    pub defense_extra: f32,
    pub front_count: u32,
    pub flank_count: u32,
    /// `m_curWarehouseID`: the supply source of the last supply building.
    pub warehouse: Option<u32>,
    /// The replacement dozer in production: (factory, production id).
    pub dozer_order: Option<(u32, u32)>,
}

fn field(b: &ih_ini::Block, name: &str) -> Vec<String> {
    b.fields().filter(|f| f.name == name).last().map(|f| f.values()).unwrap_or_default()
}
fn yes(b: &ih_ini::Block, name: &str) -> bool {
    field(b, name).first().is_some_and(|v| v.eq_ignore_ascii_case("yes"))
}

impl Simulation {
    pub(crate) fn supply_spawn_update(&mut self, id: u32, index: usize) -> u32 {
        if self.objects[&id].dead {
            return crate::scheduler::FOREVER;
        }
        if self.under_construction(id) {
            return 1;
        }
        let tag = self.objects[&id].modules[index].tag.clone();
        let block = self.templates.objects[&self.objects[&id].template].modules_block(&tag);
        let Some(unit) = field(&block, "SpawnTemplateName").first().cloned() else { return crate::scheduler::FOREVER };
        match self.exit_object(id, &unit) {
            Ok(_) => crate::scheduler::FOREVER,
            Err(err) => {
                self.events.push(format!("supply spawn: {err}"));
                30
            }
        }
    }
    /// The centre of a player's structures (`getPlayerStructureBounds`).
    fn structure_center(&self, player: u32) -> Option<[f32; 2]> {
        let mut bounds: Option<([f32; 2], [f32; 2])> = None;
        for o in self.objects.values() {
            if o.owner == player && !o.dead && self.templates.objects[&o.template].has_kind("STRUCTURE") {
                let (lo, hi) = bounds.get_or_insert(([o.position[0], o.position[1]], [o.position[0], o.position[1]]));
                for i in 0..2 {
                    lo[i] = lo[i].min(o.position[i]);
                    hi[i] = hi[i].max(o.position[i]);
                }
            }
        }
        bounds.map(|(lo, hi)| [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5])
    }

    /// `findSupplyCenter`: the source nearest the base worth `minimum` that has
    /// none of our supply buildings by it and is not on the enemy's side of the
    /// map; the wanted worth halves until one is found.
    fn find_supply_source(&self, player: u32, base: &Base, enemy: Option<u32>, mut minimum: i32) -> Option<u32> {
        let enemy = enemy.and_then(|e| self.structure_center(e));
        let sqr = |p: [f32; 3], q: [f32; 2]| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
        loop {
            let best = self
                .objects
                .values()
                .filter(|o| {
                    let t = &self.templates.objects[&o.template];
                    !o.dead
                        && o.dock.as_ref().is_some_and(|d| {
                            d.kind == crate::supply::DockKind::Warehouse
                                && d.boxes.saturating_mul(self.templates.supply_box_value as i32) >= minimum
                        })
                        && self.players_relationship(player, o.owner) != crate::weapons::Relationship::Enemies
                        && enemy.is_none_or(|e| sqr(o.position, base.center) * 0.4 <= sqr(o.position, e) * 0.6)
                        && {
                            let radius = SUPPLY_CENTER_CLOSE + t.collision_radius();
                            !self.objects.values().any(|c| {
                                let ct = &self.templates.objects[&c.template];
                                c.owner == player
                                    && !c.dead
                                    && ct.has_kind("CASH_GENERATOR")
                                    && ih_math::sqrt(sqr(c.position, [o.position[0], o.position[1]]))
                                        <= radius + ct.collision_radius()
                            })
                        }
                })
                .min_by(|a, b| sqr(a.position, base.center).total_cmp(&sqr(b.position, base.center)))
                .map(|o| o.id);
            minimum /= 2;
            if best.is_some() || minimum <= 100 {
                return best;
            }
        }
    }

    /// `buildBySupplies`: a supply centre goes by the best source on the base's
    /// side; anything else (defences) by the last one used, towards the enemy.
    pub(super) fn request_supply_building(&mut self, e: &mut ScriptEngine, player: u32, name: &str, minimum: i32) {
        let Some(base) = e.bases.get(&player) else { return };
        let Some(t) = self.templates.objects.get(name) else { return };
        // Scripts may ask again before the first is placed; one request is enough.
        if base.buildings.iter().any(|b| b.template == name && b.priority && b.object.is_none() && b.lost_frame == 0) {
            return;
        }
        let enemy = e.enemies.get(&player).copied();
        let cash = t.has_kind("CASH_GENERATOR");
        let last = base.warehouse.filter(|w| !cash && self.objects.get(w).is_some_and(|o| !o.dead));
        let Some(source) = last.or_else(|| self.find_supply_source(player, base, enemy, minimum)) else { return };
        let o = &self.objects[&source];
        let at = [o.position[0], o.position[1]];
        let (from, radius) = match (cash, enemy.and_then(|e| self.structure_center(e))) {
            (false, Some(enemy)) => (enemy, self.templates.objects[&o.template].collision_radius()),
            _ => (base.center, 3.0 * CELL),
        };
        let offset = [at[0] - from[0], at[1] - from[1]];
        let length = ih_math::length(offset).max(1.0);
        let near = [at[0] - offset[0] / length * radius, at[1] - offset[1] / length * radius];
        let angle = t.number("PlacementViewAngle", 0.0).to_radians();
        let legal =
            |p: [f32; 2]| self.location_legal(name, p, angle, None, true) == crate::construction::LegalBuild::Ok;
        let position = if legal(near) {
            near
        } else {
            widening_search(near, 2.0 * SUPPLY_CENTER_CLOSE, 1.0, legal).unwrap_or(near)
        };
        let base = e.bases.get_mut(&player).unwrap();
        base.warehouse = Some(source);
        base.buildings.push(Building {
            template: name.to_string(),
            position,
            angle,
            priority: true,
            ..Default::default()
        });
        base.next_frame = self.frame;
    }

    /// `buildSpecificBuildingNearestTeam`: at or beside a team, if there is room.
    pub(super) fn request_building_near(&mut self, e: &mut ScriptEngine, player: u32, name: &str, at: [f32; 2]) {
        let Some(base) = e.bases.get_mut(&player) else { return };
        let Some(t) = self.templates.objects.get(name) else { return };
        let angle = t.number("PlacementViewAngle", 0.0).to_radians();
        let legal =
            |p: [f32; 2]| self.location_legal(name, p, angle, None, true) == crate::construction::LegalBuild::Ok;
        let position = if legal(at) { Some(at) } else { widening_search(at, 2.0 * SUPPLY_CENTER_CLOSE, 1.0, legal) };
        if let Some(position) = position {
            base.buildings.push(Building {
                template: name.to_string(),
                position,
                angle,
                priority: true,
                ..Default::default()
            });
            base.next_frame = self.frame;
        }
    }

    /// Translate the faction build list about its command center into this start's base.
    pub fn configure_script_bases(&mut self, defs: &ih_ini::definitions::Definitions) {
        let Some(mut e) = self.script_engine.take() else { return };
        for player in e.players.iter().filter(|p| p.ai.is_some()) {
            let center = self
                .objects
                .values()
                .find(|o| o.owner == player.player && self.templates.objects[&o.template].has_kind("COMMANDCENTER"));
            let Some(center) = center else { continue };
            let mut plan = None;
            for data in defs.ordered("AIData") {
                data.walk(&mut |b, _| {
                    if b.kind == "SkirmishBuildList" && b.args().first() == Some(&player.side) {
                        plan = Some(b.clone());
                    }
                });
            }
            let Some(plan) = plan else { continue };
            let mut buildings = vec![];
            plan.walk(&mut |b, _| {
                if b.kind != "Structure" {
                    return;
                }
                let Some(template) = b.args().first().cloned() else { return };
                let loc = field(b, "Location");
                let xy = |key: &str| loc.iter().find_map(|v| v.strip_prefix(key)?.parse::<f32>().ok()).unwrap_or(0.0);
                buildings.push(Building {
                    template,
                    position: [xy("X:"), xy("Y:")],
                    angle: field(b, "Angle").first().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0).to_radians(),
                    object: None,
                    priority: yes(b, "InitiallyBuilt"),
                    automatic: yes(b, "AutomaticallyBuild"),
                    lost_frame: 0,
                });
            });
            let Some(anchor) = buildings
                .iter()
                .position(|b| self.templates.objects.get(&b.template).is_some_and(|t| t.has_kind("COMMANDCENTER")))
            else {
                continue;
            };
            let origin = buildings[anchor].position;
            let lo = [0.0; 2];
            let size = self
                .map
                .boundaries
                .first()
                .copied()
                .unwrap_or([self.map.width - 2 * self.map.border, self.map.height - 2 * self.map.border]);
            let hi = [lo[0] + size[0] as f32 * 10.0, lo[1] + size[1] as f32 * 10.0];
            let x = ((center.position[0] - lo[0]) / ((hi[0] - lo[0]) / 3.0)).clamp(0.0, 2.0) as usize;
            let y = ((center.position[1] - lo[1]) / ((hi[1] - lo[1]) / 3.0)).clamp(0.0, 2.0) as usize;
            let rotate = defs
                .ordered("AIData")
                .filter_map(|b| field(b, "RotateSkirmishBases").first().cloned())
                .last()
                .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
            let angles = [0.0, 0.25, 0.5, -0.25, 0.0, 0.75, -0.5, -0.75, 1.0];
            let angle = (if rotate { angles[y * 3 + x] } else { 0.0 } + 0.75) * std::f32::consts::PI;
            let (s, c) = (ih_math::sin(angle), ih_math::cos(angle));
            for b in &mut buildings {
                let d = [b.position[0] - origin[0], b.position[1] - origin[1]];
                b.position = [center.position[0] + d[0] * c - d[1] * s, center.position[1] + d[1] * c + d[0] * s];
            }
            buildings[anchor].object = Some(center.id);
            let mut gatherers = 1;
            let mut defense = String::new();
            let mut defense_extra = 0.0;
            let mut skills = vec![];
            for data in defs.ordered("AIData") {
                if let Some(v) =
                    field(data, "SkirmishBaseDefenseExtraDistance").first().and_then(|v| v.parse::<f32>().ok())
                {
                    defense_extra = v;
                }
                data.walk(&mut |b, _| {
                    if b.kind == "SideInfo" && b.args().first() == Some(&player.side) {
                        defense = field(b, "BaseDefenseStructure1").first().cloned().unwrap_or_default();
                        skills = (1..=5)
                            .map(|i| {
                                b.blocks()
                                    .filter(|s| s.kind == format!("SkillSet{i}"))
                                    .flat_map(|s| s.fields().filter(|f| f.name == "Science"))
                                    .filter_map(|f| f.values().first().cloned())
                                    .collect()
                            })
                            .collect();
                        let key = match player.ai.unwrap() {
                            Difficulty::Easy => "ResourceGatherersEasy",
                            Difficulty::Normal => "ResourceGatherersNormal",
                            Difficulty::Hard => "ResourceGatherersHard",
                        };
                        gatherers = field(b, key).first().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) + 1;
                    }
                });
            }
            let mut base_center = [0.0; 2];
            for b in &buildings {
                base_center[0] += b.position[0];
                base_center[1] += b.position[1];
            }
            for v in &mut base_center {
                *v /= buildings.len().max(1) as f32;
            }
            let base_radius = buildings
                .iter()
                .filter_map(|b| {
                    self.templates.objects.get(&b.template).map(|t| {
                        let radius = t.collision_radius() * 0.4;
                        ih_math::length([
                            (b.position[0] - base_center[0]).abs() + radius,
                            (b.position[1] - base_center[1]).abs() + radius,
                        ])
                    })
                })
                .fold(0.0, f32::max);
            e.bases.insert(
                player.player,
                Base {
                    buildings,
                    enabled: false,
                    units: false,
                    next_frame: 0,
                    gatherers,
                    center: base_center,
                    radius: base_radius,
                    defense,
                    defense_extra,
                    skills,
                    ..Default::default()
                },
            );
        }
        self.script_engine = Some(e);
    }

    fn skirmish_start_position(
        &mut self,
        around: [f32; 3],
        base_radius: f32,
        unit: &str,
        ignore: Option<u32>,
    ) -> Option<[f32; 3]> {
        let radius = self.templates.objects[unit].collision_radius();
        let start = self.rng.real(0.0, ih_math::TAU);
        let mut distance = base_radius * 0.7;
        while distance <= base_radius * 1.3 + radius * 2.0 + 50.0 {
            for step in 0..64 {
                let angle = start + step as f32 * ih_math::TAU / 64.0;
                let x = around[0] + distance * ih_math::cos(angle);
                let y = around[1] + distance * ih_math::sin(angle);
                let z = self.map.ground_height(x, y);
                if (z - around[2]).abs() > 10.0
                    || !self.grid.passable_on(0, (x / 10.0) as i32, (y / 10.0) as i32, radius)
                {
                    continue;
                }
                if self.partition.candidates([x, y], radius, radius + self.collision_radius_bound).iter().any(|id| {
                    if Some(*id) == ignore {
                        return false;
                    }
                    let o = &self.objects[id];
                    !o.dead
                        && o.body.collides
                        && o.status & crate::body::status::NO_COLLISIONS == 0
                        && (o.position[0] - x).powi(2) + (o.position[1] - y).powi(2)
                            < (radius + Self::bounding(&self.templates.objects[&o.template]).0).powi(2)
                }) {
                    continue;
                }
                return Some([x, y, z]);
            }
            distance += 5.0;
        }
        None
    }

    /// Keep starting units outside terrain/structure cells inflated by their own radius.
    pub fn clear_skirmish_start_positions(&mut self, players: &[SkirmishPlayer]) -> Result<(), crate::SimError> {
        for player in players {
            let Some(center) = self
                .objects
                .values()
                .find(|o| o.owner == player.player && self.templates.objects[&o.template].has_kind("COMMANDCENTER"))
                .cloned()
            else {
                continue;
            };
            let radius = Self::bounding(&self.templates.objects[&center.template]).1;
            let ids: Vec<_> =
                self.objects.values().filter(|o| o.owner == player.player && o.dozer.is_some()).map(|o| o.id).collect();
            for id in ids {
                let o = &self.objects[&id];
                let r = self.templates.objects[&o.template].collision_radius();
                if self.grid.passable_on(0, (o.position[0] / 10.0) as i32, (o.position[1] / 10.0) as i32, r) {
                    continue;
                }
                let around = [center.position[0], center.position[1] - radius / 2.0, center.position[2]];
                let template = self.objects[&id].template.clone();
                let at = self.skirmish_start_position(around, radius, &template, Some(id)).ok_or_else(|| {
                    crate::SimError(format!(
                        "no passable start for {id} {template}, center {:?}, base radius {radius}, unit radius {r}",
                        center.position
                    ))
                })?;
                self.forget_cells(id);
                let o = self.objects.get_mut(&id).unwrap();
                o.position = at;
                o.previous_position = at;
                self.update_pos(id);
                self.rebuild_partition_now();
            }
        }
        Ok(())
    }

    pub fn spawn_skirmish_armies(
        &mut self,
        defs: &ih_ini::definitions::Definitions,
        players: &[SkirmishPlayer],
        money: u32,
    ) -> Result<(), crate::SimError> {
        for player in players {
            let side = defs.ordered("PlayerTemplate").find(|b| field(b, "Side").first() == Some(&player.side));
            let Some(side) = side else { return Err(crate::SimError(format!("missing faction {}", player.side))) };
            let waypoint = format!("Player_{}_Start", player.start + 1);
            let start = self
                .map
                .objects
                .iter()
                .find(|o| o.properties.ascii("waypointName").is_some_and(|n| n.eq_ignore_ascii_case(&waypoint)))
                .map(|o| o.position)
                .ok_or_else(|| crate::SimError(format!("missing {waypoint}")))?;
            let mut radius = 100.0;
            if let Some(building) = field(side, "StartingBuilding").first() {
                self.spawn(building, [start[0], start[1]], player.player)?;
                radius = Self::bounding(&self.templates.objects[building]).1;
            }
            let mut around = start;
            around[1] -= radius / 2.0;
            if let Some(rally) = self.map.objects.iter().find(|o| {
                o.properties
                    .ascii("waypointName")
                    .is_some_and(|n| n.eq_ignore_ascii_case(&format!("Player_{}_Rally", player.start + 1)))
            }) {
                around = rally.position;
            }
            around[2] = self.map.ground_height(around[0], around[1]);
            for i in 0..10 {
                if let Some(unit) =
                    field(side, &format!("StartingUnit{i}")).first().filter(|v| !v.eq_ignore_ascii_case("none"))
                {
                    let at = self
                        .skirmish_start_position(around, radius, unit, None)
                        .ok_or_else(|| crate::SimError(format!("no legal starting position for {unit}")))?;
                    self.spawn(unit, [at[0], at[1]], player.player)?;
                }
            }
            self.player(player.player).deposit(money);
            for science in field(side, "IntrinsicSciences").iter().filter(|s| !s.eq_ignore_ascii_case("none")) {
                self.player(player.player).sciences.insert(science.clone());
            }
        }
        Ok(())
    }

    /// A building or dozer was finished: the AI looks at its base again at once
    /// (`onStructureProduced`, `onUnitProduced`).
    pub(crate) fn script_base_ready(&mut self, player: u32) {
        let frame = self.frame;
        if let Some(base) = self.script_engine.as_mut().and_then(|e| e.bases.get_mut(&player)) {
            base.next_frame = frame;
        }
    }

    /// `isLocationSafe`: no visible enemies but harvesters and dozers around.
    fn location_safe(&self, player: u32, at: [f32; 2], name: &str) -> bool {
        let radius = self.templates.ai.supply_safe_radius + self.templates.objects[name].collision_radius();
        let bits = crate::stealth::bits();
        !self.objects.values().any(|o| {
            let t = &self.templates.objects[&o.template];
            !o.dead
                && o.contained_by.is_none()
                && self.players_relationship(player, o.owner) == crate::weapons::Relationship::Enemies
                && (o.status & bits.stealthed == 0 || o.status & bits.detected != 0)
                && !["HARVESTER", "DOZER", "INERT"].iter().any(|k| t.has_kind(k))
                && ih_math::length([o.position[0] - at[0], o.position[1] - at[1]]) <= radius + t.collision_radius()
        })
    }

    /// `findDozer`: the nearest idle dozer, else one that is only repairing;
    /// never one that is building or gathering. With none at all, orders one.
    fn find_script_dozer(&mut self, base: &mut Base, player: u32, at: [f32; 2]) -> Option<u32> {
        let mut any = false;
        let mut idle: Option<(f32, u32)> = None;
        let mut busy = None;
        for o in self.objects.values().filter(|o| o.owner == player && !o.dead) {
            let Some(d) = &o.dozer else { continue };
            let pending = d.tasks.iter().any(|t| t.target.is_some());
            if !pending && o.truck.as_ref().is_some_and(|t| t.force_wanting || d.worker == Some(true)) {
                continue;
            }
            any = true;
            if o.disabled.any() || d.tasks[crate::construction::TASK_BUILD].target.is_some() {
                continue;
            }
            if pending {
                busy = busy.or(Some(o.id));
                continue;
            }
            let distance = (o.position[0] - at[0]).powi(2) + (o.position[1] - at[1]).powi(2);
            if idle.is_none_or(|(best, _)| distance < best) {
                idle = Some((distance, o.id));
            }
        }
        if !any {
            self.queue_script_dozer(base, player);
        }
        idle.map(|(_, id)| id).or(busy)
    }

    /// `queueDozer`: one at a time, at an idle factory if there is one.
    fn queue_script_dozer(&mut self, base: &mut Base, player: u32) {
        if let Some((factory, production)) = base.dozer_order
            && self
                .objects
                .get(&factory)
                .and_then(|o| o.production.as_ref())
                .is_some_and(|p| p.queue.iter().any(|entry| entry.id == production))
        {
            return;
        }
        base.dozer_order = None;
        let sold = crate::construction::status_bits(&["SOLD"]);
        let mut best: Option<(bool, u32, String)> = None;
        for o in self.objects.values() {
            let Some(production) = &o.production else { continue };
            if o.owner != player || o.dead || o.status & sold != 0 || self.under_construction(o.id) {
                continue;
            }
            let busy = !production.queue.is_empty();
            if best.as_ref().is_some_and(|(b, _, _)| *b <= busy) {
                continue;
            }
            let set = self.templates.objects[&o.template].values("CommandSet").first().cloned().unwrap_or_default();
            let unit = self
                .templates
                .command_sets
                .get(&set)
                .into_iter()
                .flatten()
                .filter_map(|b| self.templates.command_buttons.get(b))
                .find(|(command, unit)| {
                    command == "UNIT_BUILD"
                        && self.templates.objects.get(unit).is_some_and(|t| t.has_kind("DOZER"))
                        && self.can_make_unit(o.id, unit) == crate::production::CanMake::Ok
                })
                .map(|(_, unit)| unit.clone());
            if let Some(unit) = unit {
                best = Some((busy, o.id, unit));
            }
        }
        if let Some((_, factory, unit)) = best
            && let Ok(production) = self.queue_create_unit(factory, &unit)
        {
            base.dozer_order = Some((factory, production));
        }
    }

    /// `buildStructureWithDozer`: at the planned place, else at the nearest
    /// legal one around it. With none, or no way there, the AI cheats: it builds
    /// at the plan unless enemies are there, and moves its dozer to the site.
    fn build_with_script_dozer(
        &mut self,
        base: &mut Base,
        player: u32,
        name: &str,
        plan: [f32; 2],
        angle: f32,
    ) -> Option<u32> {
        let dozer = self.find_script_dozer(base, player, plan)?;
        if self.money(player) < self.cost_to_build(&self.templates.objects[name], player)
            || self.can_make_unit(dozer, name) != crate::production::CanMake::Ok
            || !self.location_clear_of_enemies(name, plan, angle, dozer)
        {
            return None;
        }
        let legal =
            |p: [f32; 2]| self.location_legal(name, p, angle, Some(dozer), true) == crate::construction::LegalBuild::Ok;
        let at = if legal(plan) { plan } else { widening_search(plan, 120.0 * CELL, 2.0, legal).unwrap_or(plan) };
        let o = &self.objects[&dozer];
        let from = crate::terrain::Waypoint { position: [o.position[0], o.position[1]], layer: o.layer };
        if !self.grid.quick_path_exists(from, crate::terrain::Waypoint::ground(at), 0.0) {
            self.forget_cells(dozer);
            let z = self.map.ground_height(at[0], at[1]);
            let o = self.objects.get_mut(&dozer).unwrap();
            o.position = [at[0], at[1], z];
            o.previous_position = o.position;
            o.layer = 0;
            self.update_pos(dozer);
            self.rebuild_partition_now();
        }
        match self.build_object_now(dozer, name, at, angle) {
            Ok(id) => Some(id),
            Err(err) => {
                self.events.push(format!("AI player {player}: {err}"));
                None
            }
        }
    }

    /// `AISkirmishPlayer::doBaseBuilding` and `processBaseBuilding`.
    pub(super) fn update_script_buildings(&mut self, e: &mut ScriptEngine) {
        for (&player, base) in &mut e.bases {
            if !base.enabled || self.frame < base.next_frame {
                continue;
            }
            // Checked every two seconds, or at once when something finishes.
            base.next_frame = self.frame + 60;
            let (supply, demand) = self.energy(player);
            let under_powered = supply < demand;
            let mut power_coming = false;
            let mut plan = None;
            let mut power_plan = None;
            for i in 0..base.buildings.len() {
                let (name, position) = (base.buildings[i].template.clone(), base.buildings[i].position);
                let Some(t) = self.templates.objects.get(&name) else { continue };
                let power = t.has_kind("FS_POWER") && !t.has_kind("CASH_GENERATOR");
                if let Some(id) = base.buildings[i].object {
                    if self.objects.get(&id).is_none_or(|o| o.dead || o.owner != player) {
                        // Destroyed or captured.
                        base.buildings[i].object = None;
                        base.buildings[i].lost_frame = self.frame + 1;
                    } else {
                        if self.under_construction(id) {
                            power_coming |= power;
                            self.keep_building(base, player, id);
                        }
                        continue;
                    }
                }
                if base.buildings[i].lost_frame > 0 {
                    if base.buildings[i].lost_frame + self.templates.ai.rebuild_delay > self.frame {
                        continue;
                    }
                    base.buildings[i].lost_frame = 0;
                }
                if !self.location_safe(player, position, &name) {
                    continue;
                }
                let b = &base.buildings[i];
                if b.priority {
                    plan = plan.or(Some(i));
                }
                if power && (under_powered || b.automatic) {
                    power_plan = power_plan.or(Some(i));
                }
            }
            if let Some(p) = power_plan
                && !power_coming
                && plan.is_none_or(|i| base.buildings[i].template != base.buildings[p].template)
            {
                plan = Some(p);
            }
            let Some(i) = plan else { continue };
            let Building { template, position, angle, .. } = base.buildings[i].clone();
            if let Some(id) = self.build_with_script_dozer(base, player, &template, position, angle) {
                base.buildings[i].object = Some(id);
                let ai = &self.templates.ai;
                let money = self.money(player);
                let rate = if money < ai.poor {
                    ai.structures_poor_rate
                } else if money > ai.wealthy {
                    ai.structures_wealthy_rate
                } else {
                    1.0
                };
                // Never more than three seconds in a skirmish.
                base.next_frame = self.frame + ((ai.structure_frames / rate) as u32).clamp(1, 90);
            }
        }
    }

    /// A site whose dozer was killed, captured or called away gets another. (The
    /// original also repeats the order to a dozer already at work.)
    fn keep_building(&mut self, base: &mut Base, player: u32, site: u32) {
        let working = self.objects[&site].builder.and_then(|b| self.objects.get(&b)).is_some_and(|o| {
            !o.dead
                && o.owner == player
                && !o.disabled.has(crate::disabled::DisabledReason::Unmanned)
                && o.dozer.as_ref().is_some_and(|d| d.tasks[crate::construction::TASK_BUILD].target == Some(site))
        });
        if working {
            return;
        }
        let at = self.objects[&site].position;
        if let Some(dozer) = self.find_script_dozer(base, player, [at[0], at[1]]) {
            let _ = self.resume_construction(dozer, site);
        }
    }

    pub(super) fn update_script_gatherers(&mut self, e: &ScriptEngine) {
        if !self.frame.is_multiple_of(30) {
            return;
        }
        for (&player, base) in &e.bases {
            let centers: Vec<_> = self
                .objects
                .values()
                .filter(|o| {
                    o.owner == player
                        && !o.dead
                        && !self.under_construction(o.id)
                        && o.dock.as_ref().is_some_and(|d| d.kind == crate::supply::DockKind::Center)
                })
                .map(|o| o.id)
                .collect();
            let live = self
                .objects
                .values()
                .filter(|o| {
                    o.owner == player
                        && !o.dead
                        && o.truck.is_some()
                        && self.templates.objects[&o.template].has_kind("HARVESTER")
                })
                .count();
            let queued = self
                .objects
                .values()
                .filter(|o| o.owner == player)
                .filter_map(|o| o.production.as_ref())
                .flat_map(|p| &p.queue)
                .filter(|entry| {
                    !entry.upgrade
                        && self.templates.objects.get(&entry.template).is_some_and(|t| t.has_kind("HARVESTER"))
                })
                .count();
            if live + queued >= centers.len() * base.gatherers as usize {
                continue;
            }
            for center in centers {
                let what = self
                    .templates
                    .command_sets
                    .get(
                        self.templates.objects[&self.objects[&center].template]
                            .values("CommandSet")
                            .first()
                            .map_or("", String::as_str),
                    )
                    .into_iter()
                    .flatten()
                    .filter_map(|b| self.templates.command_buttons.get(b))
                    .find(|(command, unit)| {
                        command == "UNIT_BUILD"
                            && self.templates.objects.get(unit).is_some_and(|t| t.has_kind("HARVESTER"))
                    })
                    .map(|(_, unit)| unit.clone());
                if let Some(what) = what
                    && self.can_make_unit(center, &what) == crate::production::CanMake::Ok
                {
                    let _ = self.queue_create_unit(center, &what);
                    break;
                }
            }
        }
    }

    pub(super) fn request_perimeter_building(
        &self,
        e: &mut ScriptEngine,
        player: u32,
        template: Option<&str>,
        flank: bool,
    ) {
        let Some(base) = e.bases.get(&player).cloned() else { return };
        let template = template.unwrap_or(&base.defense);
        let Some(t) = self.templates.objects.get(template) else { return };
        let radius = (base.radius + base.defense_extra).max(1.0);
        let spacing = t.collision_radius() * 4.0 / radius;
        let start = e.players.iter().find(|p| p.player == player).map_or(0, |p| p.start) + 1;
        let mut count = if flank { base.flank_count } else { base.front_count };
        let mut position = None;
        for _ in 0..64 {
            let label = format!(
                "{}{start}",
                if !flank {
                    "Center"
                } else if count.is_multiple_of(2) {
                    "Backdoor"
                } else {
                    "Flank"
                }
            );
            let goal = self
                .map
                .objects
                .iter()
                .filter(|o| {
                    (1..=3).any(|i| {
                        o.properties
                            .ascii(&format!("waypointPathLabel{i}"))
                            .is_some_and(|v| v.eq_ignore_ascii_case(&label))
                    })
                })
                .min_by(|a, b| {
                    ih_math::length([a.position[0] - base.center[0], a.position[1] - base.center[1]])
                        .total_cmp(&ih_math::length([b.position[0] - base.center[0], b.position[1] - base.center[1]]))
                })
                .map(|o| [o.position[0], o.position[1]]);
            let goal = if let Some(goal) = goal {
                goal
            } else {
                if flank {
                    break;
                }
                let Some(enemy) = e.enemies.get(&player) else { break };
                let Some(o) = self.objects.values().find(|o| {
                    o.owner == *enemy && !o.dead && self.templates.objects[&o.template].has_kind("STRUCTURE")
                }) else {
                    break;
                };
                [o.position[0], o.position[1]]
            };
            let selector = if flank { count / 2 } else { count };
            let offset = if selector.is_multiple_of(2) {
                (selector / 2) as f32 * spacing
            } else {
                -(selector.div_ceil(2) as f32) * spacing
            };
            if offset.abs() > std::f32::consts::PI / 3.0 {
                break;
            }
            count += 1;
            let angle = ih_math::atan2(goal[1] - base.center[1], goal[0] - base.center[0]) + offset;
            let at = [base.center[0] + radius * ih_math::cos(angle), base.center[1] + radius * ih_math::sin(angle)];
            if self.location_legal(template, at, t.number("PlacementViewAngle", 0.0).to_radians(), None, true)
                == crate::construction::LegalBuild::Ok
            {
                position = Some(at);
                break;
            }
        }
        let base = e.bases.get_mut(&player).unwrap();
        if flank {
            base.flank_count = count;
        } else {
            base.front_count = count;
        }
        if let Some(position) = position {
            base.buildings.push(Building {
                template: template.to_string(),
                position,
                angle: t.number("PlacementViewAngle", 0.0).to_radians(),
                object: None,
                priority: true,
                automatic: false,
                lost_frame: 0,
            });
            base.next_frame = self.frame;
        }
    }
}
