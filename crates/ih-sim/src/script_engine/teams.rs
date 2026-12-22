//! ScriptTeams, AIPlayer team work orders and creation scripts.
use super::*;
#[derive(Clone, Debug, Default)]
pub struct Prototype {
    pub player: u32,
    pub units: Vec<(String, u32, u32)>,
    pub priority: i32,
    pub limit: u32,
    pub singleton: bool,
    pub condition: String,
    pub on_create: String,
    pub recruitable: bool,
    pub hooks: Vec<String>,
    pub on_destroyed: String,
    /// `m_destroyedThreshold`: the share of the team that must be lost.
    pub destroyed_threshold: f32,
    pub on_unit_destroyed: String,
    pub on_idle: String,
    pub on_enemy_sighted: String,
    pub on_all_clear: String,
    /// `m_initialTeamAttitude`: -2 asleep to 2 aggressive.
    pub attitude: i32,
    /// `m_executeActions`: run the production condition's actions while building.
    pub execute_actions: bool,
    pub reinforce: bool,
    pub common_target: bool,
    pub success_increase: i32,
    pub failure_decrease: i32,
    /// When the production condition may be evaluated again.
    pub next_evaluation: u32,
    /// `m_initialIdleFrames`: how long the team may take to build (0: no limit).
    pub build_frames: u32,
}
#[derive(Clone, Debug, Default)]
pub struct Team {
    pub prototype: String,
    pub player: u32,
    pub members: BTreeSet<u32>,
    /// `m_active`: complete and at work; until then it is being built.
    pub ready: bool,
    pub hunt: bool,
    /// `AIAttackAreaState`: the hunt stays inside this trigger area.
    pub hunt_area: Option<String>,
    /// `m_commonAttackTarget`.
    pub target: Option<u32>,
    pub attitude: i32,
    /// `m_destroyThreshold`: `on_destroyed` runs when this few are left (-1: never).
    pub destroy_threshold: i32,
    pub units: i32,
    pub was_idle: bool,
    pub sees_enemy: bool,
    pub priority_set: String,
    pub sequence: Option<super::sequential::Sequence>,
    pub default_team: bool,
    pub recruitable: bool,
    pub hooks_done: BTreeSet<usize>,
    pub areas: BTreeMap<(String, u8), (u8, u8)>,
}

/// `WorkOrder`: units of one kind a team waits for, one in production at a time.
#[derive(Clone, Debug, Default)]
pub struct WorkOrder {
    pub unit: String,
    pub count: u32,
    pub completed: u32,
    /// (factory, production id).
    pub factory: Option<(u32, u32)>,
    pub required: bool,
}
impl WorkOrder {
    fn waiting(&self) -> bool {
        self.factory.is_none() && self.completed < self.count
    }
}

/// `TeamInQueue`: a team being built or gathering before it starts.
#[derive(Clone, Debug, Default)]
pub struct TeamInQueue {
    pub team: u32,
    pub player: u32,
    pub orders: Vec<WorkOrder>,
    /// Asked for by a script: may queue at busy factories.
    pub priority: bool,
    pub started: u32,
    pub reinforcement: bool,
    pub reinforced: Option<u32>,
}

/// An AI player's team timers and generals' power choice (`AIPlayer`).
#[derive(Clone, Debug, Default)]
pub struct Builder {
    pub ready: bool,
    pub timer: i32,
    pub delay: i32,
    /// `m_skillsetSelector`.
    pub skillset: Option<u32>,
}

/// `isPossibleToBuildTeam`.
#[derive(PartialEq)]
enum Possible {
    Yes,
    NoMoney,
    No,
}

/// The flags `clearTeamFlags` clears for every player.
const TEAM_FLAGS: [&str; 8] = [
    "USA Team is Building",
    "USA Air Team Is Building",
    "USA Inf Team Is Building",
    "China Team is Building",
    "China Air Team Is Building",
    "China Inf Team Is Building",
    "GLA Team is Building",
    "GLA Inf Team is Building",
];

