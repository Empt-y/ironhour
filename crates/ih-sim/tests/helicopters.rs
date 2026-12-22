//! Transport helicopters (`ChinookAIUpdate`, `AIRappelState`).
use ih_formats::map::Map;
use ih_ini::definitions::Definitions;
use ih_sim::{Command, Simulation, ai::AiState, chinook::FlightStatus, templates::Templates};
use std::{collections::BTreeMap, sync::Arc};

const INI: &str = "
GameData
BaseValuePerSupplyBox = 75
End
Object DefaultThingTemplate
Behavior = DestroyDie ModuleTag_DefaultDestroyDie
End
End
Object Field
KindOf = STRUCTURE IMMOBILE FS_AIRFIELD
GeometryMajorRadius = 60
Body = ActiveBody B
MaxHealth = 1000
InitialHealth = 1000
End
Behavior = ParkingPlaceBehavior PP
HealAmountPerSecond = 30
NumRows = 1
NumCols = 2
HasRunways = Yes
End
End
Object Chinook
KindOf = VEHICLE TRANSPORT AIRCRAFT HARVESTER
Geometry = BOX
GeometryMajorRadius = 20
GeometryMinorRadius = 6
GeometryHeight = 12
Locomotor = SET_NORMAL Air
Locomotor = SET_TAXIING Taxi
Body = ActiveBody B
MaxHealth = 300
InitialHealth = 300
End
Behavior = PhysicsBehavior P
Mass = 50
End
Behavior = ChinookAIUpdate AI
MaxBoxes = 2
SupplyCenterActionDelay = 100
SupplyWarehouseActionDelay = 100
SupplyWarehouseScanDistance = 2000
NumRopes = 2
PerRopeDelayMin = 300
PerRopeDelayMax = 600
MinDropHeight = 40
RopeFinalHeight = 10
RappelSpeed = 30
UpgradedSupplyBoost = 60
End
Behavior = TransportContain C
Slots = 8
ExitDelay = 100
NumberOfExitPaths = 1
AllowInsideKindOf = INFANTRY VEHICLE
ForbidInsideKindOf = AIRCRAFT HUGE_VEHICLE
End
End
Object Gunship
KindOf = VEHICLE AIRCRAFT
GeometryMajorRadius = 7
Locomotor = SET_NORMAL Air
Locomotor = SET_TAXIING Taxi
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = PhysicsBehavior P
Mass = 50
End
Behavior = ChinookAIUpdate AI
MaxBoxes = 0
End
End
Object Soldier
KindOf = INFANTRY CAN_RAPPEL
TransportSlotCount = 1
GeometryMajorRadius = 3
Locomotor = SET_NORMAL Legs
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = AIUpdateInterface AI
End
Behavior = PhysicsBehavior P
End
End
Object Engineer
KindOf = INFANTRY
TransportSlotCount = 1
GeometryMajorRadius = 3
Locomotor = SET_NORMAL Legs
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = AIUpdateInterface AI
End
Behavior = PhysicsBehavior P
End
End
Object House
KindOf = STRUCTURE IMMOBILE
Geometry = BOX
GeometryMajorRadius = 20
GeometryMinorRadius = 20
GeometryHeight = 30
Body = ActiveBody B
MaxHealth = 1000
InitialHealth = 1000
End
Behavior = GarrisonContain C
ContainMax = 5
End
End
Object Barracks
KindOf = STRUCTURE IMMOBILE FS_BARRACKS
GeometryMajorRadius = 20
Body = ActiveBody B
MaxHealth = 1000
InitialHealth = 1000
End
Behavior = GarrisonContain C
ContainMax = 5
End
End
Object Pile
KindOf = IMMOBILE
GeometryMajorRadius = 10
Behavior = SupplyWarehouseDockUpdate Dock
NumberApproachPositions = -1
StartingBoxes = 100
End
End
Object Center
KindOf = STRUCTURE IMMOBILE CASH_GENERATOR
GeometryMajorRadius = 10
Behavior = SupplyCenterDockUpdate Dock
NumberApproachPositions = -1
End
End
Upgrade Upgrade_AmericaSupplyLines
Type = PLAYER
BuildTime = 1
BuildCost = 0
End
Locomotor Air
Surfaces = AIR
Speed = 150
TurnRate = 180
Acceleration = 60
Lift = 120
Braking = 240
PreferredHeight = 100
ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
Appearance = HOVER
AllowAirborneMotiveForce = Yes
Apply2DFrictionWhenAirborne = Yes
SlideIntoPlaceTime = 100
End
Locomotor Taxi
Surfaces = GROUND
Speed = 50
TurnRate = 180
Acceleration = 100
Braking = 999999
ZAxisBehavior = NO_Z_MOTIVE_FORCE
Appearance = TREADS
End
Locomotor Legs
Surfaces = GROUND
Speed = 30
TurnRate = 500
Acceleration = 100
Braking = 100
StickToGround = Yes
Appearance = TWO_LEGS
End
";

