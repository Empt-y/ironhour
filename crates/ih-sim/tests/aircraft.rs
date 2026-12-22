//! Aircraft and airfields (`JetAIUpdate`, `ParkingPlaceBehavior`,
//! `JetSlowDeathBehavior`, `HelicopterSlowDeathBehavior`), and the die modules
//! that replace the default one.
use ih_formats::map::Map;
use ih_ini::definitions::Definitions;
use ih_sim::{Command, Simulation, ai::AiState, jets::JetState, production::CanMake, templates::Templates};
use std::{collections::BTreeMap, sync::Arc};

const INI: &str = "
GameData
LowEnergyPenaltyModifier = 0.4
MinLowEnergyProductionSpeed = 0.5
MaxLowEnergyProductionSpeed = 0.8
MultipleFactory = 0.85
End
CommandButton MakeJet
Command = UNIT_BUILD
Object = Jet
End
CommandButton MakeHeli
Command = UNIT_BUILD
Object = Heli
End
CommandSet FieldSet
1 = MakeJet
2 = MakeHeli
End
Object DefaultThingTemplate
Behavior = DestroyDie ModuleTag_DefaultDestroyDie
End
End
Object Field
KindOf = STRUCTURE IMMOBILE FS_AIRFIELD
CommandSet = FieldSet
GeometryMajorRadius = 60
Body = ActiveBody B
MaxHealth = 1000
InitialHealth = 1000
End
Behavior = DestroyDie D
End
Behavior = ProductionUpdate PU
NumDoorAnimations = 2
DoorOpeningTime = 500
DoorWaitOpenTime = 1000
DoorCloseTime = 500
End
Behavior = ParkingPlaceBehavior PP
HealAmountPerSecond = 30
NumRows = 1
NumCols = 2
ApproachHeight = 50
HasRunways = Yes
End
End
Object Target
KindOf = STRUCTURE IMMOBILE
GeometryMajorRadius = 10
Body = ActiveBody B
MaxHealth = 1000
InitialHealth = 1000
End
Behavior = DestroyDie D
End
End
Object Jet
KindOf = VEHICLE AIRCRAFT CAN_ATTACK
BuildCost = 100
BuildTime = 1
GeometryMajorRadius = 7
Locomotor = SET_NORMAL JetAir
Locomotor = SET_TAXIING JetTaxi
WeaponSet
Conditions = None
Weapon = PRIMARY Missile
End
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = PhysicsBehavior P
Mass = 50
End
Behavior = JetAIUpdate AI
OutOfAmmoDamagePerSecond = 10%
TakeoffPause = 500
MinHeight = 5
ReturnToBaseIdleTime = 10000
End
Behavior = JetSlowDeathBehavior Death
DestructionDelay = 99999999
FallHowFast = 110%
DelaySecondaryFromInitialDeath = 500
DelayFinalBlowUpFromHitGround = 200
End
End
Object Heli
KindOf = VEHICLE AIRCRAFT CAN_ATTACK PRODUCED_AT_HELIPAD
BuildCost = 100
BuildTime = 1
GeometryMajorRadius = 7
Locomotor = SET_NORMAL HeliAir
Locomotor = SET_TAXIING JetTaxi
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = PhysicsBehavior P
Mass = 50
End
Behavior = JetAIUpdate AI
NeedsRunway = No
KeepsParkingSpaceWhenAirborne = No
End
Behavior = HelicopterSlowDeathBehavior Death
DestructionDelay = 99999999
SpiralOrbitTurnRate = 140
SpiralOrbitForwardSpeed = 350
SpiralOrbitForwardSpeedDamping = 0.9999
MaxBraking = 190
MinSelfSpin = 100
MaxSelfSpin = 300
SelfSpinUpdateDelay = 100
SelfSpinUpdateAmount = 10
FallHowFast = 12%
DelayFromGroundToFinalDeath = 1500
FinalRubbleObject = Hull
End
End
Object Hull
End
Object Lifter
KindOf = VEHICLE AIRCRAFT
GeometryMajorRadius = 7
Locomotor = SET_NORMAL HeliAir
Body = ActiveBody B
MaxHealth = 100
InitialHealth = 100
End
Behavior = AIUpdateInterface AI
End
Behavior = PhysicsBehavior P
Mass = 50
End
End
Object Soldier
KindOf = INFANTRY
Body = ActiveBody B
MaxHealth = 10
InitialHealth = 10
End
Behavior = AIUpdateInterface AI
End
Behavior = PhysicsBehavior P
End
Behavior = SlowDeathBehavior Death
DeathTypes = ALL -CRUSHED
DestructionDelay = 1000
End
Behavior = InstantDeathBehavior Squashed
DeathTypes = NONE +CRUSHED
End
End
Object Crate
Body = ActiveBody B
MaxHealth = 10
InitialHealth = 10
End
End
Weapon Missile
PrimaryDamage = 10
AttackRange = 200
MinimumAttackRange = 40
DamageType = EXPLOSION
WeaponSpeed = 99999
DelayBetweenShots = 100
ClipSize = 2
ClipReloadTime = 2000
AutoReloadsClip = RETURN_TO_BASE
End
Locomotor JetAir
Surfaces = AIR
Speed = 150
MinSpeed = 60
TurnRate = 120
Acceleration = 120
Lift = 120
Braking = 10
PreferredHeight = 100
ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
Appearance = WINGS
CirclingRadius = 100
AllowAirborneMotiveForce = Yes
Apply2DFrictionWhenAirborne = Yes
AirborneTargetingHeight = 30
LocomotorWorksWhenDead = Yes
End
Locomotor HeliAir
Surfaces = AIR
Speed = 120
TurnRate = 180
Acceleration = 60
Lift = 120
Braking = 240
PreferredHeight = 100
ZAxisBehavior = SURFACE_RELATIVE_HEIGHT
Appearance = HOVER
AllowAirborneMotiveForce = Yes
Apply2DFrictionWhenAirborne = Yes
AirborneTargetingHeight = 30
LocomotorWorksWhenDead = Yes
End
Locomotor JetTaxi
Surfaces = GROUND
Speed = 50
TurnRate = 180
Acceleration = 100
Braking = 999999
ZAxisBehavior = NO_Z_MOTIVE_FORCE
Appearance = TREADS
End
";