impl ScriptEngine {
    pub(crate) fn hash_teams(&self, h: &mut crate::state_hash::StateHash) {
        h.u32(self.next_team);
        for (set, items) in &self.attack_priorities {
            h.text(set);
            for (unit, priority) in items {
                h.text(unit);
                h.u32(*priority as u32);
            }
        }
        for (name, p) in &self.prototypes {
            h.text(name);
            h.u32(p.player);
            h.u32(p.priority as u32);
            h.u32(p.limit);
            h.u32(p.build_frames);
            h.text(&p.condition);
            h.text(&p.on_create);
            h.u32(p.recruitable as u32);
            h.u32(p.next_evaluation);
            h.u64(p.hooks.len() as u64);
            for script in &p.hooks {
                h.text(script);
            }
            for (unit, min, max) in &p.units {
                h.text(unit);
                h.u32(*min);
                h.u32(*max);
            }
        }
        for (id, t) in &self.teams {
            h.u32(*id);
            h.text(&t.prototype);
            h.u32(t.player);
            h.u32(t.ready as u32);
            h.u32(t.hunt as u32);
            h.text(t.hunt_area.as_deref().unwrap_or_default());
            h.u32(t.target.unwrap_or(0));
            h.u32(t.attitude as u32);
            h.u32(t.destroy_threshold as u32);
            h.u32(t.units as u32);
            h.u32(t.was_idle as u32 | (t.sees_enemy as u32) << 1);
            h.text(&t.priority_set);
            h.u32(t.default_team as u32);
            h.u32(t.recruitable as u32);
            for hook in &t.hooks_done {
                h.u64(*hook as u64);
            }
            h.u64(t.areas.len() as u64);
            for ((name, mask), (previous, current)) in &t.areas {
                h.text(name);
                h.u32(*mask as u32);
                h.u32(*previous as u32);
                h.u32(*current as u32);
            }
            if let Some(s) = &t.sequence {
                h.u32(1);
                h.text(&s.script);
                h.u64(s.index as u64);
                h.u32(s.waiting as u32);
                h.u32(s.repeats as u32);
            } else {
                h.u32(0);
            }
            h.u64(t.members.len() as u64);
            for member in &t.members {
                h.u32(*member);
            }
        }
        for q in [&self.build_queue, &self.ready_queue] {
            h.u64(q.len() as u64);
            for t in q {
                h.u32(t.team);
                h.u32(t.started);
                h.u32(t.priority as u32 | (t.reinforcement as u32) << 1);
                h.u32(t.reinforced.unwrap_or(0));
                for o in &t.orders {
                    h.text(&o.unit);
                    h.u32(o.count);
                    h.u32(o.completed);
                    h.u32(o.required as u32);
                    let (factory, production) = o.factory.unwrap_or_default();
                    h.u32(factory);
                    h.u32(production);
                }
            }
        }
        for (player, b) in &self.builders {
            h.u32(*player);
            h.u32(b.ready as u32);
            h.u32(b.timer as u32);
            h.u32(b.delay as u32);
            h.u32(b.skillset.map_or(0, |s| s + 1));
        }
    }
    pub fn configure_teams(
        &mut self,
        map: &ih_formats::map::Map,
        scb: Option<&ih_formats::scripts::ScbFile>,
        side_of: &dyn Fn(&str) -> Option<String>,
    ) {
        let definitions = scb.map_or(map.sides.teams.as_slice(), |s| s.teams.as_slice());
        for p in &self.players {
            let owner = map
                .sides
                .sides
                .iter()
                .find(|s| {
                    side_of(s.dict.ascii("playerFaction").unwrap_or_default()).as_deref() == Some(p.side.as_str())
                })
                .and_then(|s| s.dict.ascii("playerName"));
            let Some(owner) = owner else { continue };
            for dict in definitions.iter().filter(|d| d.ascii("teamOwner") == Some(owner)) {
                let q = |name: &str| {
                    dict.ascii(name).filter(|s| !s.is_empty()).map(|s| format!("{s}{}", p.start)).unwrap_or_default()
                };
                let name = q("teamName");
                let units = (1..=7)
                    .filter_map(|i| {
                        let unit = dict.ascii(&format!("teamUnitType{i}"))?;
                        let max = dict.int(&format!("teamUnitMaxCount{i}")).unwrap_or(0).max(0) as u32;
                        (max > 0).then(|| {
                            (
                                unit.to_string(),
                                dict.int(&format!("teamUnitMinCount{i}")).unwrap_or(0).max(0) as u32,
                                max,
                            )
                        })
                    })
                    .collect();
                self.prototypes.insert(
                    name,
                    Prototype {
                        player: p.player,
                        units,
                        priority: dict.int("teamProductionPriority").unwrap_or(0),
                        limit: if dict.bool("teamIsSingleton").unwrap_or(false) {
                            1
                        } else {
                            dict.int("teamMaxInstances").unwrap_or(0).max(0) as u32
                        },
                        singleton: dict.bool("teamIsSingleton").unwrap_or(false),
                        condition: q("teamProductionCondition"),
                        on_create: q("teamOnCreateScript"),
                        recruitable: dict.bool("teamIsAIRecruitable").unwrap_or(false),
                        build_frames: dict.int("teamInitialIdleFrames").unwrap_or(0).max(0) as u32,
                        on_destroyed: q("teamOnDestroyedScript"),
                        destroyed_threshold: dict.real("teamDestroyedThreshold").unwrap_or(0.0),
                        on_unit_destroyed: q("teamOnUnitDestroyedScript"),
                        on_idle: q("teamOnIdleScript"),
                        on_enemy_sighted: q("teamEnemySightedScript"),
                        on_all_clear: q("teamAllClearScript"),
                        attitude: dict.int("teamAggressiveness").unwrap_or(0),
                        execute_actions: dict.bool("teamExecutesActionsOnCreate").unwrap_or(false),
                        reinforce: dict.bool("teamAutoReinforce").unwrap_or(false),
                        common_target: dict.bool("teamAttackCommonTarget").unwrap_or(false),
                        success_increase: dict.int("teamProductionPrioritySuccessIncrease").unwrap_or(0),
                        failure_decrease: dict.int("teamProductionPriorityFailureDecrease").unwrap_or(0),
                        next_evaluation: 0,
                        hooks: (0..16).map(|i| q(&format!("teamGenericScriptHook{i}"))).collect(),
                    },
                );
            }
        }
    }