fn sim() -> Simulation {
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI.as_bytes()));
    let mut t = Templates::from_definitions(&defs);
    // Two ropes, one on either side.
    let mut bones = BTreeMap::new();
    for (i, y) in [(1, -5.0), (2, 5.0)] {
        bones.insert(format!("ropestart{i:02}"), [0.0, y, 8.0]);
        bones.insert(format!("ropeend{i:02}"), [0.0, y, -5.0]);
    }
    bones.insert("exitstart".into(), [-10.0, 0.0, 0.0]);
    bones.insert("exitend".into(), [-40.0, 0.0, 0.0]);
    t.condition_bones.insert("Chinook".into(), [bones.clone(), bones.clone(), bones]);
    let map = Map {
        width: 204,
        height: 204,
        border: 2,
        boundaries: vec![[200, 200]],
        heights: vec![0; 204 * 204],
        ..Default::default()
    };
    Simulation::new(Arc::new(map), Arc::new(t), 5)
}
fn run(s: &mut Simulation, frames: u32) {
    for _ in 0..frames {
        s.step();
    }
}
/// Steps until `done`, failing after `limit` frames.
fn until(s: &mut Simulation, limit: u32, what: &str, done: impl Fn(&Simulation) -> bool) {
    for _ in 0..limit {
        if done(s) {
            return;
        }
        s.step();
    }
    panic!("not {what} within {limit} frames: {:?}", s.events);
}
fn order(s: &mut Simulation, c: Command) {
    s.enqueue(s.frame, c).unwrap();
}
fn status(s: &Simulation, id: u32) -> FlightStatus {
    s.objects[&id].chinook.as_ref().unwrap().status
}
fn z(s: &Simulation, id: u32) -> f32 {
    s.objects[&id].position[2]
}
fn dist(s: &Simulation, a: u32, b: [f32; 2]) -> f32 {
    let p = s.objects[&a].position;
    ((p[0] - b[0]).powi(2) + (p[1] - b[1]).powi(2)).sqrt()
}
fn hurt(object: u32, amount: f32) -> Command {
    Command::Damage { object, amount, damage_type: "UNRESISTABLE".into(), death_type: "NORMAL".into(), source: 0 }
}
fn alive(s: &Simulation, id: u32) -> bool {
    s.objects.get(&id).is_some_and(|o| !o.dead)
}
/// A Chinook in the air with these units aboard.
fn loaded(s: &mut Simulation, at: [f32; 2], units: &[&str]) -> (u32, Vec<u32>) {
    let c = s.spawn("Chinook", at, 1).unwrap();
    let ids: Vec<u32> = units
        .iter()
        .enumerate()
        .map(|(i, u)| s.spawn(u, [at[0] + 60.0, at[1] + 15.0 * i as f32], 1).unwrap())
        .collect();
    run(s, 90);
    assert!((z(s, c) - 100.0).abs() < 5.0);
    for &object in &ids {
        order(s, Command::Enter { object, target: c });
    }
    let n = ids.len();
    until(s, 600, "loaded", |s| s.riders_of(c).len() == n);
    until(s, 200, "up again", |s| status(s, c) == FlightStatus::Flying);
    (c, ids)
}

