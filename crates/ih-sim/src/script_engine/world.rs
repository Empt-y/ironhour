//! World queries and actions from ScriptConditions.cpp / ScriptActions.cpp.
use super::*;

impl Simulation {
    fn script_team_area_bits(&self, team: &super::teams::Team, area: &ih_formats::map::PolygonTrigger, mask: u8) -> u8 {
        let considered: u8 = (mask & 1) | ((mask & 2) << 2);
        let mut any = false;
        let mut all = true;
        let mut count = 0;
        for id in &team.members {
            if let Some(o) = self.objects.get(id).filter(|o| !o.dead) {
                let surfaces = self.templates.objects[&o.template]
                    .locomotor()
                    .and_then(|n| self.templates.locomotors.get(n))
                    .map_or(1, |l| l.surface_mask());
                if surfaces & considered == 0 {
                    continue;
                }
                count += 1;
                let inside = Self::script_inside(area, o.position);
                any |= inside;
                all &= inside;
            }
        }
        u8::from(any) | (u8::from(all && count > 0) << 1)
    }

    pub(super) fn refresh_script_team_areas(&self, e: &mut ScriptEngine) {
        for team in e.teams.values_mut() {
            let keys: Vec<_> = team.areas.keys().cloned().collect();
            for (name, mask) in keys {
                let current = self
                    .map
                    .triggers
                    .iter()
                    .find(|t| t.name == name)
                    .map_or(0, |area| self.script_team_area_bits(team, area, mask));
                let state = team.areas.get_mut(&(name, mask)).unwrap();
                *state = (state.1, current);
            }
        }
    }
    pub(super) fn script_area<'a>(
        &'a self,
        e: &ScriptEngine,
        name: &str,
    ) -> Option<&'a ih_formats::map::PolygonTrigger> {
        let mut name = name.to_string();
        if name.starts_with("[Skirmish]") {
            let player =
                e.player_named(if name.contains("Enemy") { "<This Player's Enemy>" } else { "<This Player>" })?;
            let start = e.players.iter().find(|p| p.player == player)?.start + 1;
            name = format!("{}Perimeter{start}", if name.contains("Outer") { "Outer" } else { "Inner" });
        }
        self.map.triggers.iter().find(|t| t.name == name)
    }

    pub(super) fn script_area_center(area: &ih_formats::map::PolygonTrigger) -> [f32; 2] {
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for p in &area.points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i] as f32);
                hi[i] = hi[i].max(p[i] as f32);
            }
        }
        [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5]
    }

    pub(super) fn script_inside(area: &ih_formats::map::PolygonTrigger, p: [f32; 3]) -> bool {
        let mut inside = false;
        for (a, b) in area.points.iter().zip(area.points.iter().cycle().skip(1)).take(area.points.len()) {
            if (a[1] as f32 > p[1]) != (b[1] as f32 > p[1])
                && p[0] < (b[0] - a[0]) as f32 * (p[1] - a[1] as f32) / (b[1] - a[1]) as f32 + a[0] as f32
            {
                inside = !inside;
            }
        }
        inside
    }
    fn script_count(&self, e: &ScriptEngine, player: u32, what: &str, unfinished: bool) -> i32 {
        self.objects
            .values()
            .filter(|o| {
                o.owner == player
                    && (unfinished || !self.under_construction(o.id))
                    && e.object_lists.get(what).map_or(o.template == what, |list| list.contains(&o.template))
            })
            .count() as i32
    }

    fn script_named(&self, name: &str) -> Option<&crate::simulation::Object> {
        self.objects
            .values()
            .find(|o| o.map_index.is_some_and(|i| self.map.objects[i].properties.ascii("objectName") == Some(name)))
    }

    pub(super) fn script_world_condition(&self, e: &mut ScriptEngine, c: &Call) -> Option<bool> {
        let s = |i| param_str(c, i);
        let n = |i| param_int(c, i);
        let player = |i| e.player_named(s(i));
        Some(match name_of(c) {
            "TEAM_INSIDE_AREA_PARTIALLY"
            | "TEAM_INSIDE_AREA_ENTIRELY"
            | "TEAM_OUTSIDE_AREA_ENTIRELY"
            | "TEAM_ENTERED_AREA_PARTIALLY"
            | "TEAM_ENTERED_AREA_ENTIRELY"
            | "TEAM_EXITED_AREA_PARTIALLY"
            | "TEAM_EXITED_AREA_ENTIRELY" => {
                let Some(area) = self.script_area(e, s(1)) else { return Some(false) };
                e.team_ids(s(0)).into_iter().any(|id| {
                    let key = (area.name.clone(), n(2) as u8);
                    let current = self.script_team_area_bits(&e.teams[&id], area, n(2) as u8);
                    let (before, now) = *e.teams.get_mut(&id).unwrap().areas.entry(key).or_insert((0, current));
                    match name_of(c) {
                        "TEAM_INSIDE_AREA_PARTIALLY" => now & 1 != 0,
                        "TEAM_INSIDE_AREA_ENTIRELY" => now & 2 != 0,
                        "TEAM_OUTSIDE_AREA_ENTIRELY" => !e.teams[&id].members.is_empty() && now & 1 == 0,
                        "TEAM_ENTERED_AREA_PARTIALLY" => before & 1 == 0 && now & 1 != 0,
                        "TEAM_ENTERED_AREA_ENTIRELY" => before & 2 == 0 && now & 2 != 0,
                        "TEAM_EXITED_AREA_PARTIALLY" => before & 2 != 0 && now & 2 == 0,
                        _ => before & 1 != 0 && now & 1 == 0,
                    }
                })
            }
            "TEAM_SOME_HAVE_OBJECT_STATUS" | "TEAM_ALL_HAS_OBJECT_STATUS" => {
                let mask = crate::construction::status_bits(&[s(1)]);
                let units: Vec<_> = e
                    .team_ids(s(0))
                    .into_iter()
                    .flat_map(|id| e.teams[&id].members.iter().copied())
                    .filter_map(|id| self.objects.get(&id))
                    .filter(|o| !o.dead)
                    .collect();
                if name_of(c) == "TEAM_SOME_HAVE_OBJECT_STATUS" {
                    units.iter().any(|o| o.status & mask != 0)
                } else {
                    !units.is_empty() && units.iter().all(|o| o.status & mask != 0)
                }
            }
            "NAMED_INSIDE_AREA" | "NAMED_OUTSIDE_AREA" => self.script_named(s(0)).is_some_and(|o| {
                self.script_area(e, s(1))
                    .is_some_and(|area| Self::script_inside(area, o.position) == (name_of(c) == "NAMED_INSIDE_AREA"))
            }),
            "UNIT_HEALTH" => self.script_named(s(0)).and_then(|o| o.health.as_ref()).is_some_and(|h| {
                h.max > 0.0 && compare(((h.current * 100.0 + h.max / 2.0) / h.max) as i32, n(1), n(2))
            }),
            "SKIRMISH_PLAYER_HAS_UNITS_IN_AREA" | "SKIRMISH_PLAYER_IS_OUTSIDE_AREA" => player(0).is_some_and(|p| {
                self.script_area(e, s(1)).is_some_and(|area| {
                    self.objects.values().any(|o| o.owner == p && !o.dead && Self::script_inside(area, o.position))
                        == (name_of(c) == "SKIRMISH_PLAYER_HAS_UNITS_IN_AREA")
                })
            }),
            "SUPPLY_SOURCE_SAFE" => player(0).is_some_and(|p| {
                let center = e.bases.get(&p).map_or([0.0; 2], |b| b.center);
                let source = self
                    .objects
                    .values()
                    .filter(|o| {
                        !o.dead
                            && o.dock.as_ref().is_some_and(|d| {
                                d.kind == crate::supply::DockKind::Warehouse
                                    && d.boxes.saturating_mul(self.templates.supply_box_value as i32) >= n(1)
                            })
                    })
                    .min_by(|a, b| {
                        ih_math::length([a.position[0] - center[0], a.position[1] - center[1]])
                            .total_cmp(&ih_math::length([b.position[0] - center[0], b.position[1] - center[1]]))
                    });
                source.is_none_or(|source| {
                    let radius = self.templates.ai.supply_safe_radius
                        + self.templates.objects[&source.template].collision_radius();
                    !self.objects.values().any(|o| {
                        !o.dead
                            && self.players_relationship(p, o.owner) == crate::weapons::Relationship::Enemies
                            && {
                                let t = &self.templates.objects[&o.template];
                                !t.has_kind("HARVESTER")
                                    && !t.has_kind("DOZER")
                                    && !t.has_kind("INERT")
                                    && !t.has_kind("INSIGNIFICANT")
                            }
                            && ih_math::length([o.position[0] - source.position[0], o.position[1] - source.position[1]])
                                <= radius
                    })
                })
            }),
            "MULTIPLAYER_ALLIED_VICTORY" => self.match_state.as_ref().is_some_and(|state| {
                state
                    .result
                    .as_ref()
                    .is_some_and(|r| e.player_named("<Local Player>").is_some_and(|p| r.winners.contains(&p)))
            }),
            "MULTIPLAYER_ALLIED_DEFEAT" => self
                .match_state
                .as_ref()
                .is_some_and(|state| e.player_named("<Local Player>").is_some_and(|p| !state.alliance_alive(p))),
            "MULTIPLAYER_PLAYER_DEFEAT" => self.match_state.as_ref().is_some_and(|state| {
                e.player_named("<Local Player>")
                    .is_some_and(|p| state.players.get(&p).is_some_and(|p| p.defeated) && state.alliance_alive(p))
            }),
            "SKIRMISH_UNOWNED_FACTION_UNIT_EXISTS" => compare(
                self.objects
                    .values()
                    .filter(|o| o.owner == 0 && !o.dead && o.disabled.has(crate::disabled::DisabledReason::Unmanned))
                    .count() as i32,
                n(1),
                n(2),
            ),
            "START_POSITION_IS" => {
                player(0).is_some_and(|p| e.players.iter().any(|x| x.player == p && x.start as i32 + 1 == n(1)))
            }
            "SKIRMISH_NAMED_AREA_EXIST" => self.script_area(e, s(1)).is_some(),
            "SKIRMISH_VALUE_IN_AREA" => player(0).is_some_and(|p| {
                self.script_area(e, s(3)).is_some_and(|area| {
                    let cost = self
                        .objects
                        .values()
                        .filter(|o| {
                            o.owner == p
                                && !o.dead
                                && !self.templates.objects[&o.template].has_kind("INERT")
                                && Self::script_inside(area, o.position)
                        })
                        .map(|o| self.templates.objects[&o.template].number("BuildCost", 0.0) as i32)
                        .sum();
                    compare(cost, n(1), n(2))
                })
            }),
            "SKIRMISH_TECH_BUILDING_WITHIN_DISTANCE" => player(0).is_some_and(|p| {
                self.script_area(e, s(2)).is_some_and(|area| {
                    let at = Self::script_area_center(area);
                    let radius = area
                        .points
                        .iter()
                        .map(|v| ih_math::length([v[0] as f32 - at[0], v[1] as f32 - at[1]]))
                        .fold(0.0, f32::max)
                        + param_real(c, 1);
                    self.objects.values().any(|o| {
                        o.owner != p
                            && !o.dead
                            && self.templates.objects[&o.template].has_kind("TECH_BUILDING")
                            && ih_math::length([o.position[0] - at[0], o.position[1] - at[1]]) <= radius
                    })
                })
            }),
            "PLAYER_HAS_COMPARISON_UNIT_TYPE_IN_TRIGGER_AREA" => player(0).is_some_and(|p| {
                self.script_area(e, s(4)).is_some_and(|area| {
                    let count = self
                        .objects
                        .values()
                        .filter(|o| {
                            o.owner == p
                                && !o.dead
                                && e.object_lists
                                    .get(s(3))
                                    .map_or(o.template == s(3), |list| list.contains(&o.template))
                                && Self::script_inside(area, o.position)
                        })
                        .count() as i32;
                    compare(count, n(1), n(2))
                })
            }),
            "TEAM_DESTROYED" => e.team_ids(s(0)).iter().all(|id| {
                e.teams[id].ready && e.teams[id].members.iter().all(|id| self.objects.get(id).is_none_or(|o| o.dead))
            }),
            "TEAM_CREATED" => !e.team_ids(s(0)).is_empty(),
            "TEAM_HAS_UNITS" => e
                .team_ids(s(0))
                .iter()
                .any(|id| e.teams[id].members.iter().any(|id| self.objects.get(id).is_some_and(|o| !o.dead))),
            "SKIRMISH_PLAYER_FACTION" => {
                player(0).is_some_and(|p| e.players.iter().any(|x| x.player == p && x.side == s(1)))
            }
            "BUILT_BY_PLAYER" => player(1).is_some_and(|p| self.script_count(e, p, s(0), false) > 0),
            "PLAYER_HAS_OBJECT_COMPARISON" => {
                player(0).is_some_and(|p| compare(self.script_count(e, p, s(3), false), n(1), n(2)))
            }
            "PLAYER_LOST_OBJECT_TYPE" => {
                let p = player(0)?;
                let count = self.script_count(e, p, s(1), true);
                let previous = e.object_counts.insert((p, s(1).to_string()), count).unwrap_or(0);
                count < previous
            }
            // The original compares the amount parameter to the balance, in this order.
            "PLAYER_HAS_CREDITS" => player(2).is_some_and(|p| compare(n(0), n(1), self.money(p) as i32)),
            "PLAYER_HAS_POWER" | "PLAYER_HAS_NO_POWER" => player(0).is_some_and(|p| {
                let (supply, demand) = self.energy(p);
                (supply >= demand) == (name_of(c) == "PLAYER_HAS_POWER")
            }),
            "PLAYER_POWER_COMPARE_PERCENT" | "PLAYER_EXCESS_POWER_COMPARE_VALUE" => player(0).is_some_and(|p| {
                let (supply, demand) = self.energy(p);
                let value = if name_of(c) == "PLAYER_POWER_COMPARE_PERCENT" {
                    if demand == 0 { supply as f32 * 100.0 } else { supply as f32 / demand as f32 * 100.0 }
                } else {
                    (supply - demand) as f32
                };
                match n(1) {
                    0 => value < n(2) as f32,
                    1 => value <= n(2) as f32,
                    2 => value == n(2) as f32,
                    3 => value >= n(2) as f32,
                    4 => value > n(2) as f32,
                    5 => value != n(2) as f32,
                    _ => false,
                }
            }),
            "PLAYER_BUILT_UPGRADE" => {
                player(0).is_some_and(|p| self.players.get(&p).is_some_and(|x| x.upgrades.completed.contains(s(1))))
            }
            "PLAYER_ACQUIRED_SCIENCE" => {
                player(0).is_some_and(|p| self.players.get(&p).is_some_and(|x| x.sciences.contains(s(1))))
            }
            "SKIRMISH_SPECIAL_POWER_READY" => player(0).is_some_and(|p| {
                self.objects.values().any(|o| {
                    o.owner == p
                        && !o.dead
                        && !o.disabled.any()
                        && !self.under_construction(o.id)
                        && o.powers.iter().any(|power| {
                            power.template == s(1) && power.available_on <= self.frame && power.paused_count == 0
                        })
                        && self.templates.special_powers.get(s(1)).is_some_and(|power| {
                            power.required_science.as_ref().is_none_or(|science| {
                                self.players.get(&p).is_some_and(|x| x.sciences.contains(science))
                            })
                        })
                })
            }),
            "NAMED_NOT_DESTROYED" => self.script_named(s(0)).is_some_and(|o| !o.dead),
            "NAMED_DESTROYED" | "NAMED_TOTALLY_DEAD" => self.script_named(s(0)).is_none_or(|o| o.dead),
            "NAMED_DYING" => self.script_named(s(0)).is_some_and(|o| o.dead),
            "NAMED_CREATED" => self.script_named(s(0)).is_some(),
            "NAMED_OWNED_BY_PLAYER" => self.script_named(s(0)).is_some_and(|o| Some(o.owner) == player(1)),
            "PLAYER_ALL_DESTROYED" => player(0).is_none_or(|p| !self.objects.values().any(|o| o.owner == p && !o.dead)),
            "PLAYER_HAS_N_OR_FEWER_BUILDINGS" | "PLAYER_HAS_N_OR_FEWER_FACTION_BUILDINGS" => {
                player(0).is_some_and(|p| {
                    self.objects
                        .values()
                        .filter(|o| {
                            o.owner == p
                                && !o.dead
                                && self.templates.objects[&o.template].has_kind("STRUCTURE")
                                && (name_of(c) != "PLAYER_HAS_N_OR_FEWER_FACTION_BUILDINGS"
                                    || !self.templates.objects[&o.template].has_kind("TECH_BUILDING"))
                        })
                        .count() as i32
                        <= n(1)
                })
            }
            _ => return None,
        })
    }

    /// `doCommandButton`: special powers and upgrades. Unit abilities (capture,
    /// hack, sabotage and the like) come with their modules.
    fn script_command_button(&mut self, unit: u32, button: &str, target: Option<u32>) {
        if let Some(power) = self.templates.command_button_powers.get(button).cloned() {
            let _ = self.do_special_power(unit, &power, target, None);
        } else if let Some(upgrade) = self.templates.command_button_upgrades.get(button).cloned() {
            let _ = self.queue_upgrade(unit, &upgrade);
        }
    }

    pub(super) fn script_world_action(&mut self, e: &mut ScriptEngine, c: &Call) -> bool {
        match name_of(c) {
            "TEAM_MERGE_INTO_TEAM" => {
                if let Some(dest) = e.team_ids(param_str(c, 1)).first().copied() {
                    for src in e.team_ids(param_str(c, 0)) {
                        if src == dest {
                            continue;
                        }
                        let units = std::mem::take(&mut e.teams.get_mut(&src).unwrap().members);
                        e.teams.get_mut(&dest).unwrap().members.extend(units);
                    }
                }
            }
            "TEAM_MOVE_TOWARDS_NEAREST_OBJECT_TYPE" => {
                if let Some(area) = self.script_area(e, param_str(c, 2)).cloned() {
                    for team in e.team_ids(param_str(c, 0)) {
                        let Some(first) = e.teams[&team].members.iter().find_map(|id| self.objects.get(id)) else {
                            continue;
                        };
                        let at = first.position;
                        let point = self
                            .objects
                            .values()
                            .filter(|o| {
                                !o.dead
                                    && e.object_lists
                                        .get(param_str(c, 1))
                                        .map_or(o.template == param_str(c, 1), |list| list.contains(&o.template))
                                    && Self::script_inside(&area, o.position)
                            })
                            .min_by(|a, b| {
                                ih_math::length([a.position[0] - at[0], a.position[1] - at[1]])
                                    .total_cmp(&ih_math::length([b.position[0] - at[0], b.position[1] - at[1]]))
                            })
                            .map(|o| [o.position[0], o.position[1]]);
                        if let Some(point) = point {
                            e.teams.get_mut(&team).unwrap().hunt = false;
                            for unit in e.teams[&team].members.clone() {
                                let _ = self.begin_move(unit, point, crate::ai::AiState::MoveTo, Default::default());
                            }
                        }
                    }
                }
            }
            "SKIRMISH_BUILD_BASE_DEFENSE_FRONT"
            | "SKIRMISH_BUILD_BASE_DEFENSE_FLANK"
            | "SKIRMISH_BUILD_STRUCTURE_FRONT"
            | "SKIRMISH_BUILD_STRUCTURE_FLANK" => {
                if let Some(player) = e.current.map(|s| e.sides[s].player) {
                    self.request_perimeter_building(
                        e,
                        player,
                        if name_of(c).contains("BASE_DEFENSE") { None } else { Some(param_str(c, 0)) },
                        name_of(c).ends_with("FLANK"),
                    );
                }
            }
            "VICTORY" | "DEFEAT" | "LOCALDEFEAT" => self.notices.push(crate::notices::Notice::GameResult {
                victory: name_of(c) == "VICTORY",
                local_only: name_of(c) == "LOCALDEFEAT",
            }),
            "TEAM_EXECUTE_SEQUENTIAL_SCRIPT" | "TEAM_EXECUTE_SEQUENTIAL_SCRIPT_LOOPING" => {
                for id in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&id).unwrap().sequence = Some(super::sequential::Sequence {
                        script: param_str(c, 1).to_string(),
                        index: 0,
                        waiting: false,
                        repeats: if name_of(c).ends_with("LOOPING") { param_int(c, 2) - 1 } else { 0 },
                    });
                }
            }
            "TEAM_STOP_SEQUENTIAL_SCRIPT" => {
                for id in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&id).unwrap().sequence = None;
                }
            }
            "SKIRMISH_MOVE_TO_APPROACH_PATH" | "SKIRMISH_FOLLOW_APPROACH_PATH" => {
                for id in e.team_ids(param_str(c, 0)) {
                    let points = self.script_approach_path(
                        e,
                        id,
                        param_str(c, 1),
                        name_of(c) == "SKIRMISH_FOLLOW_APPROACH_PATH",
                    );
                    if let Some((first, remaining)) = points.split_first() {
                        e.teams.get_mut(&id).unwrap().hunt = false;
                        for unit in e.teams[&id].members.clone() {
                            let _ = self.begin_move(
                                unit,
                                *first,
                                crate::ai::AiState::FollowPath,
                                remaining.iter().copied().collect(),
                            );
                        }
                    }
                }
            }
            "SET_ATTACK_PRIORITY_THING" => {
                let units = e
                    .object_lists
                    .get(param_str(c, 1))
                    .cloned()
                    .unwrap_or_else(|| [param_str(c, 1).to_string()].into_iter().collect());
                let list = e.attack_priorities.entry(param_str(c, 0).to_string()).or_default();
                for unit in units {
                    list.insert(unit, param_int(c, 2));
                }
            }
            "TEAM_APPLY_ATTACK_PRIORITY_SET" => {
                for team in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&team).unwrap().priority_set = param_str(c, 1).to_string();
                }
            }
            "SKIRMISH_FIRE_SPECIAL_POWER_AT_MOST_COST" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    let power = param_str(c, 1);
                    let caster = self
                        .objects
                        .values()
                        .find(|o| {
                            o.owner == player
                                && !o.dead
                                && !self.under_construction(o.id)
                                && !o.disabled.any()
                                && o.powers
                                    .iter()
                                    .any(|p| p.template == power && p.available_on <= self.frame && p.paused_count == 0)
                        })
                        .map(|o| o.id);
                    let target = self
                        .objects
                        .values()
                        .filter(|o| {
                            o.owner != player
                                && o.owner != 0
                                && !o.dead
                                && e.players.iter().any(|p| p.player == o.owner)
                        })
                        .max_by_key(|o| self.templates.objects[&o.template].number("BuildCost", 0.0) as i32)
                        .map(|o| o.id);
                    if let (Some(caster), Some(target)) = (caster, target) {
                        let _ = self.do_special_power(caster, power, Some(target), None);
                    }
                }
            }
            "TEAM_USE_COMMANDBUTTON_ABILITY" => {
                let button = param_str(c, 1);
                for team in e.team_ids(param_str(c, 0)) {
                    for unit in e.teams[&team].members.clone() {
                        self.script_command_button(unit, button, None);
                    }
                }
            }
            "TEAM_GUARD_AREA" => {
                if let Some(area) = self.script_area(e, param_str(c, 1)) {
                    let point = Self::script_area_center(area);
                    for id in e.team_ids(param_str(c, 0)) {
                        e.teams.get_mut(&id).unwrap().hunt = false;
                        for unit in e.teams[&id].members.clone() {
                            let _ = self.begin_guard(unit, point);
                        }
                    }
                }
            }
            "TEAM_ENTER_NAMED" | "TEAM_LOAD_TRANSPORTS" | "TEAM_GARRISON_NEAREST_BUILDING" => {
                for id in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&id).unwrap().hunt = false;
                    let team = e.teams[&id].clone();
                    for unit in team.members.iter().copied() {
                        let at = self.objects[&unit].position;
                        let target = if name_of(c) == "TEAM_ENTER_NAMED" {
                            self.script_named(param_str(c, 1)).map(|o| o.id)
                        } else {
                            self.objects
                                .values()
                                .filter(|o| {
                                    !o.dead
                                        && self.can_enter_object(unit, o.id, true)
                                        && if name_of(c) == "TEAM_LOAD_TRANSPORTS" {
                                            team.members.contains(&o.id)
                                        } else {
                                            self.templates.objects[&o.template].has_kind("STRUCTURE")
                                        }
                                })
                                .min_by(|a, b| {
                                    ih_math::length([a.position[0] - at[0], a.position[1] - at[1]])
                                        .total_cmp(&ih_math::length([b.position[0] - at[0], b.position[1] - at[1]]))
                                })
                                .map(|o| o.id)
                        };
                        if let Some(target) = target {
                            let _ = self.begin_enter(unit, target, true);
                        }
                    }
                }
            }
            "TEAM_EXIT_ALL" => {
                for id in e.team_ids(param_str(c, 0)) {
                    for unit in e.teams[&id].members.clone() {
                        let _ = self.evacuate(unit, true);
                        let _ = self.begin_exit(unit, true);
                    }
                }
            }
            "TEAM_AVAILABLE_FOR_RECRUITMENT" => {
                for id in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&id).unwrap().recruitable = param_int(c, 1) != 0;
                }
            }
            "AI_PLAYER_BUILD_UPGRADE" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    let factories: Vec<_> = self
                        .objects
                        .values()
                        .filter(|o| {
                            o.owner == player && !o.dead && !self.under_construction(o.id) && o.production.is_some()
                        })
                        .map(|o| o.id)
                        .collect();
                    for factory in factories {
                        if self.queue_upgrade(factory, param_str(c, 1)).is_ok() {
                            break;
                        }
                    }
                }
            }
            "AI_PLAYER_BUILD_SUPPLY_CENTER" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    self.request_supply_building(e, player, param_str(c, 1), param_int(c, 2));
                }
            }
            "BUILD_TEAM" => self.request_script_team(e, param_str(c, 0), true),
            "RECRUIT_TEAM" => self.recruit_script_team(e, param_str(c, 0), param_real(c, 1)),
            "TEAM_HUNT" | "TEAM_ATTACK_AREA" => {
                for id in e.team_ids(param_str(c, 0)) {
                    let team = e.teams.get_mut(&id).unwrap();
                    team.hunt = true;
                    team.hunt_area = (name_of(c) == "TEAM_ATTACK_AREA").then(|| param_str(c, 1).to_string());
                }
            }
            "TEAM_SET_ATTITUDE" => {
                for id in e.team_ids(param_str(c, 0)) {
                    e.teams.get_mut(&id).unwrap().attitude = param_int(c, 1);
                }
            }
            "TEAM_PARTIAL_USE_COMMANDBUTTON" => {
                let button = param_str(c, 2);
                for team in e.team_ids(param_str(c, 1)) {
                    let units: Vec<_> = e.teams[&team]
                        .members
                        .iter()
                        .copied()
                        .filter(|id| {
                            self.objects.get(id).is_some_and(|o| {
                                self.templates.objects[&o.template]
                                    .values("CommandSet")
                                    .first()
                                    .and_then(|set| self.templates.command_sets.get(set))
                                    .is_some_and(|set| set.iter().any(|b| b == button))
                            })
                        })
                        .collect();
                    let count = (param_real(c, 0) / 100.0 * units.len() as f32) as usize;
                    for unit in units.into_iter().take(count) {
                        self.script_command_button(unit, button, None);
                    }
                }
            }
            "TEAM_ALL_USE_COMMANDBUTTON_ON_NEAREST_OBJECTTYPE" => {
                for team in e.team_ids(param_str(c, 0)) {
                    let members = e.teams[&team].members.clone();
                    let Some(player) = e.teams.get(&team).map(|t| t.player) else { continue };
                    let Some(at) = members.iter().find_map(|id| self.objects.get(id)).map(|o| o.position) else {
                        continue;
                    };
                    let distance = |o: &crate::simulation::Object| {
                        (o.position[0] - at[0]).powi(2) + (o.position[1] - at[1]).powi(2)
                    };
                    // Only enemy and neutral objects, as in the original.
                    let target = self
                        .objects
                        .values()
                        .filter(|o| {
                            !o.dead
                                && self.players_relationship(player, o.owner) != crate::weapons::Relationship::Allies
                                && e.object_lists
                                    .get(param_str(c, 2))
                                    .map_or(o.template == param_str(c, 2), |list| list.contains(&o.template))
                        })
                        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                        .map(|o| o.id);
                    if let Some(target) = target {
                        for unit in members {
                            self.script_command_button(unit, param_str(c, 1), Some(target));
                        }
                    }
                }
            }
            "AI_PLAYER_BUILD_TYPE_NEAREST_TEAM" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    for team in e.team_ids(param_str(c, 2)) {
                        let at = e.teams[&team].members.iter().find_map(|id| self.objects.get(id)).map(|o| o.position);
                        if let Some(at) = at {
                            self.request_building_near(e, player, param_str(c, 1), [at[0], at[1]]);
                        }
                    }
                }
            }
            "TEAM_STOP" | "TEAM_STOP_AND_DISBAND" => {
                for id in e.team_ids(param_str(c, 0)) {
                    let team = e.teams.get_mut(&id).unwrap();
                    team.hunt = false;
                    team.hunt_area = None;
                    for unit in &team.members {
                        let _ = self.enqueue(self.frame, crate::Command::Stop { object: *unit });
                    }
                    if name_of(c) == "TEAM_STOP_AND_DISBAND" {
                        team.members.clear();
                    }
                }
            }
            "TEAM_INCREASE_PRIORITY" | "TEAM_DECREASE_PRIORITY" => {
                if let Some(proto) = e.team_prototype(param_str(c, 0)) {
                    proto.priority += if name_of(c) == "TEAM_INCREASE_PRIORITY" {
                        proto.success_increase
                    } else {
                        -proto.failure_decrease
                    };
                }
            }
            "PLAYER_ENABLE_BASE_CONSTRUCTION"
            | "PLAYER_ENABLE_UNIT_CONSTRUCTION"
            | "PLAYER_DISABLE_BASE_CONSTRUCTION"
            | "PLAYER_DISABLE_UNIT_CONSTRUCTION" => {
                if let Some(player) = e.player_named(param_str(c, 0))
                    && let Some(base) = e.bases.get_mut(&player)
                {
                    if name_of(c).contains("BASE") {
                        base.enabled = name_of(c).contains("ENABLE");
                    } else {
                        base.units = name_of(c).contains("ENABLE");
                    }
                }
            }
            "SKIRMISH_BUILD_BUILDING" => {
                if let Some(player) = e.current.map(|i| e.sides[i].player)
                    && let Some(base) = e.bases.get_mut(&player)
                    && let Some(building) = base
                        .buildings
                        .iter_mut()
                        .find(|b| b.template == param_str(c, 0) && b.object.is_none() && !b.priority)
                {
                    building.priority = true;
                    base.next_frame = self.frame;
                }
            }
            "OBJECTLIST_ADDOBJECTTYPE" => {
                e.object_lists.entry(param_str(c, 0).to_string()).or_default().insert(param_str(c, 1).to_string());
            }
            "OBJECTLIST_REMOVEOBJECTTYPE" => {
                if let Some(list) = e.object_lists.get_mut(param_str(c, 0)) {
                    list.remove(param_str(c, 1));
                }
                e.object_lists.retain(|_, list| !list.is_empty());
            }
            "PLAYER_GIVE_MONEY" | "PLAYER_SET_MONEY" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    let amount = param_int(c, 1).max(0) as u32;
                    if name_of(c) == "PLAYER_SET_MONEY" {
                        self.player(player).money = amount;
                    } else {
                        self.player(player).deposit(amount);
                    }
                }
            }
            "PLAYER_SELL_EVERYTHING" => {
                if let Some(player) = e.player_named(param_str(c, 0)) {
                    let ids: Vec<_> =
                        self.objects.values().filter(|o| o.owner == player && !o.dead).map(|o| o.id).collect();
                    for id in ids {
                        let _ = self.sell(id);
                    }
                }
            }
            _ => return false,
        }
        true
    }
}