    pub(super) fn team_ids(&self, name: &str) -> Vec<u32> {
        if name == ih_formats::scripts::THIS_TEAM {
            return self.current_team.into_iter().collect();
        }
        if let Some(current) = self.current_team
            && self.teams.get(&current).is_some_and(|t| t.prototype == name)
        {
            return vec![current];
        }
        self.teams.iter().filter(|(_, t)| t.prototype == name).map(|(id, _)| *id).collect()
    }

    /// The template of a team named by a script (`getTeamNamed`'s prototype).
    pub(super) fn team_prototype(&mut self, name: &str) -> Option<&mut Prototype> {
        let name = if name == ih_formats::scripts::THIS_TEAM {
            self.teams.get(&self.current_team?)?.prototype.clone()
        } else {
            name.to_string()
        };
        self.prototypes.get_mut(&name)
    }

    fn new_team(&mut self, name: &str) -> u32 {
        let p = &self.prototypes[name];
        self.next_team += 1;
        let team = Team {
            prototype: name.to_string(),
            player: p.player,
            recruitable: p.recruitable,
            attitude: p.attitude,
            destroy_threshold: -1,
            ..Default::default()
        };
        self.teams.insert(self.next_team, team);
        self.next_team
    }

    /// `clearTeamFlags`: the "team is building" flags, for every player.
    fn clear_team_flags(&mut self) {
        for name in TEAM_FLAGS {
            for player in 0..16 {
                if let Some(flag) = self.flags.get_mut(&format!("{name}{player}")) {
                    *flag = false;
                }
            }
        }
    }
}
impl Simulation {
    /// `buildSpecificAITeam`: queue a team, its required units ahead of the rest.
    pub(super) fn request_script_team(&mut self, e: &mut ScriptEngine, name: &str, priority: bool) {
        let Some(p) = e.prototypes.get(name).cloned() else { return };
        if p.units.is_empty() || e.bases.get(&p.player).is_some_and(|b| !b.units) {
            return;
        }
        if priority && p.singleton && e.teams.values().any(|t| t.prototype == name && !t.members.is_empty()) {
            return;
        }
        if self.team_possible(e, &p, false) == Possible::No {
            return;
        }
        let order = |unit: &String, count: u32, required: bool| WorkOrder {
            unit: unit.clone(),
            count,
            required,
            ..Default::default()
        };
        // Each order goes to the head of the list, the required ones last.
        let mut orders: Vec<_> = p
            .units
            .iter()
            .filter(|(_, min, max)| max > min)
            .map(|(unit, min, max)| order(unit, max - min, false))
            .chain(p.units.iter().map(|(unit, min, _)| order(unit, *min, true)))
            .collect();
        orders.reverse();
        let team = e.new_team(name);
        let queued =
            TeamInQueue { team, player: p.player, orders, priority, started: self.frame, ..Default::default() };
        if priority {
            e.build_queue.insert(0, queued);
        } else {
            e.build_queue.push(queued);
        }
        e.builders.entry(p.player).or_default().delay = 0;
        self.run_production_actions(e, team);
    }

    /// The production condition's actions, for teams with `teamExecutesActionsOnCreate`.
    fn run_production_actions(&mut self, e: &mut ScriptEngine, team: u32) {
        let proto = &e.prototypes[&e.teams[&team].prototype];
        if !proto.execute_actions {
            return;
        }
        let Some(r) = e.find_script(&proto.condition) else { return };
        let actions = e.get(r).script.actions.clone();
        self.as_team(e, team, |sim, e| sim.execute_actions(e, &actions));
    }

    /// Run something with a team as the calling team.
    fn as_team(&mut self, e: &mut ScriptEngine, team: u32, run: impl FnOnce(&mut Self, &mut ScriptEngine)) {
        let saved = (e.current, e.current_team);
        let player = e.teams[&team].player;
        e.current = e.sides.iter().position(|s| s.player == player);
        e.current_team = Some(team);
        run(self, e);
        (e.current, e.current_team) = saved;
    }

    /// `runScript`: a team's event script, which must be a subroutine.
    fn run_team_script(&mut self, e: &mut ScriptEngine, team: u32, name: &str) {
        if !name.is_empty() {
            self.as_team(e, team, |sim, e| sim.call_subroutine(e, name));
        }
    }

    /// `findFactory`: one of the base's buildings that can make the unit, an
    /// idle one if possible.
    fn script_factory(&self, e: &ScriptEngine, player: u32, unit: &str, busy_ok: bool) -> Option<u32> {
        use crate::production::CanMake;
        let sold = crate::construction::status_bits(&["SOLD"]);
        // Without a build list (scripts driving a plain player) any factory will do.
        let ids: Vec<u32> = match e.bases.get(&player) {
            Some(base) => base.buildings.iter().filter_map(|b| b.object).collect(),
            None => self.objects.keys().copied().collect(),
        };
        let mut busy = None;
        for id in ids {
            let Some(o) = self.objects.get(&id) else { continue };
            let Some(production) = &o.production else { continue };
            // Money and queue room are not asked yet (`isPossibleToMakeUnit`).
            if o.owner != player
                || o.dead
                || o.status & sold != 0
                || self.under_construction(id)
                || match self.can_make_unit(id, unit) {
                    CanMake::Ok | CanMake::NoMoney | CanMake::QueueFull => false,
                    // Nor are an airfield's places.
                    CanMake::ParkingPlacesFull => o.parking.is_none(),
                    _ => true,
                }
            {
                continue;
            }
            if production.queue.is_empty() {
                return Some(id);
            }
            busy = Some(id);
        }
        busy.filter(|_| busy_ok)
    }