#[test]
fn it_lands_for_passengers_and_lifts_off_when_they_are_in() {
    let mut s = sim();
    let c = s.spawn("Chinook", [500.0, 500.0], 1).unwrap();
    let a = s.spawn("Soldier", [600.0, 500.0], 1).unwrap();
    run(&mut s, 90);
    assert!((z(&s, c) - 100.0).abs() < 5.0);
    order(&mut s, Command::Enter { object: a, target: c });
    until(&mut s, 100, "landed", |s| status(s, c) == FlightStatus::Landed);
    run(&mut s, 3);
    assert_eq!(z(&s, c), 0.0);
    // Down, it stands in others' way like a ground vehicle.
    assert!(s.objects[&c].cur_cell.is_some());
    until(&mut s, 300, "boarded", |s| s.riders_of(c) == vec![a]);
    until(&mut s, 200, "up again", |s| status(s, c) == FlightStatus::Flying);
    run(&mut s, 30);
    assert!((z(&s, c) - 100.0).abs() < 5.0, "{}", z(&s, c));
    assert!(s.objects[&c].cur_cell.is_none());
    assert_eq!(s.failed_orders, 0);
}

#[test]
fn passengers_wait_for_the_ground_to_get_out() {
    let mut s = sim();
    let (c, _) = loaded(&mut s, [500.0, 500.0], &["Soldier", "Engineer"]);
    let riders = s.riders_of(c);
    order(&mut s, Command::Move { object: c, target: [1000.0, 500.0] });
    run(&mut s, 60);
    // In mid-flight: it lands right there.
    order(&mut s, Command::Evacuate { object: c });
    s.step();
    assert_eq!(status(&s, c), FlightStatus::Landing);
    while status(&s, c) == FlightStatus::Landing {
        assert_eq!(s.riders_of(c), riders);
        s.step();
    }
    until(&mut s, 60, "empty", |s| s.riders_of(c).is_empty());
    assert!(dist(&s, c, [1000.0, 500.0]) > 100.0);
    until(&mut s, 200, "up again", |s| status(s, c) == FlightStatus::Flying);
    for r in riders {
        assert_eq!(z(&s, r), 0.0);
    }
    // One passenger told to get out is enough for it to land.
    let (c, riders) = loaded(&mut s, [500.0, 1000.0], &["Soldier", "Engineer"]);
    order(&mut s, Command::Exit { object: riders[1] });
    until(&mut s, 200, "one out", |s| s.riders_of(c) == vec![riders[0]]);
    assert_eq!(z(&s, riders[1]), 0.0);
    until(&mut s, 200, "up again", |s| status(s, c) == FlightStatus::Flying);
}

#[test]
fn an_order_given_on_the_ground_waits_for_the_take_off() {
    let mut s = sim();
    let c = s.spawn("Chinook", [500.0, 500.0], 1).unwrap();
    let a = s.spawn("Soldier", [800.0, 500.0], 1).unwrap();
    run(&mut s, 90);
    order(&mut s, Command::Enter { object: a, target: c });
    until(&mut s, 100, "landed", |s| status(s, c) == FlightStatus::Landed);
    order(&mut s, Command::Move { object: c, target: [500.0, 900.0] });
    s.step();
    let k = s.objects[&c].chinook.as_ref().unwrap();
    assert!(k.pending && k.status == FlightStatus::TakingOff && s.objects[&c].has_orders());
    until(&mut s, 400, "there", |s| dist(s, c, [500.0, 900.0]) < 15.0);
    // The soldier follows, and it lands for them there.
    until(&mut s, 1200, "boarded", |s| s.riders_of(c) == vec![a]);
    assert!(dist(&s, c, [500.0, 900.0]) < 80.0);
    assert_eq!(s.failed_orders, 0);
}

#[test]
fn soldiers_board_a_helicopter_that_is_already_down() {
    let mut s = sim();
    let c = s.spawn("Chinook", [500.0, 500.0], 1).unwrap();
    let far = s.spawn("Soldier", [900.0, 500.0], 1).unwrap();
    let near = s.spawn("Soldier", [600.0, 560.0], 1).unwrap();
    run(&mut s, 90);
    order(&mut s, Command::Enter { object: far, target: c });
    until(&mut s, 100, "landed", |s| status(s, c) == FlightStatus::Landed);
    run(&mut s, 30);
    order(&mut s, Command::Enter { object: near, target: c });
    until(&mut s, 400, "near one in", |s| s.riders_of(c) == vec![near]);
    assert_eq!(status(&s, c), FlightStatus::Landed);
    until(&mut s, 600, "both in", |s| s.riders_of(c) == vec![near, far]);
}

