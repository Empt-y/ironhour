//! Sequential team scripts and the map's directed approach-path graph.
use super::*;
#[derive(Clone, Debug)]
pub struct Sequence {
    pub script: String,
    pub index: usize,
    pub waiting: bool,
    pub repeats: i32,
}
impl Simulation {
    pub(super) fn script_approach_path(&self, e: &ScriptEngine, team: u32, label: &str, follow: bool) -> Vec<[f32; 2]> {
        let members = &e.teams[&team].members;
        if members.is_empty() {
            return vec![];
        }
        let mut at = [0.0; 2];
        for id in members {
            let o = &self.objects[id];
            at[0] += o.position[0];
            at[1] += o.position[1];
        }
        for v in &mut at {
            *v /= members.len() as f32;
        }
        let Some(enemy) =
            e.player_named("<This Player's Enemy>").and_then(|id| e.players.iter().find(|p| p.player == id))
        else {
            return vec![];
        };
        let label = format!("{label}{}", enemy.start + 1);
        let on_path = |o: &&ih_formats::map::MapObject| {
            (1..=3).any(|i| {
                o.properties.ascii(&format!("waypointPathLabel{i}")).is_some_and(|s| s.eq_ignore_ascii_case(&label))
            })
        };
        let waypoints: Vec<_> = self.map.objects.iter().filter(on_path).collect();
        let Some(first) = waypoints.iter().min_by(|a, b| {
            let dist =
                |o: &&&ih_formats::map::MapObject| (o.position[0] - at[0]).powi(2) + (o.position[1] - at[1]).powi(2);
            dist(a).total_cmp(&dist(b))
        }) else {
            return vec![];
        };
        let mut current = first.properties.int("waypointID").unwrap_or(-1);
        let mut points = vec![[first.position[0], first.position[1]]];
        if !follow {
            return points;
        }
        let mut seen = BTreeSet::from([current]);
        loop {
            let next = self
                .map
                .waypoint_links
                .iter()
                .filter_map(|[a, b]| {
                    if *a == current {
                        Some(*b)
                    } else if *b == current
                        && self.map.objects.iter().any(|o| {
                            o.properties.int("waypointID") == Some(*a)
                                && o.properties.bool("waypointPathBiDirectional").unwrap_or(false)
                        })
                    {
                        Some(*a)
                    } else {
                        None
                    }
                })
                .find(|id| !seen.contains(id) && waypoints.iter().any(|o| o.properties.int("waypointID") == Some(*id)));
            let Some(next) = next else { break };
            let o = waypoints.iter().find(|o| o.properties.int("waypointID") == Some(next)).unwrap();
            seen.insert(next);
            current = next;
            points.push([o.position[0], o.position[1]]);
        }
        points
    }

    pub(super) fn run_team_sequences(&mut self, e: &mut ScriptEngine) {
        let ids: Vec<_> = e.teams.iter().filter(|(_, t)| t.sequence.is_some()).map(|(id, _)| *id).collect();
        for id in ids {
            let Some(mut sequence) = e.teams.get_mut(&id).unwrap().sequence.take() else { continue };
            e.current = e.sides.iter().position(|s| s.player == e.teams[&id].player);
            e.current_team = Some(id);
            let Some(r) = e.find_script(&sequence.script) else { continue };
            let actions = e.get(r).script.actions.clone();
            let mut ended = false;
            for _ in 0..64 {
                if sequence.waiting
                    && e.teams[&id]
                        .members
                        .iter()
                        .any(|id| self.objects.get(id).is_some_and(|o| !o.dead && o.has_orders()))
                {
                    break;
                }
                sequence.waiting = false;
                if sequence.index >= actions.len() {
                    if sequence.repeats != 0 && !actions.is_empty() {
                        if sequence.repeats > 0 {
                            sequence.repeats -= 1;
                        }
                        sequence.index = 0;
                    } else {
                        ended = true;
                        break;
                    }
                }
                let action = &actions[sequence.index];
                if name_of(action) == "SKIRMISH_WAIT_FOR_COMMANDBUTTON_AVAILABLE_ALL" {
                    let button = param_str(action, 2);
                    if let Some(power) = self.templates.command_button_powers.get(button)
                        && !e.teams[&id].members.iter().all(|id| {
                            self.objects.get(id).is_some_and(|o| {
                                o.powers.iter().any(|p| {
                                    p.template == *power && p.available_on <= self.frame && p.paused_count == 0
                                })
                            })
                        })
                    {
                        break;
                    }
                } else if name_of(action) == "TEAM_STOP_SEQUENTIAL_SCRIPT" {
                    ended = true;
                    break;
                } else {
                    self.execute_actions(e, std::slice::from_ref(action));
                    if matches!(name_of(action), "SKIRMISH_MOVE_TO_APPROACH_PATH" | "SKIRMISH_FOLLOW_APPROACH_PATH") {
                        sequence.waiting = true;
                    }
                }
                sequence.index += 1;
                if e.teams[&id].sequence.is_some() {
                    ended = true;
                    break;
                }
            }
            if !ended {
                e.teams.get_mut(&id).unwrap().sequence = Some(sequence);
            }
            e.current_team = None;
            e.current = None;
        }
        e.current_team = None;
        e.current = None;
    }
}