    fn team_possible(&self, e: &ScriptEngine, p: &Prototype, idle_factory: bool) -> Possible {
        let mut idle = false;
        let mut cost = 0;
        for (unit, min, max) in &p.units {
            let Some(t) = self.templates.objects.get(unit) else { continue };
            if self.script_factory(e, p.player, unit, true).is_none() {
                return Possible::No;
            }
            idle |= self.script_factory(e, p.player, unit, false).is_some();
            cost += (self.cost_to_build(t, p.player) as f32 * ((min + max) as f32 / 2.0)) as i32;
        }
        if (self.money(p.player) as f32) < cost as f32 * self.templates.ai.team_resources {
            Possible::NoMoney
        } else if idle || !idle_factory {
            Possible::Yes
        } else {
            Possible::No
        }
    }

    /// `isAGoodIdeaToBuildTeam`.
    fn team_wanted(&mut self, e: &mut ScriptEngine, name: &str, difficulty: Difficulty) -> bool {
        let p = e.prototypes[name].clone();
        if self.frame < p.next_evaluation {
            return false;
        }
        let Some(r) = e.find_script(&p.condition) else { return false };
        let script = e.get(r).script.clone();
        let allowed = match difficulty {
            Difficulty::Easy => script.difficulty[0],
            Difficulty::Normal => script.difficulty[1],
            Difficulty::Hard => script.difficulty[2],
        };
        if !allowed {
            return false;
        }
        if script.delay_seconds > 0 {
            e.prototypes.get_mut(name).unwrap().next_evaluation = self.frame + script.delay_seconds as u32 * 30;
        }
        self.evaluate_conditions(e, &script)
            && (e.teams.values().filter(|t| t.prototype == name).count() as u32) < p.limit
            && !e.build_queue.iter().any(|q| e.teams.get(&q.team).is_some_and(|t| t.prototype == name))
            && self.team_possible(e, &p, true) == Possible::Yes
    }

    /// `selectTeamToBuild`: a random one of the most wanted teams, unless a more
    /// wanted team needs reinforcements.
    fn select_script_team(&mut self, e: &mut ScriptEngine, player: u32, difficulty: Difficulty) {
        let names: Vec<_> = e
            .prototypes
            .iter()
            .filter(|(_, p)| p.player == player && !p.units.is_empty())
            .map(|(name, _)| name.clone())
            .collect();
        let mut wanted = vec![];
        for name in &names {
            if self.team_wanted(e, name, difficulty) {
                wanted.push((e.prototypes[name].priority, name));
            }
        }
        let highest = wanted.iter().map(|(p, _)| *p).max();
        if self.reinforce_script_team(e, player, &names, highest.unwrap_or(-99999)) {
            return;
        }
        let Some(highest) = highest else { return };
        wanted.retain(|(p, _)| *p == highest);
        let chosen = self.rng.integer(0, wanted.len() as i32 - 1) as usize;
        self.request_script_team(e, wanted[chosen].1, false);
        let ai = &self.templates.ai;
        let money = self.money(player);
        let rate = if money < ai.poor {
            ai.teams_poor_rate
        } else if money > ai.wealthy {
            ai.teams_wealthy_rate
        } else {
            1.0
        };
        let builder = e.builders.entry(player).or_default();
        builder.ready = false;
        builder.timer = (ai.team_frames / rate) as i32;
    }

    /// `selectTeamToReinforce`: one missing unit for the most wanted team that
    /// reinforces itself.
    fn reinforce_script_team(&mut self, e: &mut ScriptEngine, player: u32, names: &[String], above: i32) -> bool {
        let mut best = None;
        let mut priority = above;
        for name in names {
            let p = &e.prototypes[name];
            if !p.reinforce
                || p.priority <= priority
                || e.build_queue.iter().any(|q| e.teams.get(&q.team).is_some_and(|t| t.prototype == *name))
            {
                continue;
            }
            for (id, team) in e.teams.iter().filter(|(_, t)| t.prototype == *name && !t.members.is_empty()) {
                for (unit, _, max) in &p.units {
                    if self.team_count(team, unit) < *max && self.script_factory(e, player, unit, false).is_some() {
                        best = Some((*id, unit.clone()));
                        priority = p.priority;
                    }
                }
            }
        }
        let Some((team, unit)) = best else { return false };
        let mut order = WorkOrder { unit: unit.clone(), count: 1, required: true, ..Default::default() };
        let home = e.teams[&team].members.iter().find_map(|id| self.objects.get(id)).unwrap().position;
        let reinforced = self.recruit(e, team, &unit, Some([home[0], home[1]]), self.templates.ai.max_recruit_distance);
        if let Some(id) = reinforced {
            order.completed = 1;
            self.end_unit_order(id);
        } else {
            self.start_training(e, player, &mut order, false);
        }
        e.build_queue.insert(
            0,
            TeamInQueue {
                team,
                player,
                orders: vec![order],
                started: self.frame,
                reinforcement: true,
                reinforced,
                ..Default::default()
            },
        );
        e.builders.entry(player).or_default().delay = 0;
        true
    }

    fn team_count(&self, team: &Team, unit: &str) -> u32 {
        team.members.iter().filter(|id| self.objects.get(id).is_some_and(|o| o.template == unit)).count() as u32
    }