#[test]
fn passengers_of_one_shot_down_are_lost_but_not_those_of_one_on_the_ground() {
    let mut s = sim();
    let (c, riders) = loaded(&mut s, [500.0, 500.0], &["Soldier"]);
    order(&mut s, hurt(c, 1000.0));
    run(&mut s, 5);
    assert!(!alive(&s, c) && !alive(&s, riders[0]));
    let (c, riders) = loaded(&mut s, [500.0, 1000.0], &["Soldier"]);
    let far = s.spawn("Soldier", [900.0, 1000.0], 1).unwrap();
    order(&mut s, Command::Enter { object: far, target: c });
    until(&mut s, 200, "landed", |s| status(s, c) == FlightStatus::Landed);
    order(&mut s, hurt(c, 1000.0));
    run(&mut s, 5);
    assert!(!alive(&s, c) && alive(&s, riders[0]) && alive(&s, far));
}

#[test]
fn it_is_repaired_beside_an_airfield() {
    let mut s = sim();
    let field = s.spawn("Field", [500.0, 500.0], 1).unwrap();
    for unit in ["Chinook", "Gunship"] {
        let c = s.spawn(unit, [900.0, 500.0], 1).unwrap();
        run(&mut s, 90);
        assert!(!s.can_get_repaired_at(c, field), "nothing to repair");
        order(&mut s, hurt(c, 60.0));
        s.step();
        assert!(s.can_get_repaired_at(c, field));
        order(&mut s, Command::Enter { object: c, target: field });
        until(&mut s, 400, "landed", |s| status(s, c) == FlightStatus::Landed);
        assert!((55.0..150.0).contains(&dist(&s, c, [500.0, 500.0])), "{:?}", s.objects[&c].position);
        let before = s.objects[&c].health.as_ref().unwrap().current;
        run(&mut s, 30);
        assert!(s.objects[&c].health.as_ref().unwrap().current > before);
        until(&mut s, 200, "repaired and up", |s| status(s, c) == FlightStatus::Flying);
        let h = s.objects[&c].health.as_ref().unwrap();
        assert_eq!(h.current, h.max);
        assert_eq!(s.objects[&c].chinook.as_ref().unwrap().healing, 0);
        // Away again, so that the next one has the place.
        order(&mut s, Command::Move { object: c, target: [1200.0, 1200.0] });
        run(&mut s, 200);
    }
    assert_eq!(s.failed_orders, 0);
}

#[test]
fn an_order_ends_a_repair_early() {
    let mut s = sim();
    let field = s.spawn("Field", [500.0, 500.0], 1).unwrap();
    // It carries nobody, so only an order gets it off the ground.
    let c = s.spawn("Gunship", [700.0, 500.0], 1).unwrap();
    run(&mut s, 90);
    order(&mut s, hurt(c, 90.0));
    order(&mut s, Command::Enter { object: c, target: field });
    until(&mut s, 400, "landed", |s| status(s, c) == FlightStatus::Landed);
    order(&mut s, Command::Move { object: c, target: [1000.0, 500.0] });
    until(&mut s, 400, "away", |s| dist(s, c, [1000.0, 500.0]) < 15.0);
    let h = s.objects[&c].health.as_ref().unwrap().current;
    run(&mut s, 60);
    assert_eq!(s.objects[&c].health.as_ref().unwrap().current, h);
    assert!(h < 100.0);
}