/// Two hangars west of two runways that run east.
fn templates() -> Templates {
    let mut defs = Definitions::default();
    defs.add_document(ih_ini::parse(INI.as_bytes()));
    let mut t = Templates::from_definitions(&defs);
    let mut bones = BTreeMap::new();
    for (i, y) in [(1, -20.0), (2, 20.0)] {
        for (name, x) in [
            (format!("runway{i}park1han"), -50.0),
            (format!("runway{i}parking1"), -30.0),
            (format!("runway{i}prep1"), -10.0),
            (format!("runwaystart{i}"), 0.0),
            (format!("runwayend{i}"), 80.0),
        ] {
            bones.insert(name, [x, y, 0.0]);
        }
    }
    bones.insert("helipark01".to_string(), [0.0, 60.0, 0.0]);
    let angles = bones.keys().map(|b| (b.clone(), 0.0)).collect();
    t.condition_bones.insert("Field".into(), [bones.clone(), bones.clone(), bones]);
    t.bone_angles.insert("Field".into(), angles);
    t
}
fn sim() -> Simulation {
    let map = Map {
        width: 254,
        height: 254,
        border: 2,
        boundaries: vec![[250, 250]],
        heights: vec![0; 254 * 254],
        ..Default::default()
    };
    Simulation::new(Arc::new(map), Arc::new(templates()), 1)
}
fn run(s: &mut Simulation, frames: u32) {
    for _ in 0..frames {
        s.step();
    }
}
fn order(s: &mut Simulation, c: Command) {
    s.enqueue(s.frame, c).unwrap();
}
fn of(s: &Simulation, template: &str) -> Vec<u32> {
    s.objects.values().filter(|o| o.template == template && !o.dead).map(|o| o.id).collect()
}
/// An airfield with money, and `n` of the unit built and parked.
fn base(unit: &str, n: usize) -> (Simulation, u32, Vec<u32>) {
    let mut s = sim();
    let field = s.spawn("Field", [500.0, 500.0], 1).unwrap();
    s.player(1).deposit(1000);
    run(&mut s, 3);
    for _ in 0..n {
        order(&mut s, Command::Produce { factory: field, template: unit.into() });
    }
    run(&mut s, 400);
    let units = of(&s, unit);
    assert_eq!(units.len(), n, "{:?}", s.events);
    (s, field, units)
}
fn state(s: &Simulation, id: u32) -> Option<JetState> {
    s.objects[&id].jet.as_ref().unwrap().state
}
fn ammo(s: &Simulation, id: u32) -> i32 {
    s.objects[&id].weapon_set.weapons[0].as_ref().unwrap().ammo
}
fn kill(object: u32) -> Command {
    Command::Damage {
        object,
        amount: 1.0e6,
        damage_type: "UNRESISTABLE".into(),
        death_type: "NORMAL".into(),
        source: 0,
    }
}

