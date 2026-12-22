//! The computer player's teams and generals' powers (`AIPlayer.cpp`,
//! `AISkirmishPlayer.cpp`, `Team.cpp`).
use ih_formats::map::{Map, PolygonTrigger};
use ih_formats::scripts::{Call, Parameter, Script, ScriptList};
use ih_ini::definitions::Definitions;
use ih_sim::script_engine::teams::{Prototype, Team};
use ih_sim::script_engine::{Difficulty, ScriptEngine, Side, SkirmishPlayer, building::Base};
use ih_sim::{Simulation, templates::Templates};
use std::sync::Arc;

const INI: &[u8] = b"GameData\nMinLowEnergyProductionSpeed = 1.0\nMaxLowEnergyProductionSpeed = 1.0\nEnd\nAIData\nTeamSeconds = 1\nTeamResourcesToStart = 0.1\nMaxRecruitRadius = 500\nAttackPriorityDistanceModifier = 100\nEnd\n\
Rank 1\nSkillPointsNeeded = 0\nSciencesGranted = SCIENCE_Rank1\nSciencePurchasePointsGranted = 2\nEnd\n\
Science SCIENCE_Rank1\nSciencePurchasePointCost = 0\nIsGrantable = No\nEnd\n\
Science SCIENCE_Late\nPrerequisiteSciences = SCIENCE_First\nSciencePurchasePointCost = 1\nEnd\n\
Science SCIENCE_First\nPrerequisiteSciences = SCIENCE_Rank1\nSciencePurchasePointCost = 1\nEnd\n\
CommandButton MakeSoldier\nCommand = UNIT_BUILD\nObject = Soldier\nEnd\n\
CommandButton MakeElite\nCommand = UNIT_BUILD\nObject = Elite\nEnd\n\
CommandSet BarracksSet\n1 = MakeSoldier\n2 = MakeElite\nEnd\n\
Object Barracks\nKindOf = STRUCTURE IMMOBILE\nCommandSet = BarracksSet\nGeometryMajorRadius = 10\n\
Behavior = ProductionUpdate PU\nEnd\n\
Behavior = DefaultProductionExitUpdate Exit\nUnitCreatePoint = X:30.0 Y:0.0 Z:0.0\nNaturalRallyPoint = X:60.0 Y:0.0 Z:0.0\nEnd\nEnd\n\
Weapon Rifle\nPrimaryDamage = 50\nAttackRange = 100\nDelayBetweenShots = 500\nEnd\n\
Object Soldier\nKindOf = INFANTRY\nBuildCost = 200\nBuildTime = 1.0\nLocomotor = SET_NORMAL L\nGeometryMajorRadius = 3\n\
WeaponSet\nConditions = None\nWeapon = PRIMARY Rifle\nEnd\n\
Body = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
Behavior = AIUpdateInterface AI\nEnd\nBehavior = PhysicsBehavior P\nEnd\nBehavior = DestroyDie Die\nEnd\nEnd\n\
Object Elite\nKindOf = INFANTRY\nBuildCost = 200\nBuildTime = 60.0\nLocomotor = SET_NORMAL L\nGeometryMajorRadius = 3\n\
Behavior = AIUpdateInterface AI\nEnd\nBehavior = PhysicsBehavior P\nEnd\nEnd\n\
Object Hut\nKindOf = STRUCTURE IMMOBILE\nGeometryMajorRadius = 5\n\
Body = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = DestroyDie Die\nEnd\nEnd\n\
Locomotor L\nSurfaces = GROUND\nSpeed = 60\nAcceleration = 900\nBraking = 900\nTurnRate = 360\nEnd\n";

fn sim() -> Simulation {
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI));
    let map = Map {
        width: 84,
        height: 84,
        border: 2,
        boundaries: vec![[80, 80]],
        heights: vec![0; 84 * 84],
        triggers: vec![PolygonTrigger {
            name: "Zone".into(),
            layer: String::new(),
            id: 1,
            is_water: false,
            is_river: false,
            river_start: 0,
            points: vec![[400, 200, 0], [600, 200, 0], [600, 400, 0], [400, 400, 0]],
        }],
        ..Default::default()
    };
    Simulation::new(Arc::new(map), Arc::new(Templates::from_definitions(&defs)), 3)
}
fn run(s: &mut Simulation, n: u32) {
    for _ in 0..n {
        s.step();
    }
}
fn text(string: &str) -> Parameter {
    Parameter { kind: 0, int: 0, real: 0.0, string: string.into(), coord: None }
}
fn int(v: i32) -> Parameter {
    Parameter { int: v, ..text("") }
}
fn call(name: &str, params: Vec<Parameter>) -> Call {
    Call { index: 0, name: Some(name.into()), params }
}
fn subroutine(name: &str, actions: Vec<Call>) -> Script {
    Script {
        name: name.into(),
        active: true,
        subroutine: true,
        difficulty: [true; 3],
        conditions: vec![vec![call("CONDITION_TRUE", vec![])]],
        actions,
        ..Default::default()
    }
}
fn count(name: &str) -> Call {
    call("INCREMENT_COUNTER", vec![int(1), text(name)])
}
fn engine(scripts: Vec<Script>) -> ScriptEngine {
    let list = ScriptList { scripts, ..Default::default() };
    ScriptEngine::new(vec![Side::new(1, Difficulty::Normal, &list)]).with_players(vec![SkirmishPlayer {
        player: 1,
        side: "America".into(),
        start: 0,
        ai: Some(Difficulty::Normal),
        name: "player1".into(),
    }])
}
fn value(s: &Simulation, name: &str) -> i32 {
    s.script_engine.as_ref().unwrap().counters.get(name).map_or(0, |c| c.value)
}
fn team(name: &str, members: &[u32]) -> Team {
    Team {
        prototype: name.into(),
        player: 1,
        ready: true,
        members: members.iter().copied().collect(),
        ..Default::default()
    }
}