#[test]
fn passenger_duty_costs_the_supplies_and_stops_the_gathering() {
    let mut s = sim();
    let pile = s.spawn("Pile", [800.0, 500.0], 0).unwrap();
    s.spawn("Center", [500.0, 500.0], 1).unwrap();
    let c = s.spawn("Chinook", [650.0, 500.0], 1).unwrap();
    let a = s.spawn("Soldier", [650.0, 600.0], 1).unwrap();
    let boxes = |s: &Simulation| s.objects[&c].truck.as_ref().unwrap().boxes;
    order(&mut s, Command::Dock { object: c, target: pile });
    until(&mut s, 2000, "paid", |s| s.money(1) >= 150);
    until(&mut s, 2000, "carrying boxes", |s| boxes(s) == 2);
    order(&mut s, Command::Stop { object: c });
    order(&mut s, Command::Enter { object: a, target: c });
    until(&mut s, 600, "boarded", |s| s.riders_of(c) == vec![a]);
    assert_eq!(boxes(&s), 0);
    // With someone aboard it does not gather, even when told to.
    until(&mut s, 200, "up again", |s| status(s, c) == FlightStatus::Flying);
    let money = s.money(1);
    order(&mut s, Command::Dock { object: c, target: pile });
    run(&mut s, 1500);
    assert_eq!(s.money(1), money);
    order(&mut s, Command::Evacuate { object: c });
    until(&mut s, 400, "empty", |s| s.riders_of(c).is_empty());
    run(&mut s, 200);
    order(&mut s, Command::Dock { object: c, target: pile });
    until(&mut s, 3000, "gathering again", |s| s.money(1) > money);
}

#[test]
fn supply_lines_add_to_every_delivery() {
    let mut s = sim();
    let pile = s.spawn("Pile", [800.0, 500.0], 0).unwrap();
    s.spawn("Center", [500.0, 500.0], 1).unwrap();
    let c = s.spawn("Chinook", [650.0, 500.0], 1).unwrap();
    s.player(1).upgrades.completed.insert("Upgrade_AmericaSupplyLines".into());
    order(&mut s, Command::Dock { object: c, target: pile });
    until(&mut s, 2000, "paid", |s| s.money(1) > 0);
    assert_eq!(s.money(1), 2 * 75 + 60);
}

#[test]
fn a_combat_drop_puts_down_those_who_can_rappel() {
    let mut s = sim();
    let (c, riders) = loaded(&mut s, [500.0, 500.0], &["Soldier", "Soldier", "Engineer", "Soldier"]);
    assert!(s.can_combat_drop(c));
    order(&mut s, Command::CombatDrop { object: c, target: None, position: [900.0, 500.0] });
    until(&mut s, 400, "dropping", |s| status(s, c) == FlightStatus::CombatDrop);
    assert!(dist(&s, c, [900.0, 500.0]) < 5.0);
    assert!((z(&s, c) - 100.0).abs() < 5.0);
    let at = s.objects[&c].position;
    // An order now is kept for later.
    order(&mut s, Command::Move { object: c, target: [500.0, 500.0] });
    let mut fastest = 0.0f32;
    let mut on_ropes = 0;
    while status(&s, c) == FlightStatus::CombatDrop {
        s.step();
        assert!(s.frame < 2000);
        let going: Vec<_> = riders.iter().filter(|r| s.objects[r].ai.state == AiState::Rappel).collect();
        on_ropes = on_ropes.max(going.len());
        for r in going {
            fastest = fastest.min(s.objects[r].physics.vel[2]);
        }
        if status(&s, c) == FlightStatus::CombatDrop {
            assert_eq!(s.objects[&c].position, at, "it holds still");
        }
    }
    assert!(on_ropes >= 2, "both ropes are used");
    // RappelSpeed 30 is a unit a frame.
    assert!((-1.2..=-0.9).contains(&fastest), "{fastest}");
    assert_eq!(s.riders_of(c), vec![riders[2]]);
    assert!(!s.can_combat_drop(c));
    for i in [0, 1, 3] {
        assert_eq!(z(&s, riders[i]), 0.0);
        assert!(dist(&s, riders[i], [900.0, 500.0]) < 40.0);
    }
    until(&mut s, 400, "away", |s| dist(s, c, [500.0, 500.0]) < 15.0);
    // The soldiers walk normally afterwards.
    order(&mut s, Command::Move { object: riders[0], target: [900.0, 700.0] });
    until(&mut s, 600, "walked", |s| dist(s, riders[0], [900.0, 700.0]) < 10.0);
}