#[test]
fn a_jet_is_built_in_its_hangar_and_taxis_to_its_place() {
    let (s, field, jets) = base("Jet", 1);
    let o = &s.objects[&jets[0]];
    let j = o.jet.as_ref().unwrap();
    assert_eq!((j.producer, j.allow_air, j.state, o.ai.state), (field, false, None, AiState::Idle));
    assert!((o.position[0] - 470.0).abs() < 1.5 && (o.position[1] - 480.0).abs() < 1.5, "{:?}", o.position);
    assert_eq!(o.position[2], 0.0);
    // The place's door stays open behind it.
    let doors = &s.objects[&field].production.as_ref().unwrap().doors;
    assert!(doors[0].hold_open && doors[0].wait_open != 0);
    assert!(!doors[1].hold_open);
}

#[test]
fn places_are_kept_from_the_order_on_and_given_back() {
    let mut s = sim();
    let field = s.spawn("Field", [500.0, 500.0], 1).unwrap();
    s.player(1).deposit(1000);
    run(&mut s, 3);
    for _ in 0..2 {
        order(&mut s, Command::Produce { factory: field, template: "Jet".into() });
    }
    run(&mut s, 1);
    assert_eq!(s.can_make_unit(field, "Jet"), CanMake::ParkingPlacesFull);
    // Helicopters need no place.
    assert_eq!(s.can_make_unit(field, "Heli"), CanMake::Ok);
    let second = s.objects[&field].production.as_ref().unwrap().queue[1].id;
    order(&mut s, Command::CancelProduction { factory: field, production: second });
    run(&mut s, 1);
    assert_eq!(s.can_make_unit(field, "Jet"), CanMake::Ok);
    assert_eq!(s.money(1), 900);
    // A lost jet gives its place back too.
    order(&mut s, Command::Produce { factory: field, template: "Jet".into() });
    run(&mut s, 400);
    assert_eq!(s.can_make_unit(field, "Jet"), CanMake::ParkingPlacesFull);
    let jet = of(&s, "Jet")[0];
    order(&mut s, kill(jet));
    run(&mut s, 3);
    assert_eq!(s.can_make_unit(field, "Jet"), CanMake::Ok);
}

