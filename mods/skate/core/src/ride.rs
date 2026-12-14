//! The board's motion: rolling, pushing, carving, braking, slopes and the air. It
//! works in game units (about 70 to a metre) and seconds, and gives the engine a
//! displacement and a facing each frame; after the engine's collision it is told
//! what really happened ([`Ride::after_move`]). Every constant here is our own
//! tuning [design].

use crate::vec::{angle_diff, Vec3};

/// Game units per metre [hypothesis: the usual 1 unit = 1/70 m].
pub const UNITS_PER_M: f32 = 70.0;
/// Gravity, units/s² (9.8 m/s²; the engine's fall rule implies about this:
/// 600 units of fall reach ~907 units/s).
pub const GRAVITY: f32 = 686.0;
/// A push adds this speed, units/s.
pub const PUSH_IMPULSE: f32 = 190.0;
/// Pushing stops adding speed past this, units/s (~10.7 m/s: a skate game's pace, as
/// radical! rides on our engine at about 800).
pub const PUSH_TOP_SPEED: f32 = 750.0;
/// Seconds between pushes.
pub const PUSH_INTERVAL: f32 = 0.5;
/// Rolling resistance, units/s² (a slow coast down to a stop).
pub const ROLLING: f32 = 18.0;
/// Air drag: deceleration = DRAG × speed² (units⁻¹), ~1 m/s² at 10 m/s.
pub const DRAG: f32 = 0.000_14;
/// Braking (the foot down), units/s².
pub const BRAKE: f32 = 320.0;
/// Turn rate at a full stick, radians/s, at walking pace; less at speed.
pub const CARVE_RATE: f32 = 2.4;
/// Speed (units/s) at which the turn rate has halved.
pub const CARVE_HALF_SPEED: f32 = 700.0;
/// How fast sideways slip is gripped away, per second.
pub const GRIP: f32 = 9.0;
/// Most speed the board ever has, units/s (~22 m/s).
pub const MAX_SPEED: f32 = 1500.0;
/// The pop's upward speed for a full charge, units/s: about 1 s in the air and 87
/// units (1.2 m) high, a game's ollie rather than a real one (radical! on our engine
/// stays up 0.6-1.05 s).
pub const POP_SPEED: f32 = 345.0;
/// Below this speed the board stops dead, units/s.
pub const STOP_SPEED: f32 = 4.0;
/// Losing more than this speed in one frame against something is a slam, units/s.
pub const SLAM_SPEED_LOSS: f32 = 260.0;
/// Less than this share of the asked move made along it is a wall or a curb taking speed.
pub const BLOCKED_SHARE: f32 = 0.8;

/// What the rider asks for this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RideControls {
    /// -1 (left) .. 1 (right).
    pub steer: f32,
    /// Push held (pushes repeat while held).
    pub push: bool,
    /// Brake held.
    pub brake: bool,
}

/// The ground as the engine found it under the rider this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub grounded: bool,
    /// Unit normal (up when unknown).
    pub normal: Vec3,
}

impl Default for Ground {
    fn default() -> Self {
        Self { grounded: true, normal: Vec3::UP }
    }
}

/// What a frame of riding gives the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RideOut {
    pub displacement: Vec3,
    /// The body's heading at the end of the frame.
    pub facing: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RideEvent {
    Push,
    Pop,
    Landed,
    LeftGround,
    /// Stopped hard against something.
    Slam,
}

#[derive(Clone, Debug)]
pub struct Ride {
    pub velocity: Vec3,
    /// The board's heading (the way its nose points, riding forward).
    pub heading: f32,
    pub airborne: bool,
    /// The ground's normal under the board (up in the air).
    pub normal: Vec3,
    push_cooldown: f32,
    /// Seconds in the air this time.
    pub air_time: f32,
    /// Set by a pop until the board leaves the ground (the engine may still call it
    /// grounded on the pop's frame).
    popped: bool,
}

impl Ride {
    pub fn new(heading: f32, velocity: Vec3) -> Self {
        Self {
            velocity,
            heading,
            airborne: false,
            normal: Vec3::UP,
            push_cooldown: 0.0,
            air_time: 0.0,
            popped: false,
        }
    }

    pub fn speed(&self) -> f32 {
        self.velocity.horizontal().length()
    }