    fn end_unit_order(&mut self, unit: u32) {
        let _ = self.enqueue(self.frame, crate::Command::Stop { object: unit });
    }

    fn start_training(&mut self, e: &ScriptEngine, player: u32, order: &mut WorkOrder, busy_ok: bool) {
        if let Some(factory) = self.script_factory(e, player, &order.unit, busy_ok)
            && let Ok(production) = self.queue_create_unit(factory, &order.unit)
        {
            order.factory = Some((factory, production));
        }
    }

    /// `tryToRecruit`: take a unit from a less wanted recruitable team, near
    /// `home` unless it is in the default team.
    fn recruit(
        &mut self,
        e: &mut ScriptEngine,
        team: u32,
        unit: &str,
        home: Option<[f32; 2]>,
        radius: f32,
    ) -> Option<u32> {
        let priority = e.prototypes[&e.teams[&team].prototype].priority;
        let player = e.teams[&team].player;
        let home = home.unwrap_or_default();
        let mut reach = radius.powi(2);
        let mut found = None;
        for o in self.objects.values() {
            if o.template != unit || o.owner != player || o.dead || o.contained_by.is_some() {
                continue;
            }
            // Not in the original: a builder at work is left to it.
            if o.dozer.as_ref().is_some_and(|d| d.worker == Some(true) || d.tasks.iter().any(|t| t.target.is_some())) {
                continue;
            }
            let Some(from) = e.teams.values().find(|t| t.members.contains(&o.id)) else { continue };
            if !from.ready
                || !(from.default_team || from.recruitable)
                || e.prototypes.get(&from.prototype).map_or(0, |p| p.priority) >= priority
            {
                continue;
            }
            let distance = (o.position[0] - home[0]).powi(2) + (o.position[1] - home[1]).powi(2);
            if distance <= reach || (from.default_team && found.is_none()) {
                reach = distance;
                found = Some(o.id);
            }
        }
        let found = found?;
        for t in e.teams.values_mut() {
            t.members.remove(&found);
        }
        e.teams.get_mut(&team).unwrap().members.insert(found);
        Some(found)
    }

    /// `recruitSpecificAITeam`: form a team from units other teams can spare,
    /// without training any.
    pub(super) fn recruit_script_team(&mut self, e: &mut ScriptEngine, name: &str, radius: f32) {
        let Some(p) = e.prototypes.get(name).cloned() else { return };
        if p.singleton && e.teams.values().any(|t| t.prototype == name && !t.members.is_empty()) {
            return;
        }
        let radius = if radius < 1.0 { 99999.0 } else { radius };
        let home = e.bases.get(&p.player).map(|b| b.center);
        let team = e.new_team(name);
        for (unit, _, max) in &p.units {
            for _ in 0..*max {
                let Some(id) = self.recruit(e, team, unit, home, radius) else { break };
                if let Some(home) = home {
                    let _ = self.begin_move(id, home, crate::ai::AiState::MoveTo, Default::default());
                }
            }
        }
        if e.teams[&team].members.is_empty() {
            e.teams.remove(&team);
        } else {
            e.ready_queue.insert(0, TeamInQueue { team, player: p.player, started: self.frame, ..Default::default() });
        }
    }

    /// `queueUnits`: recruit or start training for every open work order.
    fn queue_script_units(&mut self, e: &mut ScriptEngine, player: u32) {
        let home = e.bases.get(&player).map(|b| b.center);
        for q in 0..e.build_queue.len() {
            if e.build_queue[q].player != player || !e.teams.contains_key(&e.build_queue[q].team) {
                continue;
            }
            let TeamInQueue { team, priority, .. } = e.build_queue[q];
            for i in 0..e.build_queue[q].orders.len() {
                let mut order = e.build_queue[q].orders[i].clone();
                while order.waiting()
                    && let Some(unit) = self.recruit(e, team, &order.unit, home, self.templates.ai.max_recruit_distance)
                {
                    order.completed += 1;
                    match home {
                        Some(home) => {
                            let _ = self.begin_move(unit, home, crate::ai::AiState::MoveTo, Default::default());
                        }
                        None => self.end_unit_order(unit),
                    }
                }
                if order.waiting() {
                    self.start_training(e, player, &mut order, priority);
                } else if let Some((factory, production)) = order.factory
                    && !self.objects.get(&factory).is_some_and(|o| {
                        !o.dead
                            && o.owner == player
                            && o.production.as_ref().is_some_and(|p| p.queue.iter().any(|x| x.id == production))
                    })
                {
                    order.factory = None;
                }
                e.build_queue[q].orders[i] = order;
            }
        }
    }

    /// Whether a unit with an AI has nothing to do; `None` without one.
    fn script_idle(&self, id: u32) -> Option<bool> {
        let o = self.objects.get(&id).filter(|o| !o.dead)?;
        o.modules.iter().any(|m| m.kind == crate::simulation::ModuleKind::Steering).then(|| !o.has_orders())
    }

