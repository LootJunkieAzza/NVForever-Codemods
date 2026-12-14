//! The rider: riding, trick input and tricks together, one call a frame. The engine
//! adapter feeds it controls and the ground and gets back the move, the facing, the
//! board's pose and what happened (for sounds, the camera and the body) [design].

use crate::gesture::{GestureEvent, GestureReader, Pop, TrickKind};
use crate::ride::{Ground, Ride, RideControls, RideEvent, RideOut};
use crate::trick::{BoardPose, TrickRun};
use crate::vec::{angle_diff, Vec3};

/// Landing with the path this far off the body's facing bails, radians.
pub const LAND_SLIP_LIMIT: f32 = 0.7;
/// Landing faster than this straight down bails, units/s (about a 4.5 m drop).
pub const LAND_DROP_LIMIT: f32 = 1300.0;
/// Seconds a bail lasts before the rider can get back on.
pub const BAIL_SECS: f32 = 1.6;
/// How fast the crouch follows the set, per second.
pub const CROUCH_RATE: f32 = 9.0;
/// How fast the lean follows the carve, per second.
pub const LEAN_RATE: f32 = 6.0;
/// The most lean into a carve, radians.
pub const MAX_LEAN: f32 = 0.5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    pub ride: RideControls,
    /// The right stick's readings since the last frame (oldest first) and where it
    /// rests now; see `pad-input.stick-samples`.
    pub stick_samples: Vec<[f32; 2]>,
    pub stick_now: [f32; 2],
    /// A trick asked for without the stick (keyboard): popped at once at full charge.
    pub key_trick: Option<TrickKind>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BailReason {
    /// The board had not finished turning.
    Unfinished,
    /// Landed sideways to the path.
    Sideways,
    /// Dropped too far.
    Drop,
    /// Hit something hard.
    Slam,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Push,
    Crouch,
    Pop(Pop),
    Landed { trick: TrickKind, nollie: bool, air_time: f32 },
    Bail(BailReason),
    /// The bail is over: the rider may stand back up on the board.
    Recovered,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Rolling,
    Air,
    Bailed { left: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub displacement: Vec3,
    pub facing: f32,
    /// The board relative to the rider (trick turn, pop pitch and tuck); a reversed
    /// board (after a shove-it) adds a half turn of yaw.
    pub board: BoardPose,
    /// 0 standing tall .. 1 fully crouched.
    pub crouch: f32,
    /// Lean into the carve, radians, positive to the right: the lean that balances
    /// the turn (tan = speed × turn rate / g), smoothed.
    pub lean: f32,
    /// The ground's normal under the board (up in the air).
    pub normal: Vec3,
    pub speed: f32,
    pub events: Vec<Event>,
}

#[derive(Clone, Debug)]
pub struct Rider {
    pub ride: Ride,
    pub gesture: GestureReader,
    pub state: State,
    trick: Option<TrickRun>,
    crouch: f32,
    lean: f32,
    /// The board is turned end for end under the rider (after a shove-it).
    pub board_reversed: bool,
    gesture_events: Vec<GestureEvent>,
    ride_events: Vec<RideEvent>,
}

impl Rider {
    pub fn new(heading: f32, velocity: Vec3, regular: bool) -> Self {
        Self {
            ride: Ride::new(heading, velocity),
            gesture: GestureReader::new(regular),
            state: State::Rolling,
            trick: None,
            crouch: 0.0,
            lean: 0.0,
            board_reversed: false,
            gesture_events: Vec::new(),
            ride_events: Vec::new(),
        }
    }

    pub fn step(&mut self, dt: f32, c: &Controls, ground: Ground) -> Frame {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let mut events = Vec::new();
        self.ride_events.clear();
        self.gesture_events.clear();

        if let State::Bailed { left } = self.state {
            let left = left - dt;
            // Sliding out on the ground: no control, braking hard.
            let out = self.ride.step(dt, RideControls { brake: true, ..Default::default() }, ground, &mut self.ride_events);
            self.state = if left <= 0.0 {
                events.push(Event::Recovered);
                State::Rolling
            } else {
                State::Bailed { left }
            };
            self.crouch = (self.crouch - dt * CROUCH_RATE).max(0.0);
            return self.frame(out, BoardPose::default(), events);
        }

        // Trick input only from the ground.
        if self.state == State::Rolling {
            self.gesture.frame(&c.stick_samples, c.stick_now, dt, &mut self.gesture_events);
            let mut pop = None;
            for e in &self.gesture_events {
                match *e {
                    GestureEvent::Crouch { .. } => events.push(Event::Crouch),
                    GestureEvent::Uncrouch => {}
                    GestureEvent::Pop(p) => pop = Some(p),
                }
            }
            if pop.is_none() {
                if let Some(kind) = c.key_trick {
                    pop = Some(Pop { kind, nollie: false, charge: 1.0 });
                }
            }
            if let Some(p) = pop {
                self.ride.pop(p.charge, &mut self.ride_events);
                self.trick = Some(TrickRun::new(p.kind, p.nollie));
                events.push(Event::Pop(p));
            }
        }

        let target = if self.gesture.crouched() { 1.0 } else if self.state == State::Air { 0.55 } else { 0.0 };
        self.crouch += (target - self.crouch) * (CROUCH_RATE * dt).min(1.0);

        let was_airborne = self.ride.airborne;
        let air_time = self.ride.air_time;
        let fall_speed = -self.ride.velocity.z;
        let heading_before = self.ride.heading;
        let out = self.ride.step(dt, c.ride, ground, &mut self.ride_events);
        let lean_target = if self.ride.airborne || dt <= 0.0 {
            0.0
        } else {
            let turn_rate = angle_diff(self.ride.heading, heading_before) / dt;
            (self.ride.speed() * turn_rate / crate::ride::GRAVITY).atan().clamp(-MAX_LEAN, MAX_LEAN)
        };
        self.lean += (lean_target - self.lean) * (LEAN_RATE * dt).min(1.0);
        if let Some(t) = self.trick.as_mut() {
            t.advance(dt);
        }
        let ride_events = std::mem::take(&mut self.ride_events);
        for e in &ride_events {
            match e {
                RideEvent::Push => events.push(Event::Push),
                RideEvent::LeftGround => self.state = State::Air,
                RideEvent::Landed if was_airborne => {
                    self.state = State::Rolling;
                    self.land(fall_speed, air_time, &mut events);
                }
                _ => {}
            }
        }
        self.ride_events = ride_events;
        let pose = self.trick.map(|t| t.pose()).unwrap_or_default();
        self.frame(out, pose, events)
    }

    fn land(&mut self, fall_speed: f32, air_time: f32, events: &mut Vec<Event>) {
        let trick = self.trick.take().unwrap_or(TrickRun::new(TrickKind::Ollie, false));
        let slip = {
            let v = self.ride.velocity.horizontal();
            if v.length() < 60.0 {
                0.0
            } else {
                let d = angle_diff(v.heading(), self.ride.heading).abs();
                // Rolling backwards (fakie) is still lined up.
                d.min(std::f32::consts::PI - d)
            }
        };
        let reason = if !trick.lands() {
            Some(BailReason::Unfinished)
        } else if slip > LAND_SLIP_LIMIT {
            Some(BailReason::Sideways)
        } else if fall_speed > LAND_DROP_LIMIT {
            Some(BailReason::Drop)
        } else {
            None
        };
        match reason {
            Some(r) => self.bail(r, events),
            None => {
                if trick.reverses_board() {
                    self.board_reversed = !self.board_reversed;
                }
                events.push(Event::Landed { trick: trick.kind, nollie: trick.nollie, air_time });
            }
        }
    }

    pub fn bail(&mut self, reason: BailReason, events: &mut Vec<Event>) {
        self.trick = None;
        self.state = State::Bailed { left: BAIL_SECS };
        events.push(Event::Bail(reason));
    }

    /// After the engine moved the capsule (see [`Ride::after_move`]); returns what
    /// happened (a slam bails).
    pub fn after_move(&mut self, wanted: Vec3, actual: Vec3, dt: f32) -> Vec<Event> {
        let mut ride_events = Vec::new();
        self.ride.after_move(wanted, actual, dt, &mut ride_events);
        let mut events = Vec::new();
        if ride_events.contains(&RideEvent::Slam) && !matches!(self.state, State::Bailed { .. }) {
            self.bail(BailReason::Slam, &mut events);
        }
        events
    }

    fn frame(&self, out: RideOut, mut board: BoardPose, events: Vec<Event>) -> Frame {
        if self.board_reversed {
            board.yaw += std::f32::consts::PI;
        }
        Frame {
            displacement: out.displacement,
            facing: out.facing,
            board,
            crouch: self.crouch,
            lean: self.lean,
            normal: self.ride.normal,
            speed: self.ride.speed(),
            events,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gesture::Side;

    const DT: f32 = 1.0 / 60.0;
    const AIR: Ground = Ground { grounded: false, normal: Vec3::UP };

    /// Fly a popped rider with a flat floor at the start height; returns the events.
    fn fly(r: &mut Rider, controls: &Controls) -> Vec<Event> {
        let mut all = Vec::new();
        let first = r.step(DT, controls, Ground::default());
        all.extend(first.events);
        let mut z = first.displacement.z;
        for _ in 0..240 {
            let g = if z <= 0.0 { Ground::default() } else { AIR };
            let f = r.step(DT, &Controls::default(), g);
            z += f.displacement.z;
            all.extend(f.events);
            if r.state != State::Air && z <= 0.0 {
                break;
            }
        }
        all
    }

    #[test]
    fn a_kickflip_from_the_stick_pops_turns_and_lands_clean() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 350.0, 0.0), true);
        let c = Controls {
            stick_samples: vec![[0.0, -1.0], [0.0, -1.0], [-0.3, 0.2], [-0.7, 0.75]],
            ..Default::default()
        };
        let ev = fly(&mut r, &c);
        assert!(ev.iter().any(|e| matches!(e, Event::Pop(p) if p.kind == TrickKind::Flip(Side::Toe))), "{ev:?}");
        assert!(
            ev.iter().any(|e| matches!(e, Event::Landed { trick: TrickKind::Flip(Side::Toe), .. })),
            "{ev:?}"
        );
        assert_eq!(r.state, State::Rolling);
    }

    #[test]
    fn a_varial_off_a_tiny_hop_is_unfinished_and_bails() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 350.0, 0.0), true);
        // A barely charged pop: a short hop with too little time to turn.
        r.ride.pop(0.0, &mut Vec::new());
        r.trick = Some(TrickRun::new(TrickKind::Varial(Side::Toe), false));
        let ev = fly(&mut r, &Controls::default());
        assert!(ev.contains(&Event::Bail(BailReason::Unfinished)), "{ev:?}");
        assert!(matches!(r.state, State::Bailed { .. }));
        // It wears off.
        let mut recovered = false;
        for _ in 0..200 {
            recovered |= r.step(DT, &Controls::default(), Ground::default()).events.contains(&Event::Recovered);
        }
        assert!(recovered);
        assert_eq!(r.state, State::Rolling);
    }

    #[test]
    fn a_shove_it_reverses_the_board_under_the_rider() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 350.0, 0.0), true);
        let c = Controls { key_trick: Some(TrickKind::ShoveIt(Side::Heel)), ..Default::default() };
        let ev = fly(&mut r, &c);
        assert!(ev.iter().any(|e| matches!(e, Event::Landed { .. })), "{ev:?}");
        assert!(r.board_reversed);
        let f = r.step(DT, &Controls::default(), Ground::default());
        assert!((f.board.yaw - std::f32::consts::PI).abs() < 1e-4);
    }

    #[test]
    fn landing_sideways_bails() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 350.0, 0.0), true);
        r.ride.pop(1.0, &mut Vec::new());
        r.trick = Some(TrickRun::new(TrickKind::Ollie, false));
        r.step(DT, &Controls::default(), Ground::default());
        // Turn the body 90° in the air (as if spun), then land.
        r.ride.heading = std::f32::consts::FRAC_PI_2;
        let ev = fly(&mut r, &Controls::default());
        assert!(ev.contains(&Event::Bail(BailReason::Sideways)), "{ev:?}");
    }

    #[test]
    fn carving_right_leans_right_and_straight_rolling_does_not() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 500.0, 0.0), true);
        let right = Controls { ride: RideControls { steer: 1.0, ..Default::default() }, ..Default::default() };
        let mut f = r.step(DT, &right, Ground::default());
        for _ in 0..60 {
            f = r.step(DT, &right, Ground::default());
        }
        assert!(f.lean > 0.15 && f.lean <= MAX_LEAN, "{}", f.lean);
        for _ in 0..120 {
            f = r.step(DT, &Controls::default(), Ground::default());
        }
        assert!(f.lean.abs() < 0.01, "{}", f.lean);
    }

    #[test]
    fn crouch_follows_the_set_and_a_wall_slams() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 700.0, 0.0), true);
        let set = Controls { stick_samples: vec![[0.0, -1.0]], stick_now: [0.0, -1.0], ..Default::default() };
        let mut f = r.step(DT, &set, Ground::default());
        assert!(f.events.contains(&Event::Crouch));
        for _ in 0..30 {
            f = r.step(DT, &Controls { stick_now: [0.0, -1.0], ..Default::default() }, Ground::default());
        }
        assert!(f.crouch > 0.9, "{}", f.crouch);
        let ev = r.after_move(f.displacement, Vec3::ZERO, DT);
        assert_eq!(ev, [Event::Bail(BailReason::Slam)]);
    }
}