#[test]
fn a_sortie_flies_fires_returns_and_reloads() {
    let (mut s, _, jets) = base("Jet", 1);
    let (jet, target) = (jets[0], s.spawn("Target", [1500.0, 500.0], 2).unwrap());
    order(&mut s, Command::Attack { object: jet, target });
    let mut seen = Vec::new();
    let mut highest = 0.0f32;
    for _ in 0..3000 {
        s.step();
        if let Some(st) = state(&s, jet)
            && seen.last() != Some(&st)
        {
            seen.push(st);
        }
        highest = highest.max(s.objects[&jet].position[2]);
        if seen.last() == Some(&JetState::Reload) && state(&s, jet).is_none() {
            break;
        }
    }
    use JetState::*;
    let expected = [
        TaxiToTakeoff,
        PauseBeforeTakeoff,
        TakingOff,
        Returning,
        LandingClearance,
        Landing,
        TaxiFromLanding,
        Orient,
        Reload,
    ];
    // Clearance for a free runway is given within the frame.
    seen.retain(|st| *st != TakeoffClearance);
    assert_eq!(seen, expected);
    assert!(highest > 90.0);
    let o = &s.objects[&jet];
    assert_eq!((ammo(&s, jet), o.position[2]), (2, 0.0));
    assert!((o.position[0] - 470.0).abs() < 1.0 && (o.position[1] - 480.0).abs() < 1.0, "{:?}", o.position);
    assert_eq!(s.objects[&target].health.as_ref().unwrap().current, 980.0);
    assert_eq!(s.failed_orders, 0);
}

#[test]
fn a_jet_with_ammunition_goes_home_after_idling() {
    let (mut s, _, jets) = base("Jet", 1);
    let jet = jets[0];
    order(&mut s, Command::Move { object: jet, target: [1200.0, 900.0] });
    run(&mut s, 500);
    assert!(s.objects[&jet].jet.as_ref().unwrap().airborne);
    // It circles for ten seconds, then lands.
    let mut frames = 0;
    while state(&s, jet) != Some(JetState::Returning) {
        s.step();
        frames += 1;
        assert!(frames < 400);
    }
    run(&mut s, 900);
    let o = &s.objects[&jet];
    assert_eq!((o.jet.as_ref().unwrap().allow_air, o.position[2]), (false, 0.0));
}

#[test]
fn a_helicopter_lands_for_repairs_and_lifts_off_again() {
    let (mut s, field, helis) = base("Heli", 1);
    let heli = helis[0];
    assert!((s.objects[&heli].position[2] - 100.0).abs() < 5.0);
    order(
        &mut s,
        Command::Damage {
            object: heli,
            amount: 50.0,
            damage_type: "UNRESISTABLE".into(),
            death_type: "NORMAL".into(),
            source: 0,
        },
    );
    order(&mut s, Command::Move { object: heli, target: [900.0, 500.0] });
    run(&mut s, 300);
    assert!(s.can_land_at(heli, field));
    order(&mut s, Command::Enter { object: heli, target: field });
    let mut landed = false;
    for _ in 0..900 {
        s.step();
        landed |= s.objects[&heli].position[2] < 1.0;
    }
    let o = &s.objects[&heli];
    assert!(landed);
    assert_eq!(o.health.as_ref().unwrap().current, 100.0);
    assert!(o.position[2] > 90.0, "{:?}", o.position);
}

#[test]
fn an_aircraft_without_jet_ai_just_stops_over_the_airfield() {
    let mut s = sim();
    let field = s.spawn("Field", [500.0, 500.0], 1).unwrap();
    let lifter = s.spawn("Lifter", [900.0, 500.0], 1).unwrap();
    run(&mut s, 200);
    order(&mut s, Command::Enter { object: lifter, target: field });
    run(&mut s, 400);
    let o = &s.objects[&lifter];
    assert_eq!((o.ai.state, o.contained_by), (AiState::Idle, None));
    assert!((o.position[0] - 500.0).abs() < 60.0, "{:?}", o.position);
}

#[test]
fn a_lost_airfield_takes_its_parked_jets_and_strands_the_rest() {
    let (mut s, field, jets) = base("Jet", 2);
    order(&mut s, Command::Move { object: jets[0], target: [1500.0, 500.0] });
    run(&mut s, 250);
    order(&mut s, kill(field));
    run(&mut s, 3);
    assert_eq!(of(&s, "Jet"), [jets[0]]);
    // Out of fuel and home: it circles where the airfield was, losing health.
    for w in s.objects.get_mut(&jets[0]).unwrap().weapon_set.weapons.iter_mut().flatten() {
        w.ammo = 0;
        w.status = ih_sim::weapons::Status::OutOfAmmo;
    }
    let mut frames = 0;
    while state(&s, jets[0]) != Some(JetState::CirclingDeadAirfield) {
        s.step();
        frames += 1;
        assert!(frames < 1500);
    }
    run(&mut s, 60);
    let health = s.objects[&jets[0]].health.as_ref().unwrap().current;
    assert!((70.0..90.0).contains(&health), "{health}");
    // A new airfield takes it in.
    let new = s.spawn("Field", [900.0, 900.0], 1).unwrap();
    run(&mut s, 1200);
    let o = &s.objects[&jets[0]];
    assert_eq!((o.jet.as_ref().unwrap().producer, o.position[2]), (new, 0.0));
    assert_eq!(ammo(&s, jets[0]), 2);
}