#[test]
fn rappellers_take_a_building_from_its_garrison() {
    let mut s = sim();
    let house = s.spawn("House", [1000.0, 500.0], 0).unwrap();
    let guards: Vec<u32> = (0..3).map(|i| s.spawn("Soldier", [1060.0, 480.0 + 20.0 * i as f32], 2).unwrap()).collect();
    for &object in &guards {
        order(&mut s, Command::Enter { object, target: house });
    }
    until(&mut s, 400, "held", |s| s.riders_of(house).len() == 3);
    let (c, _) = loaded(&mut s, [500.0, 500.0], &["Soldier", "Soldier", "Soldier"]);
    // First in, first out.
    let riders = s.riders_of(c);
    assert!(s.can_combat_drop_into(c, house));
    order(&mut s, Command::CombatDrop { object: c, target: Some(house), position: [0.0; 2] });
    until(&mut s, 400, "dropping", |s| status(s, c) == FlightStatus::CombatDrop);
    until(&mut s, 1000, "done", |s| status(s, c) == FlightStatus::Flying);
    // The first kills two and dies, the second kills one and goes in, as does the third.
    assert!(guards.iter().all(|g| !alive(&s, *g)));
    assert!(!alive(&s, riders[0]));
    assert_eq!(s.riders_of(house), riders[1..]);
    assert_eq!(s.objects[&house].owner, 1);
}

#[test]
fn a_combat_drop_into_a_full_house_ends_beside_it_and_no_base_can_be_stormed() {
    let mut s = sim();
    let house = s.spawn("House", [1000.0, 500.0], 0).unwrap();
    let base = s.spawn("Barracks", [1000.0, 900.0], 0).unwrap();
    for i in 0..5 {
        let g = s.spawn("Soldier", [1060.0, 440.0 + 20.0 * i as f32], 1).unwrap();
        order(&mut s, Command::Enter { object: g, target: house });
    }
    until(&mut s, 400, "full", |s| s.riders_of(house).len() == 5);
    let (c, riders) = loaded(&mut s, [500.0, 500.0], &["Soldier"]);
    assert!(!s.can_combat_drop_into(c, base) && !s.can_combat_drop_into(c, riders[0]));
    order(&mut s, Command::CombatDrop { object: c, target: Some(house), position: [0.0; 2] });
    until(&mut s, 400, "dropping", |s| status(s, c) == FlightStatus::CombatDrop);
    until(&mut s, 1000, "done", |s| status(s, c) == FlightStatus::Flying);
    run(&mut s, 200);
    assert_eq!(s.riders_of(house).len(), 5);
    let p = s.objects[&riders[0]].position;
    assert!(alive(&s, riders[0]) && p[2] == 0.0, "{p:?}");
    assert!((p[0] - 1000.0).abs() > 20.0 || (p[1] - 500.0).abs() > 20.0, "{p:?}");
}

#[test]
fn a_drop_ends_with_its_helicopter() {
    let mut s = sim();
    let (c, riders) = loaded(&mut s, [500.0, 500.0], &["Soldier", "Engineer"]);
    order(&mut s, Command::CombatDrop { object: c, target: None, position: [700.0, 500.0] });
    until(&mut s, 600, "on the rope", |s| s.objects[&riders[0]].ai.state == AiState::Rappel);
    run(&mut s, 10);
    order(&mut s, hurt(c, 1000.0));
    run(&mut s, 5);
    // Whoever is still inside is lost; the one on the rope comes down.
    assert!(!alive(&s, c) && !alive(&s, riders[1]));
    run(&mut s, 200);
    assert!(alive(&s, riders[0]));
    assert_eq!((z(&s, riders[0]), s.objects[&riders[0]].ai.state), (0.0, AiState::Idle));
}

#[test]
fn the_same_orders_always_give_the_same_flight() {
    let play = || {
        let mut s = sim();
        let (c, _) = loaded(&mut s, [500.0, 500.0], &["Soldier", "Soldier", "Engineer"]);
        order(&mut s, Command::CombatDrop { object: c, target: None, position: [800.0, 700.0] });
        run(&mut s, 200);
        order(&mut s, Command::Evacuate { object: c });
        (0..600)
            .map(|_| {
                s.step();
                s.state_hash()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(play(), play());
}
