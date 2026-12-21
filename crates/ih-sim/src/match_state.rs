//! Skirmish VICTORY_NOBUILDINGS from GameLogic::startNewGame / VictoryConditions.
use crate::{Simulation, state_hash::StateHash, weapons::Relationship};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct Contender {
    pub team: Option<u8>,
    pub defeated: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Result {
    pub frame: u32,
    pub winners: Vec<u32>,
}
#[derive(Clone, Debug, Default)]
pub struct MatchState {
    pub players: BTreeMap<u32, Contender>,
    pub result: Option<Result>,
}
impl MatchState {
    pub fn alliance(&self, player: u32) -> (bool, u32) {
        self.players.get(&player).and_then(|p| p.team).map_or((false, player), |t| (true, t as u32))
    }
    pub fn alliance_alive(&self, player: u32) -> bool {
        self.players.iter().any(|(id, p)| !p.defeated && self.alliance(*id) == self.alliance(player))
    }
    pub fn relationship(&self, a: u32, b: u32) -> Relationship {
        if a == b {
            Relationship::Allies
        } else if !self.players.contains_key(&a) || !self.players.contains_key(&b) {
            Relationship::Neutral
        } else if self.alliance(a) == self.alliance(b) {
            Relationship::Allies
        } else {
            Relationship::Enemies
        }
    }
    pub(crate) fn hash(&self, h: &mut StateHash) {
        h.u64(self.players.len() as u64);
        for (player, p) in &self.players {
            h.u32(*player);
            h.u32(p.team.map_or(u32::MAX, u32::from));
            h.u32(p.defeated as u32);
        }
        if let Some(r) = &self.result {
            h.u32(1);
            h.u32(r.frame);
            h.u64(r.winners.len() as u64);
            for p in &r.winners {
                h.u32(*p);
            }
        } else {
            h.u32(0);
        }
    }
}
impl Simulation {
    pub fn configure_match(&mut self, players: impl IntoIterator<Item = (u32, Option<u8>)>) {
        self.match_state = Some(MatchState {
            players: players.into_iter().map(|(id, team)| (id, Contender { team, defeated: false })).collect(),
            result: None,
        });
    }
    pub(crate) fn update_match(&mut self) {
        if self.frame < 2 {
            return;
        }
        let Some(mut state) = self.match_state.take() else { return };
        if state.result.is_none() {
            for (player, status) in &mut state.players {
                if !status.defeated {
                    status.defeated = !self.objects.values().any(|o| {
                        o.owner == *player && !o.dead && {
                            let t = &self.templates.objects[&o.template];
                            t.has_kind("STRUCTURE") && t.has_kind("MP_COUNT_FOR_VICTORY")
                        }
                    });
                }
            }
            let alliances: BTreeSet<_> =
                state.players.iter().filter(|(_, p)| !p.defeated).map(|(p, _)| state.alliance(*p)).collect();
            if alliances.len() <= 1 && state.players.len() > 1 {
                let winners =
                    state.players.keys().filter(|p| alliances.contains(&state.alliance(**p))).copied().collect();
                state.result = Some(Result { frame: self.frame, winners });
            }
        }
        self.match_state = Some(state);
    }
}
