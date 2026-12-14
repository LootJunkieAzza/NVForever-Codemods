//! A trick's board motion and whether it lands. The board turns relative to the
//! rider: `roll` about its long axis (a flip), `yaw` about its up axis (a shove-it),
//! `pitch` nose up, `lift` toward the rider's feet (a tucked pop). Curves and
//! durations are our own [design].

use crate::gesture::{Side, TrickKind};
use std::f32::consts::{PI, TAU};

/// A flip's full turn takes this long, seconds.
pub const FLIP_SECS: f32 = 0.42;
/// A shove-it's half turn.
pub const SHOVE_SECS: f32 = 0.38;
/// A varial (flip and half turn together).
pub const VARIAL_SECS: f32 = 0.5;
/// An unfinished trick lands if what is left of its turn is under this, radians.
pub const LAND_TOLERANCE: f32 = 0.45;
/// The pop's nose-up peak, radians.
pub const POP_PITCH: f32 = 0.45;
/// Seconds for the pop's pitch to rise and settle.
pub const POP_PITCH_SECS: f32 = 0.32;
/// The pop's tuck: the board's rise toward the feet, game units.
pub const POP_LIFT: f32 = 9.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoardPose {
    pub roll: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub lift: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrickRun {
    pub kind: TrickKind,
    pub nollie: bool,
    /// Seconds since the pop.
    pub t: f32,
}

impl TrickRun {
    pub fn new(kind: TrickKind, nollie: bool) -> Self {
        Self { kind, nollie, t: 0.0 }
    }

    /// Seconds the trick's turn takes (0 for an ollie).
    pub fn duration(&self) -> f32 {
        match self.kind {
            TrickKind::Ollie => 0.0,
            TrickKind::Flip(_) => FLIP_SECS,
            TrickKind::ShoveIt(_) => SHOVE_SECS,
            TrickKind::Varial(_) => VARIAL_SECS,
        }
    }

    /// The whole turn: (roll, yaw) in radians, signed by side.
    pub fn full_turn(&self) -> (f32, f32) {
        let sign = |s: Side| if s == Side::Toe { 1.0 } else { -1.0 };
        match self.kind {
            TrickKind::Ollie => (0.0, 0.0),
            TrickKind::Flip(s) => (TAU * sign(s), 0.0),
            TrickKind::ShoveIt(s) => (0.0, PI * sign(s)),
            TrickKind::Varial(s) => (TAU * sign(s), PI * sign(s)),
        }
    }

    pub fn advance(&mut self, dt: f32) {
        if dt.is_finite() && dt > 0.0 {
            self.t += dt;
        }
    }

    /// 0..1 through the turn, eased (fast out of the pop, slowing into the catch).
    pub fn progress(&self) -> f32 {
        let d = self.duration();
        if d <= 0.0 {
            return 1.0;
        }
        let u = (self.t / d).clamp(0.0, 1.0);
        1.0 - (1.0 - u).powi(2)
    }

    /// The board relative to the rider now.
    pub fn pose(&self) -> BoardPose {
        let (roll, yaw) = self.full_turn();
        let p = self.progress();
        // The pop: nose (or tail, for a nollie) up quickly, then level by the catch.
        let u = (self.t / POP_PITCH_SECS).clamp(0.0, 1.0);
        let bump = (u * PI).sin() * (1.0 - u * 0.3);
        let pitch = POP_PITCH * bump * if self.nollie { -1.0 } else { 1.0 };
        let lift = POP_LIFT * ((self.t / (POP_PITCH_SECS * 1.4)).min(1.0) * PI).sin().max(0.0);
        BoardPose { roll: roll * p, yaw: yaw * p, pitch, lift }
    }

    /// How far (radians) the board still has to turn: what decides a landing.
    pub fn remaining(&self) -> f32 {
        let (roll, yaw) = self.full_turn();
        let left = 1.0 - self.progress();
        (roll.abs() * left).max(yaw.abs() * left)
    }

    pub fn lands(&self) -> bool {
        self.remaining() <= LAND_TOLERANCE
    }

    /// Whether a landing leaves the board turned end for end (a shove-it or varial).
    pub fn reverses_board(&self) -> bool {
        matches!(self.kind, TrickKind::ShoveIt(_) | TrickKind::Varial(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kickflip_turns_once_and_ends_flat() {
        let mut t = TrickRun::new(TrickKind::Flip(Side::Toe), false);
        assert!(!t.lands(), "nothing has turned yet");
        t.advance(FLIP_SECS * 0.5);
        let mid = t.pose();
        assert!(mid.roll > PI, "past half way at half time (eased): {}", mid.roll);
        t.advance(FLIP_SECS);
        let end = t.pose();
        assert!((end.roll - TAU).abs() < 1e-4);
        assert_eq!(end.yaw, 0.0);
        assert!(t.lands());
        assert!(!t.reverses_board());
    }

    #[test]
    fn heel_side_turns_the_other_way_and_shove_its_reverse_the_board() {
        let mut h = TrickRun::new(TrickKind::Flip(Side::Heel), false);
        h.advance(1.0);
        assert!((h.pose().roll + TAU).abs() < 1e-4);
        let mut s = TrickRun::new(TrickKind::ShoveIt(Side::Toe), false);
        s.advance(1.0);
        assert!((s.pose().yaw - PI).abs() < 1e-4);
        assert!(s.reverses_board());
    }

    #[test]
    fn landing_mid_flip_fails_and_near_the_end_lands() {
        let mut t = TrickRun::new(TrickKind::Varial(Side::Toe), false);
        t.advance(VARIAL_SECS * 0.4);
        assert!(!t.lands());
        let mut t = TrickRun::new(TrickKind::Varial(Side::Toe), false);
        t.advance(VARIAL_SECS * 0.85);
        assert!(t.lands(), "remaining {}", t.remaining());
    }

    #[test]
    fn the_pop_pitches_the_nose_up_then_back_and_a_nollie_the_other_way() {
        let mut t = TrickRun::new(TrickKind::Ollie, false);
        assert!(t.lands());
        t.advance(POP_PITCH_SECS * 0.4);
        assert!(t.pose().pitch > 0.3 && t.pose().lift > 0.0);
        let mut n = TrickRun::new(TrickKind::Ollie, true);
        n.advance(POP_PITCH_SECS * 0.4);
        assert!(n.pose().pitch < -0.3);
        t.advance(1.0);
        assert!(t.pose().pitch.abs() < 1e-3 && t.pose().lift == 0.0, "{:?}", t.pose());
    }
}