#[test]
fn a_jet_shot_down_falls_and_blows_up_on_the_ground() {
    let (mut s, _, jets) = base("Jet", 2);
    // Parked: gone at once.
    order(&mut s, kill(jets[1]));
    run(&mut s, 2);
    assert!(!s.objects.contains_key(&jets[1]));
    order(&mut s, Command::Move { object: jets[0], target: [1500.0, 500.0] });
    run(&mut s, 350);
    order(&mut s, kill(jets[0]));
    run(&mut s, 2);
    let from = s.objects[&jets[0]].position;
    assert!(from[2] > 80.0 && s.objects[&jets[0]].dead);
    let mut last = from;
    let mut frames = 0;
    while let Some(o) = s.objects.get(&jets[0]) {
        last = o.position;
        s.step();
        frames += 1;
        assert!(frames < 200);
    }
    // It kept going forward while it fell.
    let gone = (last[0] - from[0]).hypot(last[1] - from[1]);
    assert!(last[2] <= 0.1 && gone > 50.0, "{from:?} {last:?}");
}

#[test]
fn a_helicopter_shot_down_spins_and_leaves_a_hull() {
    let (mut s, _, helis) = base("Heli", 1);
    order(&mut s, kill(helis[0]));
    run(&mut s, 2);
    let from = s.objects[&helis[0]].angle;
    run(&mut s, 5);
    assert_ne!(s.objects[&helis[0]].angle, from);
    run(&mut s, 400);
    assert!(!s.objects.contains_key(&helis[0]));
    let hull = of(&s, "Hull");
    assert_eq!(hull.len(), 1);
    assert!(s.objects[&hull[0]].position[2] < 2.0);
}

#[test]
fn an_objects_own_die_modules_replace_the_default_one() {
    let mut s = sim();
    let soldier = s.spawn("Soldier", [300.0, 300.0], 1).unwrap();
    let crushed = s.spawn("Soldier", [400.0, 300.0], 1).unwrap();
    let plain = s.spawn("Crate", [500.0, 300.0], 1).unwrap();
    order(&mut s, kill(soldier));
    order(&mut s, kill(plain));
    order(
        &mut s,
        Command::Damage {
            object: crushed,
            amount: 1.0e6,
            damage_type: "CRUSH".into(),
            death_type: "CRUSHED".into(),
            source: 0,
        },
    );
    run(&mut s, 2);
    // SlowDeathBehavior: the body lies there for a second.
    assert!(s.objects.get(&soldier).is_some_and(|o| o.dead));
    assert!(!s.objects.contains_key(&crushed), "InstantDeathBehavior");
    assert!(!s.objects.contains_key(&plain), "the default DestroyDie");
    run(&mut s, 40);
    assert!(!s.objects.contains_key(&soldier));
}

#[test]
fn aircraft_are_deterministic() {
    let play = || {
        let (mut s, field, jets) = base("Jet", 2);
        let target = s.spawn("Target", [1500.0, 500.0], 2).unwrap();
        order(&mut s, Command::Attack { object: jets[0], target });
        order(&mut s, Command::Guard { object: jets[1], position: [1300.0, 700.0] });
        let mut hashes = vec![];
        for i in 0..1500 {
            if i == 900 {
                order(&mut s, kill(field));
            }
            s.step();
            hashes.push(s.state_hash());
        }
        hashes
    };
    assert_eq!(play(), play());
}