    /// `checkReadyTeams`: start complete teams once they have gathered, or a
    /// minute after they were ordered.
    fn check_ready_teams(&mut self, e: &mut ScriptEngine, player: u32) {
        let mut i = 0;
        while i < e.ready_queue.len() {
            let q = &e.ready_queue[i];
            if q.player != player {
                i += 1;
                continue;
            }
            let (id, reinforcement) = (q.team, q.reinforcement);
            let Some(team) = e.teams.get(&id) else {
                e.ready_queue.remove(i);
                continue;
            };
            let idle: Vec<bool> = if reinforcement {
                q.reinforced.iter().filter_map(|id| self.script_idle(*id)).collect()
            } else {
                team.members.iter().filter_map(|id| self.script_idle(*id)).collect()
            };
            let proto = &e.prototypes[&team.prototype];
            // A team with start actions may be guarding already.
            let acting = proto.execute_actions
                && idle.contains(&true)
                && e.find_script(&proto.condition).is_some_and(|r| !e.get(r).script.actions.is_empty());
            if !acting && idle.contains(&false) && self.frame <= q.started + 60 * 30 {
                i += 1;
                continue;
            }
            e.ready_queue.remove(i);
            if !reinforcement {
                self.start_team(e, id);
                e.clear_team_flags();
            }
        }
    }

    /// `setActive` and the creation part of `updateState`.
    fn start_team(&mut self, e: &mut ScriptEngine, id: u32) {
        let team = e.teams.get_mut(&id).unwrap();
        if std::mem::replace(&mut team.ready, true) {
            return;
        }
        let name = e.prototypes[&team.prototype].on_create.clone();
        self.run_team_script(e, id, &name);
        let team = e.teams.get_mut(&id).unwrap();
        let p = &e.prototypes[&team.prototype];
        if !p.on_destroyed.is_empty() {
            team.units = team.members.len() as i32;
            let left = team.units as f32 - team.units as f32 * p.destroyed_threshold;
            team.destroy_threshold = (left as i32).min(team.units - 1).max(0);
        }
    }

    /// `checkQueuedTeams`: complete teams go on to gather; those out of time go
    /// with their required units or disband.
    fn check_queued_teams(&mut self, e: &mut ScriptEngine, player: u32) {
        let mut i = 0;
        while i < e.build_queue.len() {
            let q = &e.build_queue[i];
            if q.player != player {
                i += 1;
                continue;
            }
            let Some(team) = e.teams.get(&q.team) else {
                e.build_queue.remove(i);
                continue;
            };
            let limit = e.prototypes[&team.prototype].build_frames;
            let mut done = q.orders.iter().all(|o| o.completed >= o.count);
            if !done && limit > 0 && self.frame > q.started + limit {
                let short = |o: &WorkOrder| o.required && o.completed + u32::from(o.factory.is_some()) < o.count;
                if q.orders.iter().any(short) {
                    // Disband; the units fall back to the default team.
                    let q = e.build_queue.remove(i);
                    if !q.reinforcement {
                        e.teams.remove(&q.team);
                    }
                    e.clear_team_flags();
                    continue;
                }
                done = q.orders.iter().all(|o| o.factory.is_none());
            }
            if done {
                let q = e.build_queue.remove(i);
                e.ready_queue.insert(0, q);
                continue;
            }
            let id = q.team;
            if team.members.iter().any(|id| self.script_idle(*id) == Some(true)) {
                self.run_production_actions(e, id);
            }
            i += 1;
        }
    }

    /// `doUpgradesAndSkills`: spend generals' points on the skill set picked at
    /// random for this match.
    fn buy_script_sciences(&mut self, e: &mut ScriptEngine, player: u32) {
        if self.frame < 2 || self.player(player).generals.purchase_points <= 0 {
            return;
        }
        let Some(sets) = e.bases.get(&player).map(|b| b.skills.clone()) else { return };
        let sets: Vec<_> = sets.into_iter().take_while(|s| !s.is_empty()).collect();
        if sets.is_empty() {
            return;
        }
        let builder = e.builders.entry(player).or_default();
        let set = match builder.skillset {
            Some(set) => set,
            None => *builder.skillset.insert(self.rng.integer(0, sets.len() as i32 - 1) as u32),
        };
        for science in &sets[set as usize] {
            let _ = self.purchase_science(player, science);
        }
    }

