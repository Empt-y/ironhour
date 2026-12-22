//! Money, power and unit production (`Money`, `Energy`, `ProductionUpdate`,
//! `DefaultProductionExitUpdate`, `QueueProductionExitUpdate`).
use ih_formats::map::Map;
use ih_ini::definitions::Definitions;
use ih_sim::{Command, Simulation, templates::Templates};
use std::sync::Arc;

const INI: &[u8] = b"GameData\nLowEnergyPenaltyModifier = 0.4\nMinLowEnergyProductionSpeed = 0.5\n\
MaxLowEnergyProductionSpeed = 0.8\nMultipleFactory = 0.85\nEnd\n\
CommandButton Command_Soldier\nCommand = UNIT_BUILD\nObject = Soldier\nEnd\n\
CommandButton Command_Elite\nCommand = UNIT_BUILD\nObject = Elite\nEnd\n\
CommandSet BarracksSet\n1 = Command_Soldier\n2 = Command_Elite\nEnd\n\
Object Barracks\nKindOf = STRUCTURE IMMOBILE\nCommandSet = BarracksSet\nEnergyProduction = -1\n\
Behavior = ProductionUpdate PU\nEnd\n\
Behavior = DefaultProductionExitUpdate Exit\nUnitCreatePoint = X:30.0 Y:0.0 Z:0.0\nNaturalRallyPoint = X:60.0 Y:0.0 Z:0.0\nEnd\nEnd\n\
Object Factory\nKindOf = STRUCTURE IMMOBILE\nCommandSet = BarracksSet\n\
Behavior = ProductionUpdate PU\nQuantityModifier = Soldier 2\nEnd\n\
Behavior = QueueProductionExitUpdate Exit\nUnitCreatePoint = X:30.0 Y:0.0 Z:0.0\nNaturalRallyPoint = X:60.0 Y:0.0 Z:0.0\nExitDelay = 1000\nEnd\nEnd\n\
Object DoorFactory\nKindOf = STRUCTURE IMMOBILE\nCommandSet = BarracksSet\n\
Behavior = ProductionUpdate PU\nNumDoorAnimations = 1\nDoorOpeningTime = 500\nDoorWaitOpenTime = 1000\nDoorCloseTime = 500\nEnd\n\
Behavior = DefaultProductionExitUpdate Exit\nUnitCreatePoint = X:30.0 Y:0.0 Z:0.0\nNaturalRallyPoint = X:60.0 Y:0.0 Z:0.0\nEnd\nEnd\n\
Object PowerPlant\nKindOf = STRUCTURE IMMOBILE\nEnergyProduction = 5\nEnd\n\
Object Academy\nKindOf = STRUCTURE IMMOBILE\nEnd\n\
Object Soldier\nKindOf = INFANTRY\nBuildCost = 200\nBuildTime = 2.0\nLocomotor = SET_NORMAL L\nGeometryMajorRadius = 3\n\
Prerequisites\nObject = Barracks Factory DoorFactory\nEnd\n\
Behavior = AIUpdateInterface AI\nEnd\nBehavior = PhysicsBehavior P\nEnd\nEnd\n\
Object Elite\nKindOf = INFANTRY\nBuildCost = 500\nBuildTime = 4.0\nLocomotor = SET_NORMAL L\nGeometryMajorRadius = 3\n\
Prerequisites\nObject = Barracks\nObject = Academy\nEnd\n\
Behavior = AIUpdateInterface AI\nEnd\nBehavior = PhysicsBehavior P\nEnd\nEnd\n\
Locomotor L\nSurfaces = GROUND\nSpeed = 30\nAcceleration = 900\nBraking = 900\nTurnRate = 360\nEnd\n";