#[test]
fn losing_a_team_runs_its_scripts_and_lowers_its_priority() {
    let mut s = sim();
    let units: Vec<u32> = (0..4).map(|i| s.spawn("Soldier", [200.0 + 20.0 * i as f32, 200.0], 1).unwrap()).collect();
    let mut e = engine(vec![
        subroutine("Lost", vec![call("TEAM_DECREASE_PRIORITY", vec![text("<This Team>")]), count("Lost")]),
        subroutine("Casualty", vec![count("Casualties")]),
        // Not a subroutine: runScript refuses it.
        Script { subroutine: false, active: false, ..subroutine("Idle", vec![count("Idle")]) },
    ]);
    e.prototypes.insert(
        "Wave".into(),
        Prototype {
            player: 1,
            priority: 50,
            failure_decrease: 5,
            on_destroyed: "Lost".into(),
            destroyed_threshold: 0.5,
            on_unit_destroyed: "Casualty".into(),
            on_idle: "Idle".into(),
            ..Default::default()
        },
    );
    e.teams.insert(1, Team { units: 4, destroy_threshold: 2, ..team("Wave", &units) });
    s.start_scripts(e);
    run(&mut s, 5);
    s.remove(units[0]).unwrap();
    run(&mut s, 2);
    assert_eq!((value(&s, "Casualties"), value(&s, "Lost")), (1, 0), "half the team is not gone yet");
    s.remove(units[1]).unwrap();
    run(&mut s, 2);
    assert_eq!((value(&s, "Casualties"), value(&s, "Lost")), (2, 1));
    assert_eq!(s.script_engine.as_ref().unwrap().prototypes["Wave"].priority, 45);
    s.remove(units[2]).unwrap();
    s.remove(units[3]).unwrap();
    run(&mut s, 2);
    assert_eq!((value(&s, "Casualties"), value(&s, "Lost")), (4, 1), "the destroyed script runs once");
    let e = s.script_engine.as_ref().unwrap();
    assert!(!e.teams.contains_key(&1), "an empty team is gone, so another can be built");
    assert!(!e.counters.contains_key("Idle"));
}

#[test]
fn a_team_attacking_an_area_leaves_enemies_outside_it_alone() {
    let mut s = sim();
    let unit = s.spawn("Soldier", [300.0, 300.0], 1).unwrap();
    let outside = s.spawn("Hut", [320.0, 420.0], 2).unwrap();
    let inside = s.spawn("Hut", [500.0, 300.0], 2).unwrap();
    let mut start = subroutine("Go", vec![call("TEAM_ATTACK_AREA", vec![text("Raid"), text("Zone")])]);
    (start.subroutine, start.one_shot) = (false, true);
    let mut e = engine(vec![start]);
    e.prototypes.insert("Raid".into(), Prototype { player: 1, ..Default::default() });
    e.teams.insert(1, team("Raid", &[unit]));
    s.start_scripts(e);
    run(&mut s, 600);
    assert!(!s.objects.contains_key(&inside), "the building in the area is destroyed");
    assert!(s.objects.contains_key(&outside), "the nearer one outside is not");
    assert!(!s.script_engine.as_ref().unwrap().teams[&1].hunt, "the order ends with the last enemy there");
}

/// A computer player with a barracks on its build list and two team templates.
fn builder(money: u32, teams: Vec<(&str, Prototype)>) -> Simulation {
    let mut s = sim();
    let barracks = s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.player(1).deposit(money);
    let mut e = engine(vec![subroutine("Always", vec![])]);
    let mut base = Base { units: true, center: [300.0, 300.0], ..Default::default() };
    base.buildings.push(ih_sim::script_engine::building::Building {
        template: "Barracks".into(),
        position: [300.0, 300.0],
        object: Some(barracks),
        ..Default::default()
    });
    e.bases.insert(1, base);
    for (name, p) in teams {
        e.prototypes.insert(name.into(), Prototype { player: 1, limit: 1, condition: "Always".into(), ..p });
    }
    s.start_scripts(e);
    s
}
fn ready_teams(s: &Simulation, name: &str) -> usize {
    s.script_engine.as_ref().unwrap().teams.values().filter(|t| t.prototype == name && t.ready).count()
}