    pub(super) fn update_script_teams(&mut self, e: &mut ScriptEngine) {
        let assigned: BTreeSet<_> =
            e.teams.values().filter(|t| !t.default_team).flat_map(|t| t.members.iter().copied()).collect();
        for t in e.teams.values_mut().filter(|t| t.default_team) {
            t.members = self
                .objects
                .values()
                .filter(|o| o.owner == t.player && !o.dead && !assigned.contains(&o.id))
                .map(|o| o.id)
                .collect();
        }
        self.update_team_states(e);
        self.run_generic_team_scripts(e);
        self.run_team_sequences(e);
        let mut players: BTreeMap<u32, Option<Difficulty>> =
            e.players.iter().filter(|p| p.ai.is_some()).map(|p| (p.player, p.ai)).collect();
        for q in e.build_queue.iter().chain(&e.ready_queue) {
            players.entry(q.player).or_insert(None);
        }
        for (player, difficulty) in players {
            self.check_ready_teams(e, player);
            self.check_queued_teams(e, player);
            if e.bases.get(&player).is_none_or(|b| b.units) {
                // AISkirmishPlayer::doTeamBuilding.
                let builder = e.builders.entry(player).or_default();
                if !builder.ready {
                    builder.timer -= 1;
                    if builder.timer <= 0 {
                        builder.ready = true;
                        builder.delay = 0;
                    }
                    builder.timer = builder.timer.min(3 * 30);
                }
                builder.delay -= 1;
                if builder.delay < 1 {
                    let ready = builder.ready;
                    self.queue_script_units(e, player);
                    if ready && let Some(difficulty) = difficulty {
                        e.current = e.sides.iter().position(|s| s.player == player);
                        self.select_script_team(e, player, difficulty);
                        e.current = None;
                        self.queue_script_units(e, player);
                    }
                    e.builders.get_mut(&player).unwrap().delay = 2 * 30;
                }
            }
            if difficulty.is_some() {
                self.buy_script_sciences(e, player);
            }
        }
        if self.frame.is_multiple_of(30) {
            for id in e.teams.iter().filter(|(_, t)| t.hunt).map(|(id, _)| *id).collect::<Vec<_>>() {
                self.hunt_with_team(e, id);
            }
        }
        // Units follow their team's attitude.
        for t in e.teams.values().filter(|t| self.ai_players.contains(&t.player)) {
            for id in &t.members {
                if let Some(o) = self.objects.get_mut(id) {
                    o.ai.attitude = t.attitude;
                }
            }
        }
        // Empty teams at work are gone, except singletons (`TeamPrototype::updateState`).
        e.teams.retain(|_, t| {
            !t.ready
                || t.default_team
                || !t.members.is_empty()
                || e.prototypes.get(&t.prototype).is_none_or(|p| p.singleton)
        });
        e.current = None;
    }

    /// `Team::updateState`: drop the dead and run the event scripts.
    fn update_team_states(&mut self, e: &mut ScriptEngine) {
        for id in e.teams.keys().copied().collect::<Vec<_>>() {
            let team = e.teams.get_mut(&id).unwrap();
            let before = team.members.len();
            team.members.retain(|id| self.objects.get(id).is_some_and(|o| !o.dead && o.owner == team.player));
            let lost = before - team.members.len();
            let (count, ready) = (team.members.len() as i32, team.ready);
            let Some(p) = e.prototypes.get(&team.prototype) else { continue };
            if [&p.on_unit_destroyed, &p.on_destroyed, &p.on_enemy_sighted, &p.on_all_clear, &p.on_idle]
                .iter()
                .all(|s| s.is_empty())
            {
                continue;
            }
            let p = p.clone();
            for _ in 0..lost {
                self.run_team_script(e, id, &p.on_unit_destroyed);
            }
            if !ready {
                continue;
            }
            let members: Vec<u32> = e.teams[&id].members.iter().copied().collect();
            if (!p.on_enemy_sighted.is_empty() || !p.on_all_clear.is_empty()) && !members.is_empty() {
                let sees = members.iter().any(|m| self.sees_enemy(*m));
                if std::mem::replace(&mut e.teams.get_mut(&id).unwrap().sees_enemy, sees) != sees {
                    self.run_team_script(e, id, if sees { &p.on_enemy_sighted } else { &p.on_all_clear });
                }
            }
            if !p.on_destroyed.is_empty() {
                let team = e.teams.get_mut(&id).unwrap();
                let previous = std::mem::replace(&mut team.units, count);
                if count != previous && count <= team.destroy_threshold {
                    team.destroy_threshold = -1;
                    self.run_team_script(e, id, &p.on_destroyed);
                }
            }
            if !p.on_idle.is_empty() {
                let idle: Vec<bool> = members.iter().filter_map(|m| self.script_idle(*m)).collect();
                let all = !idle.contains(&false);
                if std::mem::replace(&mut e.teams.get_mut(&id).unwrap().was_idle, all) && all && !idle.is_empty() {
                    self.run_team_script(e, id, &p.on_idle);
                }
            }
        }
    }

    fn sees_enemy(&self, id: u32) -> bool {
        let me = &self.objects[&id];
        let range = self.templates.objects[&me.template].number("VisionRange", 0.0);
        self.objects.values().any(|o| {
            !o.dead
                && o.owner != me.owner
                && (o.position[0] - me.position[0]).powi(2) + (o.position[1] - me.position[1]).powi(2) <= range * range
                && self.relationship(id, o.id) == crate::weapons::Relationship::Enemies
        })
    }

