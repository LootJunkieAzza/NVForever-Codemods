//! A small 3-vector in game units (z up), enough for the riding model.

use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const UP: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// The horizontal unit vector of a game heading (radians, 0 = +y, clockwise
    /// seen from above, as the game's Z angle).
    pub fn from_heading(heading: f32) -> Self {
        let (s, c) = heading.sin_cos();
        Self::new(s, c, 0.0)
    }

    /// The game heading of the horizontal part of this vector.
    pub fn heading(self) -> f32 {
        self.x.atan2(self.y)
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn horizontal(self) -> Self {
        Self::new(self.x, self.y, 0.0)
    }

    pub fn normalized_or(self, fallback: Self) -> Self {
        let len = self.length();
        if len > 1e-6 && len.is_finite() {
            self * (1.0 / len)
        } else {
            fallback
        }
    }

    /// This vector with its part along the unit `normal` removed.
    pub fn on_plane(self, normal: Self) -> Self {
        self - normal * self.dot(normal)
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

/// The signed difference `to - from` of two angles, in -PI..PI.
pub fn angle_diff(to: f32, from: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let d = (to - from).rem_euclid(tau);
    if d > std::f32::consts::PI {
        d - tau
    } else {
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_follow_the_game_convention() {
        let north = Vec3::from_heading(0.0);
        assert!((north.y - 1.0).abs() < 1e-6);
        let east = Vec3::from_heading(std::f32::consts::FRAC_PI_2);
        assert!((east.x - 1.0).abs() < 1e-6);
        assert!((east.heading() - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn angle_differences_wrap() {
        let d = angle_diff(0.1, std::f32::consts::TAU - 0.1);
        assert!((d - 0.2).abs() < 1e-5);
        assert!((angle_diff(-3.0, 3.0) - (std::f32::consts::TAU - 6.0)).abs() < 1e-5);
    }
}
