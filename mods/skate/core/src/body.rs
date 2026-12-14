//! The rider's body over time: turns each frame of the ride into the pose's input
//! with some life in it. The crouch is a spring (it dips on a landing, by how hard,
//! extends on the pop, winds up while a pop is held, rides lower at speed); each push
//! of the board plays one stroke of the back foot; the head looks into a carve; rough
//! rolling bobs the hips a little [design].

use crate::pose::PoseInput;
use crate::rider::{Event, Frame};
use crate::vec::Vec3;

/// The crouch spring's stiffness and damping (per second², per second).
pub const CROUCH_STIFF: f32 = 160.0;
pub const CROUCH_DAMP: f32 = 17.0;
/// The kick a landing gives the crouch per unit of fall speed, and the pop's.
pub const LAND_KICK: f32 = 0.009;
pub const POP_KICK: f32 = -6.5;
/// How long one push of the back foot takes, seconds (within the ride's push interval).
pub const PUSH_SECS: f32 = 0.5;
/// The riding crouch, standing still and at full speed.
pub const RIDE_CROUCH_SLOW: f32 = 0.3;
pub const RIDE_CROUCH_FAST: f32 = 0.55;
pub const FAST: f32 = 900.0;
/// The arms' spring (stiffer than critical damping allows: they overshoot a little)
/// and the kicks the pop and the landing give them.
pub const ARMS_STIFF: f32 = 90.0;
pub const ARMS_DAMP: f32 = 11.0;
pub const ARMS_POP_KICK: f32 = 5.0;
pub const ARMS_LAND_KICK: f32 = 3.0;
/// The upper body's bend: standing, and added by a full crouch.
pub const TORSO_STAND: f32 = 0.22;
pub const TORSO_CROUCH: f32 = 0.5;
/// The upper body leans into each kick of a push (radians at its middle).
pub const PUSH_BEND: f32 = 0.35;
/// The push stance: held this long after the last push, and whenever slower than
/// `SQUARE_SLOW` (starting off); how fast the body turns to it and back, per second.
pub const SQUARE_HOLD: f32 = 0.6;
pub const SQUARE_SLOW: f32 = 60.0;
pub const SQUARE_IN: f32 = 6.0;
pub const SQUARE_OUT: f32 = 3.5;
pub const SQUARE_AIR: f32 = 14.0;
/// The air tuck: the knees come up toward the chest, lifting the board with the feet
/// by up to this much (units); fully in while rising, letting out as the fall speeds up
/// (out at this fall speed, units/s) so the legs reach for the ground; how fast it moves.
pub const TUCK_LIFT: f32 = 20.0;
pub const TUCK_FALL: f32 = 320.0;
pub const TUCK_RATE: f32 = 12.0;
/// Getting on (the front foot steps up onto the deck) and off, seconds.
pub const MOUNT_SECS: f32 = 0.45;
pub const DISMOUNT_SECS: f32 = 0.4;
/// A bail: the body goes down this fast, and gets up over the bail's last this-many
/// seconds (then steps back on).
pub const FALL_SECS: f32 = 0.25;
pub const GETUP_SECS: f32 = 0.6;

#[derive(Clone, Debug, Default)]
pub struct Body {
    crouch: f32,
    crouch_v: f32,
    push: Option<f32>,
    look: f32,
    roll_phase: f32,
    arms: f32,
    arms_v: f32,
    head_down: f32,
    square: f32,
    /// 0 off the board (the calm stance) .. 1 on it.
    on: f32,
    fallen: f32,
    tuck: f32,
    /// Seconds since the last push.
    since_push: f32,
    started: bool,
}

impl Body {
    /// The pose input for this frame. `winding`: a pop is being held (the keyboard's
    /// Space down). `airborne` from the rider's state.
    pub fn step(&mut self, dt: f32, f: &Frame, airborne: bool, winding: bool, fall_speed: f32) -> PoseInput {
        self.step_with(dt, f, airborne, winding, fall_speed, Moment::Riding)
    }

    /// Stepped off the board all the way: the game's own animation can have the body.
    pub fn off(&self) -> bool {
        self.on <= 0.0 && self.fallen <= 0.0
    }

    /// How far on the board the body is (0 .. 1): the board is under the feet at 1.
    pub fn on(&self) -> f32 {
        self.on
    }