    /// Pop the board into the air with `charge` (0..1) of a full pop.
    pub fn pop(&mut self, charge: f32, events: &mut Vec<RideEvent>) {
        if self.airborne || self.popped {
            return;
        }
        let charge = if charge.is_finite() { charge.clamp(0.0, 1.0) } else { 0.0 };
        // Off the ground's own up, so a pop on a ramp leaves along its slope.
        let up = (self.normal + Vec3::UP).normalized_or(Vec3::UP);
        self.velocity += up * (POP_SPEED * charge);
        self.popped = true;
        events.push(RideEvent::Pop);
    }

    /// One frame of riding.
    pub fn step(&mut self, dt: f32, c: RideControls, ground: Ground, events: &mut Vec<RideEvent>) -> RideOut {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let steer = if c.steer.is_finite() { c.steer.clamp(-1.0, 1.0) } else { 0.0 };
        let normal = ground.normal.normalized_or(Vec3::UP);
        // In the air, only a falling board lands: the engine's ground probe still finds the
        // ground for a frame or two after a pop, while the board is a few units up.
        let rising = self.airborne && self.velocity.z > 0.0;
        let on_ground = ground.grounded && !self.popped && !rising && normal.z > 0.5;

        if on_ground {
            if self.airborne {
                self.airborne = false;
                events.push(RideEvent::Landed);
                // The landing takes the speed into the ground.
                self.velocity = self.velocity.on_plane(normal);
            }
            self.air_time = 0.0;
            self.normal = normal;
            self.ground_step(dt, steer, c, events);
        } else {
            if !self.airborne {
                self.airborne = true;
                events.push(RideEvent::LeftGround);
            }
            self.popped = false;
            self.air_time += dt;
            self.normal = Vec3::UP;
            self.velocity.z -= GRAVITY * dt;
            // A little steering in the air turns the body and board, not the path.
            self.heading += steer * CARVE_RATE * 0.5 * dt;
        }

        let speed = self.velocity.length();
        if speed > MAX_SPEED {
            self.velocity = self.velocity * (MAX_SPEED / speed);
        }
        if !self.velocity.is_finite() {
            self.velocity = Vec3::ZERO;
        }
        RideOut {
            displacement: self.velocity * dt,
            facing: self.heading,
        }
    }

    fn ground_step(&mut self, dt: f32, steer: f32, c: RideControls, events: &mut Vec<RideEvent>) {
        let n = self.normal;
        let forward = Vec3::from_heading(self.heading).on_plane(n).normalized_or(Vec3::from_heading(self.heading));
        let mut v = self.velocity.on_plane(n);
        let speed = v.length();

        // Rolling which way: forward, or backward (fakie) when moving tail first.
        let along = v.dot(forward);
        let dir = if along < 0.0 { -1.0 } else { 1.0 };

        // Carve: the board turns; less at speed.
        let rate = CARVE_RATE / (1.0 + speed / CARVE_HALF_SPEED);
        self.heading += steer * rate * dt * dir;
        let forward = Vec3::from_heading(self.heading).on_plane(n).normalized_or(forward);

        // Grip: the sideways part of the speed bleeds away into the rolling direction,
        // keeping most of it (wheels roll, they don't skid).
        let side = forward.cross(n).normalized_or(Vec3::ZERO);
        let lateral = v.dot(side);
        let kept = lateral * (-GRIP * dt).exp();
        let gripped = lateral - kept;
        v = v - side * gripped + forward * (gripped.abs() * 0.85 * dir);

        // Slope: gravity's part along the ground.
        v += (Vec3::new(0.0, 0.0, -GRAVITY)).on_plane(n) * dt;

        // Push.
        self.push_cooldown = (self.push_cooldown - dt).max(0.0);
        if c.push && !c.brake && self.push_cooldown == 0.0 {
            let fwd_speed = v.dot(forward);
            if fwd_speed < PUSH_TOP_SPEED {
                let add = PUSH_IMPULSE.min(PUSH_TOP_SPEED - fwd_speed.max(0.0) + 1.0);
                v += forward * add;
                self.push_cooldown = PUSH_INTERVAL;
                events.push(RideEvent::Push);
            }
        }

        // Resistance and brake, against the motion.
        let speed = v.length();
        if speed > 0.0 {
            let decel = ROLLING + DRAG * speed * speed + if c.brake { BRAKE } else { 0.0 };
            let new_speed = (speed - decel * dt).max(0.0);
            v = v * (new_speed / speed);
        }
        if v.length() < STOP_SPEED && !c.push {
            v = Vec3::ZERO;
        }
        self.velocity = v;
    }

