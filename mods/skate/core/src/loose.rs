//! The board loose from the rider's feet: thrown on a bail (tumbling, bouncing, sliding
//! to a stop) or left rolling when the rider steps off. It falls under the game's
//! gravity onto the ground the world's rays find, and settles flat on its wheels, or on
//! its deck when it came down upside down [design].

use crate::grind::World;
use crate::quat::Quat;
use crate::vec::Vec3;

pub const GRAVITY: f32 = 686.7;
/// The deck top over the ground on the wheels (pose::DECK_TOP), and upside down.
pub const ON_WHEELS: f32 = crate::pose::DECK_TOP;
pub const ON_DECK: f32 = 1.0;
/// A landing faster than this (units/s down) bounces, keeping this share of the speed.
pub const BOUNCE_MIN: f32 = 80.0;
pub const BOUNCE_KEEP: f32 = 0.3;
/// On a bounce the board keeps this share of its speed along the ground and its spin.
pub const BOUNCE_SLIDE: f32 = 0.75;
pub const BOUNCE_SPIN: f32 = 0.6;
/// On the ground, how fast it slows (per second): rolling on the wheels, scraping on
/// the deck or an edge; the spin dies, and the board turns flat at this rate.
pub const ROLL_DRAG: f32 = 1.2;
pub const SCRAPE_DRAG: f32 = 5.0;
pub const SPIN_DRAG: f32 = 10.0;
pub const SETTLE_RATE: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loose {
    /// The deck top's middle, in the world.
    pub pos: Vec3,
    pub rot: Quat,
    pub vel: Vec3,
    /// The spin: axis times radians per second.
    pub spin: Vec3,
}

impl Loose {
    pub fn new(pos: Vec3, rot: Quat, vel: Vec3, spin: Vec3) -> Loose {
        let ok = |v: Vec3| if v.is_finite() { v } else { Vec3::ZERO };
        Loose { pos, rot: if rot.is_finite() { rot } else { Quat::IDENTITY }, vel: ok(vel), spin: ok(spin) }
    }

    /// The board lies upside down (its deck's up points down).
    pub fn upside_down(&self) -> bool {
        self.rot.rotate(Vec3::UP).z < 0.0
    }

    pub fn step(&mut self, dt: f32, world: &mut dyn World) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        self.vel.z -= GRAVITY * dt;
        self.pos += self.vel * dt;
        let rate = self.spin.length();
        if rate > 1e-3 {
            self.rot = (Quat::from_axis_angle(self.spin * (1.0 / rate), rate * dt) * self.rot).normalized();
        }
        let Some(ground) = world.ray(self.pos + Vec3::UP * 40.0, self.pos - Vec3::UP * 400.0) else {
            return;
        };
        let rest = if self.upside_down() { ON_DECK } else { ON_WHEELS };
        if self.pos.z > ground.z + rest {
            return;
        }
        self.pos.z = ground.z + rest;
        if self.vel.z < -BOUNCE_MIN {
            self.vel = Vec3::new(self.vel.x * BOUNCE_SLIDE, self.vel.y * BOUNCE_SLIDE, -self.vel.z * BOUNCE_KEEP);
            self.spin = self.spin * BOUNCE_SPIN;
            return;
        }
        self.vel.z = 0.0;
        let up = self.rot.rotate(Vec3::UP);
        let flat = up.z.abs() > 0.97;
        let drag = if flat && !self.upside_down() { ROLL_DRAG } else { SCRAPE_DRAG };
        let keep = (-drag * dt).exp();
        self.vel = Vec3::new(self.vel.x * keep, self.vel.y * keep, 0.0);
        self.spin = self.spin * (-SPIN_DRAG * dt).exp();
        let want = if up.z >= 0.0 { Vec3::UP } else { -Vec3::UP };
        let settle = Quat::IDENTITY.nlerp(Quat::from_to(up, want), (SETTLE_RATE * dt).min(1.0));
        self.rot = (settle * self.rot).normalized();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn floor(from: Vec3, to: Vec3) -> Option<Vec3> {
        (from.z >= 0.0 && to.z <= 0.0).then(|| Vec3::new(from.x, from.y, 0.0))
    }

    #[test]
    fn a_thrown_board_bounces_tumbles_and_comes_to_rest_flat_on_the_ground() {
        let spin = Vec3::new(0.0, 1.0, 0.3).normalized_or(Vec3::UP) * 13.0;
        let mut b = Loose::new(Vec3::new(0.0, 0.0, 30.0), Quat::IDENTITY, Vec3::new(0.0, 400.0, 140.0), spin);
        let mut world = floor;
        let mut bounced = false;
        let mut last_vz = 0.0;
        for _ in 0..600 {
            b.step(1.0 / 60.0, &mut world);
            bounced |= last_vz < 0.0 && b.vel.z > 0.0;
            last_vz = b.vel.z;
        }
        assert!(bounced);
        let rest = if b.upside_down() { ON_DECK } else { ON_WHEELS };
        assert!((b.pos.z - rest).abs() < 1e-3, "{:?}", b.pos);
        assert!(b.vel.length() < 5.0 && b.spin.length() < 0.1, "{:?} {:?}", b.vel, b.spin);
        assert!(b.rot.rotate(Vec3::UP).z.abs() > 0.99, "flat");
        assert!(b.pos.y > 50.0, "it went on ahead: {:?}", b.pos);
    }

    #[test]
    fn a_board_left_rolling_keeps_going_a_while_and_stops() {
        let mut b = Loose::new(Vec3::new(0.0, 0.0, ON_WHEELS), Quat::IDENTITY, Vec3::new(300.0, 0.0, 0.0), Vec3::ZERO);
        let mut world = floor;
        for _ in 0..30 {
            b.step(1.0 / 60.0, &mut world);
        }
        assert!(b.pos.x > 100.0 && (b.pos.z - ON_WHEELS).abs() < 1e-3, "{:?}", b.pos);
        for _ in 0..600 {
            b.step(1.0 / 60.0, &mut world);
        }
        assert!(b.vel.length() < 1.0);
        // With nothing under it, it just falls.
        let mut b = Loose::new(Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO, Vec3::ZERO);
        b.step(0.1, &mut crate::grind::NoWorld);
        assert!(b.pos.z < 0.0);
    }
}
