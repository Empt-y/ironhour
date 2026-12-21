use ih_sim::{Simulation, templates::Templates, weapons::Relationship};
use std::sync::Arc;
fn game() -> Simulation {
    let mut defs = ih_ini::definitions::Definitions::default();
    defs.add_document(ih_ini::parse(b"Object Base\nKindOf = STRUCTURE IMMOBILE MP_COUNT_FOR_VICTORY\nEnd\nObject Soldier\nKindOf = INFANTRY\nEnd\nObject Prop\nKindOf = STRUCTURE IMMOBILE\nEnd\n"));
    let map = ih_formats::map::Map { width: 64, height: 64, heights: vec![0; 4096], ..Default::default() };
    Simulation::new(Arc::new(map), Arc::new(Templates::from_definitions(&defs)), 1)
}
fn tick(s: &mut Simulation) {
    for _ in 0..3 {
        s.step();
    }
}
#[test]
fn losing_counted_buildings_ends_a_skirmish_even_with_surviving_units() {
    let mut s = game();
    s.spawn("Base", [100.0, 100.0], 1).unwrap();
    let enemy = s.spawn("Base", [400.0, 400.0], 2).unwrap();
    s.spawn("Soldier", [450.0, 450.0], 2).unwrap();
    s.spawn("Prop", [450.0, 400.0], 2).unwrap();
    s.configure_match([(1, None), (2, None)]);
    tick(&mut s);
    assert!(s.match_state.as_ref().unwrap().result.is_none());
    s.remove(enemy).unwrap();
    tick(&mut s);
    let state = s.match_state.as_ref().unwrap();
    assert!(state.players[&2].defeated);
    assert_eq!(state.result.as_ref().unwrap().winners, [1]);
    let result = state.result.clone();
    tick(&mut s);
    assert_eq!(s.match_state.as_ref().unwrap().result, result);
}
#[test]
fn alliances_share_victory_and_map_civilians_are_neutral() {
    let mut s = game();
    let allied = s.spawn("Base", [100.0, 100.0], 1).unwrap();
    s.spawn("Base", [200.0, 100.0], 2).unwrap();
    let enemy = s.spawn("Base", [400.0, 400.0], 3).unwrap();
    s.configure_match([(1, Some(1)), (2, Some(1)), (3, None)]);
    assert_eq!(s.players_relationship(1, 2), Relationship::Allies);
    assert_eq!(s.players_relationship(1, 3), Relationship::Enemies);
    assert_eq!(s.players_relationship(1, 4), Relationship::Neutral);
    s.remove(allied).unwrap();
    tick(&mut s);
    assert!(s.match_state.as_ref().unwrap().alliance_alive(1));
    assert!(s.match_state.as_ref().unwrap().result.is_none());
    s.remove(enemy).unwrap();
    tick(&mut s);
    assert_eq!(s.match_state.as_ref().unwrap().result.as_ref().unwrap().winners, [1, 2]);
}
#[test]
fn simultaneous_elimination_is_a_draw_and_teams_change_the_hash() {
    let mut a = game();
    let mut b = game();
    a.configure_match([(1, None), (2, None)]);
    b.configure_match([(1, Some(1)), (2, Some(1))]);
    assert_ne!(a.state_hash(), b.state_hash());
    tick(&mut a);
    assert!(a.match_state.as_ref().unwrap().result.as_ref().unwrap().winners.is_empty());
}