    /// As [`Body::step`], also getting off and falling.
    pub fn step_with(&mut self, dt: f32, f: &Frame, airborne: bool, winding: bool, fall_speed: f32, moment: Moment) -> PoseInput {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        match moment {
            Moment::Riding => {
                self.on = (self.on + dt / MOUNT_SECS).min(1.0);
                self.fallen = (self.fallen - dt / GETUP_SECS).max(0.0);
            }
            Moment::Leaving => {
                self.on = (self.on - dt / DISMOUNT_SECS).max(0.0);
                self.since_push = 0.0;
            }
            Moment::Bailed { left } => {
                // Down fast; up again over the bail's last moments, standing, then on.
                self.on = (self.on - dt / FALL_SECS).max(0.0);
                self.fallen = if left > GETUP_SECS {
                    (self.fallen + dt / FALL_SECS).min(1.0)
                } else {
                    self.fallen.min((left / GETUP_SECS).max(0.0))
                };
                self.push = None;
                self.since_push = 0.0;
            }
        }
        for e in &f.events {
            match e {
                Event::Push => {
                    self.push = Some(0.0);
                    self.since_push = 0.0;
                }
                Event::Pop(_) => {
                    self.crouch_v += POP_KICK;
                    self.arms_v += ARMS_POP_KICK;
                    self.push = None;
                }
                Event::Landed { .. } => {
                    self.crouch_v += LAND_KICK * fall_speed.max(200.0);
                    self.arms_v -= ARMS_LAND_KICK * (fall_speed.max(200.0) / 400.0);
                }
                _ => {}
            }
        }
        let speed = if f.speed.is_finite() { f.speed.max(0.0) } else { 0.0 };
        let ride = RIDE_CROUCH_SLOW + (RIDE_CROUCH_FAST - RIDE_CROUCH_SLOW) * (speed / FAST).min(1.0);
        let wind = if winding && !airborne { 0.85 } else { 0.0 };
        let target = f.crouch.max(ride).max(wind);
        self.crouch_v += (CROUCH_STIFF * (target - self.crouch) - CROUCH_DAMP * self.crouch_v) * dt;
        self.crouch = (self.crouch + self.crouch_v * dt).clamp(-0.4, 1.2);
        if !self.crouch.is_finite() || !self.crouch_v.is_finite() {
            self.crouch = target;
            self.crouch_v = 0.0;
        }

        let push = match self.push.as_mut() {
            Some(t) if !airborne => {
                *t += dt / PUSH_SECS;
                if *t >= 1.0 {
                    self.push = None;
                    0.0
                } else {
                    *t
                }
            }
            _ => {
                self.push = None;
                0.0
            }
        };

        // Facing down the board to start off and while pushing; side-on to ride, to set
        // up a pop and in the air.
        self.since_push += dt;
        let pushing = self.since_push < SQUARE_HOLD || speed < SQUARE_SLOW;
        let square_target = if pushing && !airborne && !winding && f.crouch < 0.5 { 1.0 } else { 0.0 };
        if !self.started {
            // Getting on: one foot on the board, the other on the ground, as you start.
            self.started = true;
            self.square = square_target;
        }
        // Popped while squared up: the body whips round side-on in the air.
        let rate = if square_target > self.square { SQUARE_IN } else if airborne { SQUARE_AIR } else { SQUARE_OUT };
        self.square += (square_target - self.square) * (rate * dt).min(1.0);

        let look_target = (f.lean * 1.1).clamp(-0.5, 0.5);
        self.look += (look_target - self.look) * (4.0 * dt).min(1.0);

        // Arms: up for balance in the air and in leans, calmer rolling straight.
        let arms_target = if airborne { 0.95 } else { 0.3 + (f.lean.abs() * 1.6).min(0.5) + 0.25 * self.crouch.max(0.0) };
        self.arms_v += (ARMS_STIFF * (arms_target - self.arms) - ARMS_DAMP * self.arms_v) * dt;
        self.arms = (self.arms + self.arms_v * dt).clamp(-0.2, 1.4);
        if !self.arms.is_finite() || !self.arms_v.is_finite() {
            self.arms = arms_target;
            self.arms_v = 0.0;
        }
        // The tuck: knees up while rising, legs out to meet the ground as it nears.
        let tuck_target = if airborne { (1.0 - fall_speed.max(0.0) / TUCK_FALL).clamp(0.0, 1.0) } else { 0.0 };
        self.tuck = if airborne { self.tuck + (tuck_target - self.tuck) * (TUCK_RATE * dt).min(1.0) } else { 0.0 };
        let mut board = f.board;
        board.lift = (board.lift + TUCK_LIFT * self.tuck).min(30.0);

        // Head: watches the board in the air, the way ahead on the ground.
        let head_target = if airborne { 0.45 } else { 0.12 + 0.2 * self.crouch.max(0.0) };
        self.head_down += (head_target - self.head_down) * (6.0 * dt).min(1.0);

        // Small, fast bumps from the wheels, more at speed.
        self.roll_phase = (self.roll_phase + dt * (8.0 + speed * 0.02)) % std::f32::consts::TAU;
        let rough = if airborne { 0.0 } else { (speed / FAST).min(1.0) * 0.6 };
        let bump = self.roll_phase.sin() * rough;
        // Taller than the base pose when the spring overshoots past standing.
        let extend = self.crouch.min(0.0) * 14.0;

        PoseInput {
            crouch: self.crouch.clamp(0.0, 1.0),
            lean: f.lean,
            board,
            normal: if airborne { Vec3::UP } else { f.normal },
            airborne,
            regular: true,
            push,
            look: self.look,
            bob: bump + extend,
            deck_at: Vec3::ZERO,
            torso: TORSO_STAND + TORSO_CROUCH * self.crouch.clamp(0.0, 1.2) + PUSH_BEND * (std::f32::consts::PI * push).sin(),
            arms: self.arms,
            // The arms swing against the pushing leg, and into a carve.
            arm_swing: if push > 0.0 { (std::f32::consts::TAU * push).sin() * 0.55 } else { 0.0 } + f.lean * 0.6,
            head_down: self.head_down,
            // The shoulders turn against the board's spin.
            twist: -f.board.yaw.sin() * 0.25,
            square: self.square,
            blend: self.on,
            fallen: self.fallen,
        }
    }
}