    /// `AIHuntState::update` and `AIAttackAreaState::update` for a team's idle units.
    fn hunt_with_team(&mut self, e: &mut ScriptEngine, id: u32) {
        let team = e.teams[&id].clone();
        let area = team.hunt_area.as_deref().and_then(|name| self.script_area(e, name)).cloned();
        if team.hunt_area.is_some() && area.is_none() {
            e.teams.get_mut(&id).unwrap().hunt = false;
            return;
        }
        let info = e.attack_priorities.get(&team.priority_set).cloned();
        let common = area.is_none() && e.prototypes.get(&team.prototype).is_some_and(|p| p.common_target);
        // getTeamTargetObject: aircraft are left to each unit.
        let mut shared = team.target.filter(|t| {
            common
                && self.objects.get(t).is_some_and(|o| {
                    !o.dead
                        && o.contained_by.is_none()
                        && !self.stealthed_and_undetected(*t)
                        && !self.templates.objects[&o.template].has_kind("AIRCRAFT")
                })
        });
        let priority_of = |sim: &Self, target: u32| {
            let template = &sim.objects[&target].template;
            info.as_ref().map_or(1, |i| i.get(template).copied().unwrap_or(1))
        };
        let mut any = false;
        for unit in team.members {
            if self.objects[&unit].contained_by.is_some() || !self.able_to_attack(unit) {
                continue;
            }
            if self.objects[&unit].has_orders() {
                any = true;
                continue;
            }
            let mut victim = match shared {
                Some(shared) if info.is_none() => Some(shared),
                _ => self.hunt_target(unit, info.as_ref(), area.as_ref()),
            };
            if let Some(s) = shared
                && victim.is_none_or(|v| priority_of(self, s) >= priority_of(self, v))
            {
                victim = Some(s);
            }
            if common {
                shared = victim;
            }
            let Some(victim) = victim else { continue };
            any = true;
            // Hunting units chase aircraft too (`approach_enter`).
            self.objects.get_mut(&unit).unwrap().ai.cmd_from_ai = false;
            let _ = self.begin_attack(unit, Some(victim), self.objects[&victim].position);
        }
        let team = e.teams.get_mut(&id).unwrap();
        team.target = shared;
        // Nothing left in the area: the attack is over.
        if area.is_some() && !any {
            team.hunt = false;
            team.hunt_area = None;
        }
    }

    /// `findClosestEnemy` with an `AttackPriorityInfo`: the highest priority,
    /// less one per `AttackPriorityDistanceModifier`; 0 is never attacked.
    fn hunt_target(
        &self,
        unit: u32,
        info: Option<&BTreeMap<String, i32>>,
        area: Option<&ih_formats::map::PolygonTrigger>,
    ) -> Option<u32> {
        let mut enemies: Vec<(f32, u32)> = self
            .objects
            .values()
            .filter(|o| {
                !o.dead
                    && o.contained_by.is_none()
                    && self.relationship(unit, o.id) == crate::weapons::Relationship::Enemies
                    && area.is_none_or(|a| Self::script_inside(a, o.position))
            })
            .map(|o| (self.attack_distance_sqr(unit, None, Some(o.id), o.position), o.id))
            .collect();
        enemies.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let step = self.templates.ai.attack_priority_distance;
        let mut best: Option<((i32, i32), u32)> = None;
        for (distance, id) in enemies {
            let mut rank = (0, 0);
            if let Some(info) = info {
                let of = |id: u32| info.get(&self.objects[&id].template).copied().unwrap_or(1);
                let mut priority = of(id);
                if priority == 0 {
                    continue;
                }
                for rider in self.riders_of(id) {
                    priority = priority.max(of(rider));
                }
                rank = ((priority - (ih_math::sqrt(distance) / step) as i32).max(1), priority);
            }
            if best.is_some_and(|(b, _)| rank <= b)
                || self.hidden_from(unit, id)
                || self.can_attack(unit, id, false).is_none()
            {
                continue;
            }
            best = Some((rank, id));
            if info.is_none() {
                break;
            }
        }
        best.map(|(_, id)| id)
    }

    pub(crate) fn script_produced_unit(&mut self, factory: u32, production: u32, unit: u32) {
        let owner = self.objects[&factory].owner;
        let dozer = self.objects[&unit].dozer.is_some();
        let frame = self.frame;
        let Some(e) = self.script_engine.as_mut() else { return };
        if let Some(builder) = e.builders.get_mut(&owner) {
            builder.delay = 0;
        }
        let mut gather = None;
        if dozer && let Some(base) = e.bases.get_mut(&owner) {
            base.next_frame = frame;
            if base.dozer_order == Some((factory, production)) {
                // Ordered as a builder: a worker does not go off to gather.
                base.dozer_order = None;
                gather = Some(false);
            }
        }
        for q in &mut e.build_queue {
            if let Some(order) = q.orders.iter_mut().find(|o| o.factory == Some((factory, production))) {
                order.factory = None;
                order.completed += 1;
                if q.reinforcement {
                    q.reinforced = Some(unit);
                }
                if let Some(team) = e.teams.get_mut(&q.team) {
                    team.members.insert(unit);
                }
                gather = Some(false);
                break;
            }
        }
        if let Some(gather) = gather
            && let Some(truck) = self.objects.get_mut(&unit).unwrap().truck.as_mut()
        {
            truck.force_wanting = gather;
        }
    }

    fn run_generic_team_scripts(&mut self, e: &mut ScriptEngine) {
        let ids: Vec<_> = e.teams.iter().filter(|(_, t)| t.ready && !t.members.is_empty()).map(|(id, _)| *id).collect();
        for id in ids {
            let Some(proto) = e.prototypes.get(&e.teams[&id].prototype).cloned() else { continue };
            e.current = e.sides.iter().position(|s| s.player == e.teams[&id].player);
            e.current_team = Some(id);
            for (index, name) in proto.hooks.iter().enumerate() {
                if name.is_empty() || e.teams[&id].hooks_done.contains(&index) {
                    continue;
                }
                let Some(r) = e.find_script(name) else { continue };
                let script = e.get(r).script.clone();
                if self.evaluate_conditions(e, &script) {
                    if script.one_shot {
                        e.teams.get_mut(&id).unwrap().hooks_done.insert(index);
                    }
                    self.execute_actions(e, &script.actions);
                }
            }
        }
        e.current = None;
        e.current_team = None;
    }
}
