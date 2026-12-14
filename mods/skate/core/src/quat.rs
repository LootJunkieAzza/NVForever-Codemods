//! Rotations as unit quaternions (x, y, z, w), matching the engine's bone poses.

use crate::vec::Vec3;
use std::ops::Mul;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Self = Self { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let a = axis.normalized_or(Vec3::UP);
        let (s, c) = (angle * 0.5).sin_cos();
        Self { x: a.x * s, y: a.y * s, z: a.z * s, w: c }
    }

    /// The shortest turn taking direction `from` onto direction `to`.
    pub fn from_to(from: Vec3, to: Vec3) -> Self {
        let f = from.normalized_or(Vec3::UP);
        let t = to.normalized_or(Vec3::UP);
        let d = f.dot(t).clamp(-1.0, 1.0);
        if d > 0.999_999 {
            return Self::IDENTITY;
        }
        if d < -0.999_999 {
            // Half a turn about any axis square to `from`.
            let side = if f.x.abs() < 0.9 { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(0.0, 1.0, 0.0) };
            return Self::from_axis_angle(f.cross(side), std::f32::consts::PI);
        }
        let c = f.cross(t);
        Self { x: c.x, y: c.y, z: c.z, w: 1.0 + d }.normalized()
    }

    pub fn normalized(self) -> Self {
        let n = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if n > 1e-9 && n.is_finite() {
            Self { x: self.x / n, y: self.y / n, z: self.z / n, w: self.w / n }
        } else {
            Self::IDENTITY
        }
    }

    pub fn conjugate(self) -> Self {
        Self { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }

    pub fn rotate(self, v: Vec3) -> Vec3 {
        let u = Vec3::new(self.x, self.y, self.z);
        let t = u.cross(v) * 2.0;
        v + t * self.w + u.cross(t)
    }

    /// Normalized blend from `self` (t = 0) to `o` (t = 1), the short way round.
    pub fn nlerp(self, o: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let sign = if self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w < 0.0 { -1.0 } else { 1.0 };
        Self {
            x: self.x + (o.x * sign - self.x) * t,
            y: self.y + (o.y * sign - self.y) * t,
            z: self.z + (o.z * sign - self.z) * t,
            w: self.w + (o.w * sign - self.w) * t,
        }
        .normalized()
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite() && self.w.is_finite()
    }
}

impl Mul for Quat {
    type Output = Self;
    fn mul(self, b: Self) -> Self {
        let a = self;
        Self {
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
            x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn turns_and_shortest_arcs() {
        let q = Quat::from_axis_angle(Vec3::UP, std::f32::consts::FRAC_PI_2);
        assert!(close(q.rotate(Vec3::new(1.0, 0.0, 0.0)), Vec3::new(0.0, 1.0, 0.0)));
        let a = Vec3::new(0.3, -0.2, 0.9);
        let b = Vec3::new(-0.5, 0.7, 0.1);
        let r = Quat::from_to(a, b);
        assert!(close(r.rotate(a.normalized_or(Vec3::UP)), b.normalized_or(Vec3::UP)));
        let flip = Quat::from_to(Vec3::UP, -Vec3::UP);
        assert!(close(flip.rotate(Vec3::UP), -Vec3::UP));
        assert!(close((q * q.conjugate()).rotate(a), a));
    }

    #[test]
    fn blends_go_the_short_way() {
        let a = Quat::from_axis_angle(Vec3::UP, 0.2);
        let b = Quat::from_axis_angle(Vec3::UP, 0.6);
        let neg_b = Quat { x: -b.x, y: -b.y, z: -b.z, w: -b.w };
        let m = a.nlerp(neg_b, 0.5);
        let v = m.rotate(Vec3::new(1.0, 0.0, 0.0));
        assert!((v.heading() - (std::f32::consts::FRAC_PI_2 - 0.4)).abs() < 1e-3, "{}", v.heading());
    }
}