/// Where the rider is, for the body's transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moment {
    Riding,
    /// Stepping off (the board stays where it is).
    Leaving,
    /// Bailed, with this many seconds left before getting back on.
    Bailed { left: f32 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trick::BoardPose;

    fn frame(events: Vec<Event>, speed: f32) -> Frame {
        Frame {
            displacement: Vec3::ZERO,
            facing: 0.0,
            board: BoardPose::default(),
            crouch: 0.0,
            lean: 0.0,
            normal: Vec3::UP,
            speed,
            events,
        }
    }

    #[test]
    fn a_hard_landing_dips_deeper_and_settles_back() {
        let dip = |fall: f32| {
            let mut b = Body::default();
            for _ in 0..120 {
                b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0);
            }
            let calm = b.crouch;
            b.step(1.0 / 60.0, &frame(vec![Event::Landed { trick: crate::gesture::TrickKind::Ollie, nollie: false, air_time: 0.5 }], 300.0), false, false, fall);
            let mut deepest = calm;
            for _ in 0..60 {
                deepest = deepest.max(b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0).crouch);
            }
            for _ in 0..120 {
                b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0);
            }
            (deepest - calm, (b.crouch - calm).abs())
        };
        let (soft, settled) = dip(300.0);
        let (hard, _) = dip(900.0);
        assert!(soft > 0.05 && hard > soft * 1.5, "soft {soft} hard {hard}");
        assert!(settled < 0.01);
    }

    #[test]
    fn a_push_plays_one_stroke_and_ends() {
        let mut b = Body::default();
        let first = b.step(1.0 / 60.0, &frame(vec![Event::Push], 200.0), false, false, 0.0);
        assert!(first.push > 0.0 && first.push < 0.1);
        let mut last = first.push;
        let mut ended = false;
        for _ in 0..40 {
            let p = b.step(1.0 / 60.0, &frame(vec![], 200.0), false, false, 0.0).push;
            if p == 0.0 {
                ended = true;
                break;
            }
            assert!(p > last);
            last = p;
        }
        assert!(ended && last > 0.9);
    }

    #[test]
    fn the_pop_throws_the_arms_up_and_the_torso_follows_the_crouch() {
        let mut b = Body::default();
        let mut calm = PoseInput::default();
        for _ in 0..120 {
            calm = b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0);
        }
        let pop = Event::Pop(crate::gesture::Pop { kind: crate::gesture::TrickKind::Ollie, nollie: false, charge: 1.0 });
        let mut high: f32 = 0.0;
        b.step(1.0 / 60.0, &frame(vec![pop], 300.0), true, false, 0.0);
        for _ in 0..20 {
            high = high.max(b.step(1.0 / 60.0, &frame(vec![], 300.0), true, false, 0.0).arms);
        }
        assert!(high > calm.arms + 0.4, "{high} vs {}", calm.arms);
        let wound = (0..30).map(|_| b.step(1.0 / 60.0, &frame(vec![], 0.0), false, true, 0.0)).last().unwrap();
        assert!(wound.torso > calm.torso + 0.2);
    }

    #[test]
    fn the_rider_starts_off_facing_forward_and_turns_side_on_once_rolling() {
        let mut b = Body::default();
        let first = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, false, 0.0);
        assert!(first.square > 0.99, "on the board standing: {}", first.square);
        // Pushing up to speed: still square.
        let mut sq = 0.0;
        for i in 0..90 {
            let ev = if i % 33 == 0 { vec![Event::Push] } else { vec![] };
            sq = b.step(1.0 / 60.0, &frame(ev, 250.0), false, false, 0.0).square;
        }
        assert!(sq > 0.9, "pushing: {sq}");
        // Rolling with no push: side-on within a second.
        for _ in 0..60 {
            sq = b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0).square;
        }
        assert!(sq < 0.1, "rolling: {sq}");
        // Holding the pop squares nothing up, even slow.
        for _ in 0..30 {
            sq = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, true, 0.0).square;
        }
        assert!(sq < 0.1, "winding a pop: {sq}");
        // A pop straight out of a push: side-on within a tenth of a second in the air.
        let mut b = Body::default();
        b.step(1.0 / 60.0, &frame(vec![Event::Push], 250.0), false, false, 0.0);
        for _ in 0..6 {
            sq = b.step(1.0 / 60.0, &frame(vec![], 250.0), true, false, 0.0).square;
        }
        assert!(sq < 0.3, "in the air: {sq}");
    }

    #[test]
    fn getting_on_takes_a_moment_and_a_bail_goes_down_then_gets_up_and_steps_on() {
        let mut b = Body::default();
        let first = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, false, 0.0);
        assert!(first.blend < 0.1, "{}", first.blend);
        let mut p = first;
        for _ in 0..30 {
            p = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, false, 0.0);
        }
        assert!(p.blend >= 1.0 && p.fallen == 0.0);
        // A bail of 1.6 s: down within a quarter second, up by its end.
        let mut left = 1.6_f32;
        let mut lowest = 1.0_f32;
        let mut most = 0.0_f32;
        while left > 0.0 {
            p = b.step_with(1.0 / 60.0, &frame(vec![], 0.0), false, false, 0.0, Moment::Bailed { left });
            if left < 1.3 {
                lowest = lowest.min(p.blend);
            }
            most = most.max(p.fallen);
            left -= 1.0 / 60.0;
        }
        assert!(most >= 1.0 && lowest == 0.0 && p.fallen < 0.05, "{most} {lowest} {}", p.fallen);
        // Back on: steps on again.
        for _ in 0..30 {
            p = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, false, 0.0);
        }
        assert!(p.blend >= 1.0 && p.fallen == 0.0);
        // Getting off: square, then off within the dismount time.
        let mut n = 0;
        while !b.off() {
            p = b.step_with(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0, Moment::Leaving);
            n += 1;
            assert!(n < 40);
        }
        assert!(p.square > 0.5, "{}", p.square);
    }

    #[test]
    fn in_the_air_the_knees_come_up_and_let_out_to_meet_the_ground() {
        let mut b = Body::default();
        let mut p = b.step(1.0 / 60.0, &frame(vec![], 300.0), true, false, -300.0);
        for _ in 0..20 {
            p = b.step(1.0 / 60.0, &frame(vec![], 300.0), true, false, -200.0);
        }
        assert!(p.board.lift > TUCK_LIFT * 0.9, "rising: {}", p.board.lift);
        for _ in 0..20 {
            p = b.step(1.0 / 60.0, &frame(vec![], 300.0), true, false, 330.0);
        }
        assert!(p.board.lift < 2.0, "about to land: {}", p.board.lift);
        p = b.step(1.0 / 60.0, &frame(vec![], 300.0), false, false, 0.0);
        assert_eq!(p.board.lift, 0.0);
    }

    #[test]
    fn holding_the_pop_winds_the_rider_down() {
        let mut b = Body::default();
        let mut c = 0.0;
        for _ in 0..30 {
            c = b.step(1.0 / 60.0, &frame(vec![], 0.0), false, true, 0.0).crouch;
        }
        assert!(c > 0.7, "{c}");
    }
}