fn sim() -> Simulation {
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI));
    let map = Map {
        width: 84,
        height: 84,
        border: 2,
        boundaries: vec![[80, 80]],
        heights: vec![0; 84 * 84],
        ..Default::default()
    };
    Simulation::new(Arc::new(map), Arc::new(Templates::from_definitions(&defs)), 1)
}
fn soldiers(s: &Simulation) -> Vec<u32> {
    s.objects.values().filter(|o| o.template == "Soldier").map(|o| o.id).collect()
}

#[test]
fn script_team_work_orders_use_factory_production_and_assign_members() {
    use ih_formats::scripts::{Call, Parameter, Script, ScriptList};
    use ih_sim::script_engine::{Difficulty, ScriptEngine, Side, teams::Prototype};
    let mut s = sim();
    s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    s.player(1).deposit(1000);
    let parameter = |string: &str| Parameter { kind: 3, int: 0, real: 0.0, string: string.into(), coord: None };
    let build = Call { index: 0, name: Some("BUILD_TEAM".into()), params: vec![parameter("Attackers")] };
    let truth = Call { index: 0, name: Some("CONDITION_TRUE".into()), params: vec![] };
    let mut list = ScriptList {
        scripts: vec![
            Script {
                active: true,
                one_shot: true,
                difficulty: [true; 3],
                conditions: vec![vec![truth.clone()]],
                actions: vec![build.clone(), build],
                ..Default::default()
            },
            Script {
                name: "Created".into(),
                active: true,
                one_shot: true,
                subroutine: true,
                difficulty: [true; 3],
                conditions: vec![vec![truth]],
                actions: vec![Call {
                    index: 0,
                    name: Some("INCREMENT_COUNTER".into()),
                    params: vec![Parameter { int: 1, ..parameter("") }, parameter("Creations")],
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut generic = list.scripts[1].clone();
    generic.name = "Generic".into();
    generic.active = false;
    generic.subroutine = false;
    generic.actions[0].params[1].string = "GenericRuns".into();
    list.scripts.push(generic);
    let mut engine = ScriptEngine::new(vec![Side::new(1, Difficulty::Normal, &list)]);
    engine.prototypes.insert(
        "Attackers".into(),
        Prototype {
            player: 1,
            units: vec![("Soldier".into(), 2, 2)],
            limit: 2,
            on_create: "Created".into(),
            hooks: vec!["Generic".into()],
            ..Default::default()
        },
    );
    s.start_scripts(engine);
    for _ in 0..600 {
        s.step();
    }
    assert_eq!(soldiers(&s).len(), 4);
    assert_eq!(s.money(1), 200);
    let engine = s.script_engine.as_ref().unwrap();
    assert_eq!(engine.counters["Creations"].value, 1, "a one-shot event script switches off for every team");
    assert_eq!(engine.counters["GenericRuns"].value, 2, "generic one-shots run independently per team");
    assert!(engine.build_queue.is_empty() && engine.ready_queue.is_empty());
    assert!(engine.teams.values().all(|t| t.ready && t.members.len() == 2));
    assert!(engine.teams[&1].members.is_disjoint(&engine.teams[&2].members));
}

#[test]
fn one_shot_supply_spawn_waits_for_construction_and_costs_nothing() {
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI));
    defs.add_document(ih_ini::parse(b"Object SupplyFactory\nKindOf = STRUCTURE IMMOBILE\nBehavior = DefaultProductionExitUpdate Exit\nUnitCreatePoint = X:30 Y:0 Z:0\nNaturalRallyPoint = X:60 Y:0 Z:0\nEnd\nBehavior = SpawnBehavior Spawn\nSpawnNumber = 1\nSpawnTemplateName = Soldier\nOneShot = Yes\nSlavesHaveFreeWill = Yes\nEnd\nEnd\n"));
    let mut s = Simulation::new(sim().map.clone(), Arc::new(Templates::from_definitions(&defs)), 1);
    let factory = s.spawn("SupplyFactory", [300.0, 300.0], 1).unwrap();
    s.objects.get_mut(&factory).unwrap().status |= ih_sim::construction::under_construction_bit();
    for _ in 0..10 {
        s.step();
    }
    assert!(soldiers(&s).is_empty());
    s.objects.get_mut(&factory).unwrap().status &= !ih_sim::construction::under_construction_bit();
    for _ in 0..100 {
        s.step();
    }
    assert_eq!(soldiers(&s).len(), 1);
    assert_eq!(s.money(1), 0);
}

#[test]
fn sequential_script_waits_for_approach_path_before_running_next_action() {
    use ih_formats::{
        map::{Dict, DictValue, MapObject},
        scripts::{Call, Parameter, Script, ScriptList},
    };
    use ih_sim::script_engine::{Difficulty, ScriptEngine, Side, SkirmishPlayer, teams::Team};
    let mut s = sim();
    let unit = s.spawn("Soldier", [300.0, 300.0], 1).unwrap();
    let map = Arc::make_mut(&mut s.map);
    for (id, x) in [(10, 400.0), (20, 600.0)] {
        map.objects.push(MapObject {
            position: [x, 300.0, 0.0],
            angle: 0.0,
            flags: 0,
            name: "Waypoint".into(),
            properties: Dict(vec![
                ("waypointID".into(), DictValue::Int(id)),
                ("waypointPathLabel1".into(), DictValue::Ascii("Center2".into())),
            ]),
        });
    }
    map.waypoint_links.push([10, 20]);
    let param = |v: &str| Parameter { kind: 3, int: 0, real: 0.0, string: v.into(), coord: None };
    let call = |name: &str, params: Vec<Parameter>| Call { index: 0, name: Some(name.into()), params };
    let list = ScriptList {
        scripts: vec![
            Script {
                active: true,
                one_shot: true,
                difficulty: [true; 3],
                conditions: vec![vec![call("CONDITION_TRUE", vec![])]],
                actions: vec![call("TEAM_EXECUTE_SEQUENTIAL_SCRIPT", vec![param("Attackers"), param("Route")])],
                ..Default::default()
            },
            Script {
                name: "Route".into(),
                subroutine: true,
                actions: vec![
                    call("SKIRMISH_FOLLOW_APPROACH_PATH", vec![param("<This Team>"), param("Center")]),
                    call("INCREMENT_COUNTER", vec![Parameter { int: 1, ..param("") }, param("Arrived")]),
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let players = vec![
        SkirmishPlayer { player: 1, side: "America".into(), start: 0, ai: None, name: "player0".into() },
        SkirmishPlayer {
            player: 2,
            side: "China".into(),
            start: 1,
            ai: Some(Difficulty::Normal),
            name: "player1".into(),
        },
    ];
    let mut engine = ScriptEngine::new(vec![Side::new(1, Difficulty::Normal, &list)]).with_players(players);
    engine.teams.insert(
        1,
        Team {
            player: 1,
            prototype: "Attackers".into(),
            members: [unit].into_iter().collect(),
            ready: true,
            ..Default::default()
        },
    );
    s.start_scripts(engine);
    for _ in 0..3 {
        s.step();
    }
    assert!(!s.script_engine.as_ref().unwrap().counters.contains_key("Arrived"));
    for _ in 0..600 {
        s.step();
    }
    assert_eq!(s.script_engine.as_ref().unwrap().counters["Arrived"].value, 1);
    assert!(s.objects[&unit].position[0] > 580.0);
    assert!(s.script_engine.as_ref().unwrap().teams[&1].sequence.is_none());
}
/// Steps until a new soldier appears; returns the frame it was made on.
fn until_soldier(s: &mut Simulation, limit: u32) -> Option<u32> {
    let n = soldiers(s).len();
    for _ in 0..limit {
        s.step();
        if soldiers(s).len() > n {
            return Some(s.frame - 1);
        }
    }
    None
}

#[test]
fn production_costs_money_takes_build_time_and_exits_to_the_rally_point() {
    let mut s = sim();
    let b = s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    s.enqueue(0, Command::Deposit { player: 1, amount: 1000 }).unwrap();
    s.enqueue(1, Command::Produce { factory: b, template: "Soldier".into() }).unwrap();
    s.step();
    assert_eq!(s.money(1), 1000);
    // 2 s at 30 frames a second with full power: the 60th update, frame 60.
    assert_eq!(until_soldier(&mut s, 200), Some(60));
    assert_eq!(s.money(1), 800);
    let id = soldiers(&s)[0];
    let o = &s.objects[&id];
    // Created at the create point; its AI already took its first step this frame.
    assert!((o.position[0] - 330.0).abs() < 1.5 && (o.position[1] - 300.0).abs() < 0.5, "{:?}", o.position);
    assert!(o.ai.cmd_from_ai);
    for _ in 0..200 {
        s.step();
    }
    let p = s.objects[&id].position;
    assert!((p[0] - 360.0).abs() < 6.0 && (p[1] - 300.0).abs() < 6.0, "at the natural rally point: {p:?}");
    assert!(s.objects[&b].production.as_ref().unwrap().queue.is_empty());
}

#[test]
fn low_power_slows_production_and_more_factories_speed_it_up() {
    let mut s = sim();
    s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    let t = s.templates.objects["Soldier"].clone();
    // No power plant: the barracks' 1 unit of consumption is unmet.
    let rate: f32 = (1.0f32 - 1.0 * 0.4).clamp(0.5, 0.8);
    assert_eq!(s.time_to_build(&t, 1), (60.0 / rate) as i32);
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    assert_eq!(s.time_to_build(&t, 1), 60);
    s.spawn("Barracks", [300.0, 500.0], 1).unwrap();
    assert_eq!(s.time_to_build(&t, 1), (60.0f32 * 0.85) as i32);
}

#[test]
fn production_needs_money_prerequisites_and_queue_space() {
    let mut s = sim();
    let b = s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.enqueue(0, Command::Deposit { player: 1, amount: 2000 }).unwrap();
    // No academy yet.
    s.enqueue(1, Command::Produce { factory: b, template: "Elite".into() }).unwrap();
    for _ in 0..9 {
        s.enqueue(1, Command::Produce { factory: b, template: "Soldier".into() }).unwrap();
    }
    s.step();
    s.step();
    let p = s.objects[&b].production.as_ref().unwrap();
    // 2000 buys ten soldiers, but the queue holds nine.
    assert_eq!(p.queue.len(), 9);
    assert_eq!(s.money(1), 2000 - 9 * 200);
    assert_eq!(s.events.len(), 1, "{:?}", s.events);
    // Cancelling refunds in full.
    let last = p.queue.back().unwrap().id;
    s.enqueue(2, Command::CancelProduction { factory: b, production: last }).unwrap();
    s.step();
    assert_eq!(s.money(1), 2000 - 8 * 200);
    // Not enough money for an elite (500), even with the academy.
    s.spawn("Academy", [500.0, 300.0], 1).unwrap();
    s.enqueue(3, Command::Produce { factory: b, template: "Elite".into() }).unwrap();
    s.step();
    assert_eq!(s.objects[&b].production.as_ref().unwrap().queue.len(), 8);
    assert!(s.events.last().unwrap().contains("NoMoney"), "{:?}", s.events);
    s.enqueue(4, Command::Deposit { player: 1, amount: 100 }).unwrap();
    s.enqueue(4, Command::Produce { factory: b, template: "Elite".into() }).unwrap();
    s.step();
    assert_eq!(s.objects[&b].production.as_ref().unwrap().queue.len(), 9);
    assert_eq!(s.money(1), 0);
}

#[test]
fn a_queue_exit_spaces_out_a_batch_and_a_door_delays_the_exit() {
    let mut s = sim();
    let f = s.spawn("Factory", [300.0, 300.0], 1).unwrap();
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    s.enqueue(0, Command::Deposit { player: 1, amount: 1000 }).unwrap();
    s.enqueue(1, Command::Produce { factory: f, template: "Soldier".into() }).unwrap();
    s.enqueue(1, Command::SetRallyPoint { object: f, position: [300.0, 500.0] }).unwrap();
    // One build makes two soldiers; the second waits out the one-second exit delay.
    let first = until_soldier(&mut s, 200).unwrap();
    assert_eq!(first, 60);
    let second = until_soldier(&mut s, 200).unwrap();
    assert_eq!(second, first + 31);
    assert!(s.objects[&f].production.as_ref().unwrap().queue.is_empty());
    for _ in 0..400 {
        s.step();
    }
    for id in soldiers(&s) {
        let p = s.objects[&id].position;
        assert!(((p[0] - 300.0).powi(2) + (p[1] - 500.0).powi(2)).sqrt() < 20.0, "at the rally point: {p:?}");
    }

    let mut s = sim();
    let d = s.spawn("DoorFactory", [300.0, 300.0], 1).unwrap();
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    s.enqueue(0, Command::Deposit { player: 1, amount: 1000 }).unwrap();
    s.enqueue(1, Command::Produce { factory: d, template: "Soldier".into() }).unwrap();
    // Built on frame 60; the door opens for 15 frames and the unit leaves on the 16th.
    assert_eq!(until_soldier(&mut s, 200), Some(76));
}

#[test]
fn a_factory_without_an_exit_takes_no_orders() {
    use ih_sim::production::CanMake;
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI));
    defs.add_document(ih_ini::parse(b"Object Airfield\nKindOf = STRUCTURE IMMOBILE\nCommandSet = BarracksSet\nBehavior = ProductionUpdate PU\nEnd\nEnd\n"));
    let mut s = Simulation::new(sim().map.clone(), Arc::new(Templates::from_definitions(&defs)), 1);
    s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.spawn("PowerPlant", [500.0, 500.0], 1).unwrap();
    let airfield = s.spawn("Airfield", [400.0, 500.0], 1).unwrap();
    s.player(1).deposit(1000);
    assert_eq!(s.can_make_unit(airfield, "Soldier"), CanMake::ParkingPlacesFull);
    s.enqueue(0, Command::Produce { factory: airfield, template: "Soldier".into() }).unwrap();
    for _ in 0..200 {
        s.step();
    }
    assert_eq!((s.money(1), soldiers(&s).len()), (1000, 0));
}

#[test]
fn production_is_deterministic() {
    let run = || {
        let mut s = sim();
        let f = s.spawn("Factory", [300.0, 300.0], 1).unwrap();
        s.enqueue(0, Command::Deposit { player: 1, amount: 1000 }).unwrap();
        for _ in 0..3 {
            s.enqueue(1, Command::Produce { factory: f, template: "Soldier".into() }).unwrap();
        }
        let mut hashes = vec![];
        for _ in 0..600 {
            s.step();
            hashes.push(s.state_hash());
        }
        (hashes, soldiers(&s).len())
    };
    let (a, n) = run();
    assert_eq!(a, run().0);
    assert_eq!(n, 6);
}

#[test]
fn presentation_notices_report_missing_funds_without_changing_hashes() {
    let mut s = sim();
    let b = s.spawn("Barracks", [300.0, 300.0], 1).unwrap();
    s.enqueue(0, Command::Produce { factory: b, template: "Soldier".into() }).unwrap();
    s.step();
    assert_eq!(s.notices, [ih_sim::notices::Notice::InsufficientFunds { player: 1 }]);
    let hash = s.state_hash();
    s.notices.clear();
    assert_eq!(s.state_hash(), hash);
    s.notices.push(ih_sim::notices::Notice::UpgradeComplete { player: 1 });
    s.step();
    assert!(s.notices.is_empty());
}