    /// After the engine moved the capsule: `wanted` what this ride asked for,
    /// `actual` what it did. Speed lost into a wall is lost; a hard stop is a slam.
    pub fn after_move(&mut self, wanted: Vec3, actual: Vec3, dt: f32, events: &mut Vec<RideEvent>) {
        if !dt.is_finite() || dt <= 0.0 || !wanted.is_finite() || !actual.is_finite() {
            return;
        }
        let wanted_h = wanted.horizontal();
        let w = wanted_h.length();
        if w < 1e-3 {
            return;
        }
        let actual_along = actual.horizontal().dot(wanted_h * (1.0 / w));
        // Most of the move made is no wall: the engine's fixed steps and the frames do
        // not line up one to one, so a frame's move is never exactly the one asked.
        if actual_along >= BLOCKED_SHARE * w {
            return;
        }
        let lost = (w - actual_along.max(0.0)) / dt;
        // Keep the velocity the capsule really managed horizontally.
        let kept = actual.horizontal() * (1.0 / dt);
        if lost > SLAM_SPEED_LOSS && actual_along < w * 0.5 {
            events.push(RideEvent::Slam);
        }
        self.velocity = Vec3::new(kept.x, kept.y, self.velocity.z);
    }

    /// How far (radians) the way the board rolls is off its heading, 0 when slow.
    pub fn slip_angle(&self) -> f32 {
        let v = self.velocity.horizontal();
        if v.length() < 30.0 {
            return 0.0;
        }
        let d = angle_diff(v.heading(), self.heading).abs();
        d.min(std::f32::consts::PI - d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn ride_for(r: &mut Ride, secs: f32, c: RideControls, g: Ground) -> Vec<RideEvent> {
        let mut ev = Vec::new();
        let mut t = 0.0;
        while t < secs {
            r.step(DT, c, g, &mut ev);
            t += DT;
        }
        ev
    }

    #[test]
    fn a_popped_board_does_not_land_while_still_rising() {
        let mut r = Ride::new(0.0, Vec3::new(0.0, 300.0, 0.0));
        let mut ev = Vec::new();
        let g = Ground { grounded: true, normal: Vec3::UP };
        r.step(1.0 / 60.0, RideControls::default(), g, &mut ev);
        r.pop(1.0, &mut ev);
        // The probe still says grounded the next frames: the board keeps rising.
        for _ in 0..5 {
            r.step(1.0 / 60.0, RideControls::default(), g, &mut ev);
        }
        assert!(r.airborne && r.velocity.z > 0.0, "{:?}", r.velocity);
        assert!(!ev.iter().any(|e| matches!(e, RideEvent::Landed)), "{ev:?}");
        // Once falling, the ground takes it.
        for _ in 0..60 {
            r.step(1.0 / 60.0, RideControls::default(), g, &mut ev);
        }
        assert!(ev.iter().any(|e| matches!(e, RideEvent::Landed)) && !r.airborne);
    }

    #[test]
    fn pushing_builds_speed_up_to_the_push_top_speed() {
        let mut r = Ride::new(0.0, Vec3::ZERO);
        let ev = ride_for(&mut r, 6.0, RideControls { push: true, ..Default::default() }, Ground::default());
        assert!(ev.iter().filter(|e| **e == RideEvent::Push).count() >= 3);
        let s = r.speed();
        assert!(s > PUSH_TOP_SPEED * 0.85 && s <= PUSH_TOP_SPEED + PUSH_IMPULSE, "{s}");
        assert!(r.velocity.y > 0.0 && r.velocity.x.abs() < 1.0, "pushes go the way the nose points");
    }

    #[test]
    fn coasting_slows_to_a_stop_and_braking_sooner() {
        let mut coast = Ride::new(0.0, Vec3::new(0.0, 400.0, 0.0));
        ride_for(&mut coast, 4.0, RideControls::default(), Ground::default());
        let mut brake = Ride::new(0.0, Vec3::new(0.0, 400.0, 0.0));
        ride_for(&mut brake, 4.0, RideControls { brake: true, ..Default::default() }, Ground::default());
        assert!(coast.speed() > 100.0, "{}", coast.speed());
        assert_eq!(brake.speed(), 0.0);
    }

    #[test]
    fn carving_turns_the_path_with_the_board() {
        let mut r = Ride::new(0.0, Vec3::new(0.0, 400.0, 0.0));
        ride_for(&mut r, 1.0, RideControls { steer: 1.0, ..Default::default() }, Ground::default());
        assert!(r.heading > 0.5, "turned right: {}", r.heading);
        assert!(r.velocity.x > 100.0, "the path follows: {:?}", r.velocity);
        assert!(r.slip_angle() < 0.35, "the wheels grip: {}", r.slip_angle());
    }

    #[test]
    fn downhill_gains_speed_and_uphill_loses_it() {
        // Ground tilted 10° falling toward +y.
        let a = 10f32.to_radians();
        let g = Ground { grounded: true, normal: Vec3::new(0.0, a.sin(), a.cos()) };
        let mut down = Ride::new(0.0, Vec3::new(0.0, 100.0, 0.0));
        ride_for(&mut down, 2.0, RideControls::default(), g);
        // g·sin 10° ≈ 119 units/s², less rolling and drag: about +95 units/s a second.
        assert!(down.speed() > 260.0, "{}", down.speed());
        let mut up = Ride::new(std::f32::consts::PI, Vec3::new(0.0, -300.0, 0.0));
        ride_for(&mut up, 1.0, RideControls::default(), g);
        assert!(up.speed() < 200.0, "{}", up.speed());
    }

    #[test]
    fn a_pop_leaves_the_ground_falls_back_and_lands() {
        let mut r = Ride::new(0.0, Vec3::new(0.0, 300.0, 0.0));
        let mut ev = Vec::new();
        r.pop(1.0, &mut ev);
        assert_eq!(ev, [RideEvent::Pop]);
        // The engine may still report ground on the pop's frame.
        r.step(DT, RideControls::default(), Ground::default(), &mut ev);
        assert!(r.airborne);
        let mut peak: f32 = 0.0;
        let mut height = 0.0;
        let mut frames = 0;
        loop {
            let out = r.step(DT, RideControls::default(), Ground { grounded: false, normal: Vec3::UP }, &mut ev);
            height += out.displacement.z;
            peak = peak.max(height);
            frames += 1;
            if height <= 0.0 || frames > 200 {
                break;
            }
        }
        r.step(DT, RideControls::default(), Ground::default(), &mut ev);
        assert!(!r.airborne);
        assert!(ev.contains(&RideEvent::Landed));
        let peak_m = peak / UNITS_PER_M;
        assert!((0.9..1.4).contains(&peak_m), "ollie height {peak_m} m");
        assert!(r.speed() > 250.0, "the ride carries on: {}", r.speed());
    }

    #[test]
    fn a_wall_takes_the_speed_and_a_hard_one_slams() {
        let mut r = Ride::new(0.0, Vec3::new(0.0, 600.0, 0.0));
        let mut ev = Vec::new();
        let out = r.step(DT, RideControls::default(), Ground::default(), &mut ev);
        r.after_move(out.displacement, Vec3::ZERO, DT, &mut ev);
        assert!(ev.contains(&RideEvent::Slam));
        assert!(r.speed() < 1.0);
        // A graze keeps most of it, no slam.
        let mut r = Ride::new(0.0, Vec3::new(0.0, 300.0, 0.0));
        let mut ev = Vec::new();
        let out = r.step(DT, RideControls::default(), Ground::default(), &mut ev);
        r.after_move(out.displacement, out.displacement * 0.9, DT, &mut ev);
        assert!(!ev.contains(&RideEvent::Slam));
        assert!(r.speed() > 250.0);
    }

    #[test]
    fn nonsense_input_keeps_the_state_finite() {
        let mut r = Ride::new(0.0, Vec3::new(0.0, 300.0, 0.0));
        let mut ev = Vec::new();
        let c = RideControls { steer: f32::NAN, ..Default::default() };
        let g = Ground { grounded: true, normal: Vec3::new(f32::NAN, 0.0, 0.0) };
        let out = r.step(f32::INFINITY, c, g, &mut ev);
        assert!(out.displacement.is_finite() && r.heading.is_finite());
    }
}