#[test]
fn the_most_wanted_team_is_built_first_and_a_team_without_a_condition_never() {
    let soldiers = |n| vec![("Soldier".to_string(), n, n)];
    let mut s = builder(
        10_000,
        vec![
            ("Low", Prototype { units: soldiers(1), priority: 10, ..Default::default() }),
            ("High", Prototype { units: soldiers(2), priority: 20, ..Default::default() }),
        ],
    );
    s.script_engine.as_mut().unwrap().prototypes.insert(
        "Never".into(),
        Prototype { player: 1, limit: 1, units: soldiers(1), priority: 99, ..Default::default() },
    );
    for _ in 0..600 {
        s.step();
        if ready_teams(&s, "High") == 0 {
            assert_eq!(ready_teams(&s, "Low"), 0);
        }
    }
    assert_eq!((ready_teams(&s, "High"), ready_teams(&s, "Low"), ready_teams(&s, "Never")), (1, 1, 0));
}

#[test]
fn a_team_out_of_time_goes_with_its_required_units_or_disbands() {
    // The optional Elite takes a minute; the team leaves without it once nothing is in production.
    let team = |min| Prototype {
        units: vec![("Soldier".into(), 1, 1), ("Elite".into(), min, 1)],
        build_frames: 300,
        ..Default::default()
    };
    let mut s = builder(10_000, vec![("Wave", team(1))]);
    run(&mut s, 100);
    assert_eq!(s.script_engine.as_ref().unwrap().build_queue.len(), 1);
    // The barracks is lost with the required Elite unfinished.
    let barracks = s.objects.values().find(|o| o.template == "Barracks").unwrap().id;
    s.remove(barracks).unwrap();
    run(&mut s, 400);
    let e = s.script_engine.as_ref().unwrap();
    assert!(e.build_queue.is_empty() && e.teams.values().all(|t| t.default_team), "disbanded");

    let mut s = builder(10_000, vec![("Wave", team(0))]);
    run(&mut s, 100);
    let barracks = s.objects.values().find(|o| o.template == "Barracks").unwrap().id;
    s.remove(barracks).unwrap();
    run(&mut s, 400);
    assert_eq!(ready_teams(&s, "Wave"), 1, "the soldier alone is enough");
}

/// `RECRUIT_TEAM` takes the units other teams can spare within the radius.
#[test]
fn a_recruited_team_takes_spare_units_and_trains_none() {
    let mut s = sim();
    let near: Vec<u32> = (0..3).map(|i| s.spawn("Soldier", [200.0 + 20.0 * i as f32, 200.0], 1).unwrap()).collect();
    let far = s.spawn("Soldier", [700.0, 700.0], 1).unwrap();
    let kept = s.spawn("Soldier", [200.0, 240.0], 1).unwrap();
    let recruit = |name: &str| call("RECRUIT_TEAM", vec![text(name), Parameter { real: 300.0, ..text("") }]);
    let mut e = engine(vec![Script {
        subroutine: false,
        one_shot: true,
        ..subroutine("Go", vec![recruit("Drop"), recruit("Nobody")])
    }]);
    let units = |unit: &str| vec![(unit.to_string(), 0, 5)];
    for (name, priority, units) in
        [("Spare", 1, vec![]), ("Guards", 90, vec![]), ("Drop", 50, units("Soldier")), ("Nobody", 50, units("Elite"))]
    {
        e.prototypes.insert(name.into(), Prototype { player: 1, priority, units, ..Default::default() });
    }
    e.bases.insert(1, Base { center: [200.0, 200.0], ..Default::default() });
    e.teams.insert(1, Team { recruitable: true, ..team("Spare", &[near[0], near[1], near[2], far]) });
    e.teams.insert(2, Team { recruitable: true, ..team("Guards", &[kept]) });
    e.next_team = 2;
    s.start_scripts(e);
    run(&mut s, 2);
    let e = s.script_engine.as_ref().unwrap();
    let drop = e.teams.values().find(|t| t.prototype == "Drop").unwrap();
    assert_eq!(drop.members.iter().copied().collect::<Vec<_>>(), near);
    assert!(e.teams[&2].members.contains(&kept), "a more important team keeps its units");
    assert!(!e.teams.values().any(|t| t.prototype == "Nobody"), "nobody to recruit: the team disbands");
}

#[test]
fn a_computer_player_buys_the_sciences_of_its_skill_set_in_order() {
    let mut s = builder(0, vec![]);
    let skills = vec![vec!["SCIENCE_First".to_string(), "SCIENCE_Late".to_string()], vec![]];
    s.script_engine.as_mut().unwrap().bases.get_mut(&1).unwrap().skills = skills;
    run(&mut s, 5);
    let p = s.player(1);
    assert!(p.sciences.contains("SCIENCE_First") && p.sciences.contains("SCIENCE_Late"));
    assert_eq!(p.generals.purchase_points, 0);
}
