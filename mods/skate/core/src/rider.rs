//! The rider: riding, trick input and tricks together, one call a frame. The engine
//! adapter feeds it controls and the ground and gets back the move, the facing, the
//! board's pose and what happened (for sounds, the camera and the body) [design].

use crate::gesture::{GestureEvent, GestureReader, Pop, TrickKind};
use crate::grind::{self, Grind, GrindEnd, GrindKind, World};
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
/// Seconds after a grind before the board can lock onto a line again.
pub const REGRIND_SECS: f32 = 0.35;
/// The crouch held through a grind.
pub const GRIND_CROUCH: f32 = 0.5;
/// How much of the balance shows as lean, radians at full.
pub const GRIND_LEAN: f32 = 0.35;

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
    /// Fell off a grind.
    Balance,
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
    /// Locked onto a line; `trick` the one the board landed from.
    GrindStart { kind: GrindKind, trick: TrickKind },
    /// Left the line (popped off, ran off its end, too slow or fell).
    /// `how` is `None` when popped off.
    GrindEnd { kind: GrindKind, secs: f32, how: Option<GrindEnd> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Rolling,
    Air,
    Grind,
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
    pub grind: Option<Grind>,
    regrind: f32,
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
            grind: None,
            regrind: 0.0,
        }
    }

    /// One frame with nothing to grind.
    pub fn step(&mut self, dt: f32, c: &Controls, ground: Ground) -> Frame {
        self.step_in(dt, c, ground, &mut grind::NoWorld, Vec3::ZERO)
    }

    /// One frame in a world the rider can grind: `world` casts rays down, `feet` is
    /// where the player stands now.
    pub fn step_in(&mut self, dt: f32, c: &Controls, ground: Ground, world: &mut dyn World, feet: Vec3) -> Frame {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        self.regrind = (self.regrind - dt).max(0.0);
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

        if self.state == State::Grind {
            if let Some(frame) = self.grind_step(dt, c, world, feet) {
                return frame;
            }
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
        // Falling onto a line: lock on, once the trick has come round.
        if self.state == State::Air && self.regrind <= 0.0 && self.ride.velocity.z <= 30.0 && self.ride.air_time > 0.08 {
            let finished = self.trick.is_none_or(|t| t.lands());
            if finished {
                if let Some(rail) = grind::find_rail(world, feet, self.ride.velocity) {
                    let tip = if c.ride.push { 1.0 } else if c.ride.brake { -1.0 } else { 0.0 };
                    let g = Grind::start(rail, self.ride.velocity, self.ride.heading, c.ride.steer, tip);
                    let trick = self.trick.take().unwrap_or(TrickRun::new(TrickKind::Ollie, false));
                    if trick.reverses_board() {
                        self.board_reversed = !self.board_reversed;
                    }
                    self.state = State::Grind;
                    self.ride.airborne = false;
                    self.ride.heading = g.facing();
                    events.push(Event::GrindStart { kind: g.kind, trick: trick.kind });
                    self.grind = Some(g);
                }
            }
        }
        let pose = self.trick.map(|t| t.pose()).unwrap_or_default();
        self.frame(out, pose, events)
    }

    /// A frame on a line; `None` when the grind ended this frame and the rest of the
    /// frame is ridden as a fall (the caller goes on with the air).
    fn grind_step(&mut self, dt: f32, c: &Controls, world: &mut dyn World, feet: Vec3) -> Option<Frame> {
        let mut g = self.grind.take()?;
        let mut events = Vec::new();
        self.gesture.frame(&c.stick_samples, c.stick_now, dt, &mut self.gesture_events);
        let mut pop = self.gesture_events.iter().find_map(|e| match *e {
            GestureEvent::Pop(p) => Some(p),
            _ => None,
        });
        if pop.is_none() {
            pop = c.key_trick.map(|kind| Pop { kind, nollie: false, charge: 1.0 });
        }
        let along = g.dir.heading();
        let end = |rider: &mut Self, events: &mut Vec<Event>, velocity: Vec3, kind: GrindKind, secs: f32, how: Option<GrindEnd>| {
            events.push(Event::GrindEnd { kind, secs, how });
            rider.state = State::Air;
            rider.ride.airborne = true;
            rider.ride.air_time = 0.0;
            rider.ride.velocity = velocity;
            // Off a boardslide the board comes back round under the feet.
            rider.ride.heading = along;
            rider.regrind = REGRIND_SECS;
        };
        if let Some(p) = pop {
            // Pop off the line: an ollie (or a flip) out along it.
            end(self, &mut events, g.dir * g.speed + Vec3::UP * (crate::ride::POP_SPEED * p.charge.max(0.6)), g.kind, g.t, None);
            self.trick = Some(TrickRun::new(p.kind, p.nollie));
            events.push(Event::Pop(p));
            let out = RideOut { displacement: self.ride.velocity * dt, facing: self.ride.heading };
            let pose = self.trick.map(|t| t.pose()).unwrap_or_default();
            return Some(self.frame(out, pose, events));
        }
        match g.step(world, feet, dt, c.ride.steer) {
            Ok(velocity) => {
                self.ride.velocity = velocity;
                self.ride.heading = g.facing();
                self.ride.normal = Vec3::UP;
                self.crouch += (GRIND_CROUCH - self.crouch) * (CROUCH_RATE * dt).min(1.0);
                self.lean = g.balance * GRIND_LEAN;
                let out = RideOut { displacement: velocity * dt, facing: self.ride.heading };
                let board = g.board();
                self.grind = Some(g);
                Some(self.frame(out, board, events))
            }
            Err(GrindEnd::Balance(side)) => {
                end(self, &mut events, g.dir * (g.speed * 0.5) + g.right() * (side * 90.0), g.kind, g.t, Some(GrindEnd::Balance(side)));
                self.bail(BailReason::Balance, &mut events);
                let out = RideOut { displacement: self.ride.velocity * dt, facing: self.ride.heading };
                Some(self.frame(out, BoardPose::default(), events))
            }
            Err(how) => {
                // Rolled off the end (or slowed to a stop, or held back): fall from here.
                end(self, &mut events, g.dir * g.speed, g.kind, g.t, Some(how));
                let out = RideOut { displacement: self.ride.velocity * dt, facing: self.ride.heading };
                Some(self.frame(out, BoardPose::default(), events))
            }
        }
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
        self.grind = None;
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

    /// Ride a rider over flat ground with a log (16 wide, 16 tall, y -300..300 on
    /// x 0): the feet follow the moves and stand on whatever is under them. Returns
    /// the events and the end position.
    fn ride_by_log(r: &mut Rider, feet: &mut Vec3, frames: usize, controls: impl Fn(usize) -> Controls) -> Vec<Event> {
        let top = |x: f32, y: f32| if x.abs() <= 8.0 && y.abs() <= 300.0 { 16.0 } else { 0.0 };
        let mut world = |from: Vec3, to: Vec3| -> Option<Vec3> {
            let z = top(from.x, from.y);
            (from.z >= z && to.z <= z).then_some(Vec3::new(from.x, from.y, z))
        };
        let mut all = Vec::new();
        for i in 0..frames {
            let under = top(feet.x, feet.y);
            let grounded = feet.z <= under + 0.5;
            let g = Ground { grounded, normal: Vec3::UP };
            let f = r.step_in(DT, &controls(i), g, &mut world, *feet);
            *feet += f.displacement;
            let under = top(feet.x, feet.y);
            if r.state != State::Grind && feet.z < under {
                feet.z = under;
            }
            all.extend(f.events);
        }
        all
    }

    #[test]
    fn an_ollie_onto_a_log_grinds_it_and_pops_off() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 330.0, 0.0), true);
        let mut feet = Vec3::new(0.0, -420.0, 0.0);
        let ev = ride_by_log(&mut r, &mut feet, 80, |i| Controls {
            key_trick: (i == 2).then_some(TrickKind::Ollie),
            ..Default::default()
        });
        assert!(
            ev.iter().any(|e| matches!(e, Event::GrindStart { kind: GrindKind::FiftyFifty, .. })),
            "{ev:?}"
        );
        assert_eq!(r.state, State::Grind);
        assert!((feet.z - 16.0).abs() < 3.0 && feet.x.abs() < 3.0, "on the log: {feet:?}");
        // A kickflip off it, straight up along the log: the board comes round and lands,
        // back on the log further along or past its end.
        let ev = ride_by_log(&mut r, &mut feet, 100, |i| Controls {
            key_trick: (i == 0).then_some(TrickKind::Flip(Side::Toe)),
            ..Default::default()
        });
        assert!(matches!(ev[0], Event::GrindEnd { kind: GrindKind::FiftyFifty, .. }), "{ev:?}");
        assert!(
            ev.iter().any(|e| matches!(
                e,
                Event::GrindStart { trick: TrickKind::Flip(Side::Toe), .. } | Event::Landed { trick: TrickKind::Flip(Side::Toe), .. }
            )),
            "{ev:?}"
        );
        assert!(!ev.iter().any(|e| matches!(e, Event::Bail(_))), "{ev:?}");
    }

    #[test]
    fn a_log_ridden_to_its_end_rolls_off_and_lands() {
        let mut r = Rider::new(0.0, Vec3::new(0.0, 330.0, 0.0), true);
        let mut feet = Vec3::new(0.0, -420.0, 0.0);
        let ev = ride_by_log(&mut r, &mut feet, 240, |i| Controls {
            key_trick: (i == 2).then_some(TrickKind::Ollie),
            // Keep the balance: steer against the lean.
            ..Default::default()
        });
        let ends: Vec<_> = ev.iter().filter(|e| matches!(e, Event::GrindEnd { .. } | Event::Bail(_))).collect();
        assert!(!ends.is_empty(), "{ev:?}");
        assert!(r.state != State::Grind);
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
