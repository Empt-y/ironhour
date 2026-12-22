//! Movement subset of AIStateMachine/AIStates.cpp. Original numeric state IDs;
//! successful/failed actions return to idle, user orders interrupt old actions.
//! Combat, guard, transports, mood and temporary AI overrides remain pending.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum AiState {
    #[default]
    Idle = 0,
    MoveTo = 1,
    FollowPath = 6,
    /// `AI_ATTACK_POSITION`.
    AttackPosition = 9,
    /// `AI_ATTACK_OBJECT`.
    AttackObject = 10,
    /// `AI_DEAD`.
    Dead = 13,
    /// `AI_DOCK`.
    Dock = 14,
    /// `AI_ENTER`.
    Enter = 15,
    /// `AI_GUARD`.
    Guard = 16,
    FaceObject = 33,
    FacePosition = 34,
    /// `AI_RAPPEL_INTO`: down a helicopter's rope (`chinook`).
    Rappel = 35,
    /// `AI_EXIT`.
    Exit = 37,
    /// One of an aircraft's own states (`jets::JetState`).
    Jet = 1000,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[default]
    None,
    Success,
    Failure,
    Interrupted,
}
#[derive(Clone, Debug, Default)]
pub struct AiMachine {
    pub state: AiState,
    pub entered_frame: u32,
    pub transitions: u32,
    pub outcome: Outcome,
    pub completed_orders: u32,
    pub failed_orders: u32,
    pub interrupted_orders: u32,
    pub remaining: VecDeque<[f32; 2]>,
    pub face_position: Option<[f32; 2]>,
    pub face_object: Option<u32>,
    /// Active move-out-of-the-way temporary state.
    pub move_out: Option<MoveOutOfWay>,
    /// `m_moveOutOfWay1`, `m_moveOutOfWay2`: the units most recently made way for.
    pub move_out_of_way: [Option<u32>; 2],
    /// `AIFollowPathState::m_retryCount` (10 per order, shared by its legs).
    pub retries: u32,
    /// `m_isAiDead` (`markAsDead`).
    pub dead: bool,
    /// The attack state's sub-machine (`attack`).
    pub attack: Option<crate::attack::AttackMachine>,
    /// `m_lastCommandSource == CMD_FROM_AI`.
    pub cmd_from_ai: bool,
    /// `m_attitude` of a computer player's unit, from its team: -2 (asleep) to 2
    /// (aggressive). Hashed with the teams.
    pub attitude: i32,
    /// `AIIdleState` and the mood-check timer (`targeting`).
    pub idle: crate::targeting::IdleState,
    /// The guard machine (`guard`).
    pub guard: Option<crate::guard::GuardMachine>,
    /// `m_ignoreObstacleID`: the factory a produced unit is leaving.
    pub ignore_obstacle: Option<u32>,
    /// The `AI_DOCK` sub-machine (`supply`).
    pub dock: Option<crate::supply::DockMachine>,
    /// A dock machine left by a new order or the end of one, still to be halted.
    pub halted_dock: Option<crate::supply::DockMachine>,
    /// The container being entered (`AI_ENTER`) or left (`AI_EXIT`).
    pub enter: Option<u32>,
    /// `m_pathGoalPosition` while entering a helicopter, which may have moved.
    pub enter_goal: Option<[f32; 2]>,
    /// `AIRappelState` (`chinook`).
    pub rappel: Option<crate::chinook::Rappel>,
}
impl AiMachine {
    pub fn begin(&mut self, state: AiState, frame: u32) {
        self.move_out = None;
        self.move_out_of_way = [None; 2];
        if self.state != AiState::Idle {
            self.interrupted_orders += 1;
        }
        self.remaining.clear();
        self.face_position = None;
        self.face_object = None;
        self.retries = if state == AiState::FollowPath { 10 } else { 0 };
        self.attack = None;
        self.guard = None;
        self.ignore_obstacle = None;
        self.enter = None;
        self.enter_goal = None;
        self.rappel = None;
        if let Some(d) = self.dock.take() {
            self.halted_dock = Some(d);
        }
        self.state = state;
        self.entered_frame = frame;
        self.transitions += 1;
        self.outcome = Outcome::None;
    }
    pub fn finish(&mut self, outcome: Outcome, frame: u32) {
        match outcome {
            Outcome::Success => self.completed_orders += 1,
            Outcome::Failure => self.failed_orders += 1,
            Outcome::Interrupted => {
                if self.state != AiState::Idle {
                    self.interrupted_orders += 1;
                }
            }
            Outcome::None => {}
        }
        if self.state != AiState::Idle {
            self.transitions += 1;
            self.entered_frame = frame;
        }
        self.state = AiState::Idle;
        self.outcome = outcome;
        self.move_out = None;
        self.move_out_of_way = [None; 2];
        self.remaining.clear();
        self.face_position = None;
        self.face_object = None;
        self.attack = None;
        self.enter_goal = None;
        self.rappel = None;
        if let Some(d) = self.dock.take() {
            self.halted_dock = Some(d);
        }
    }
    pub fn active(&self) -> bool {
        self.state != AiState::Idle || self.move_out.is_some()
    }
}

/// `AI_MOVE_OUT_OF_THE_WAY` as a temporary state (`StateMachine::setTemporaryState`):
/// the unit follows a short path off another unit's route for up to ten seconds,
/// then resumes its previous order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoveOutOfWay {
    /// The frame the temporary state expires.
    pub until: u32,
    /// The target of the interrupted order, if it was moving.
    pub resume_target: Option<[f32; 2]>,
}
