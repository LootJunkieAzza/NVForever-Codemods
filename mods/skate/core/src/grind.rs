//! Grinds: finding a rail or a ledge's edge under a falling board with rays straight
//! down, and riding along it [design].
//!
//! A scan is a row of rays across the board's path. The top is the surface nearest the
//! middle at the board's height; an edge is where, one step further out, the ground
//! is suddenly lower (steeper than any slope the terrain has). An edge on one side is a
//! ledge (the trucks ride its corner); edges on both sides close together are a rail
//! or a log (the board rides its middle). A second scan a little ahead gives the line's
//! direction, so curved and sloped rails are followed as they go.
//!
//! All of it is NVForever's own design and tuning; no other skate mod's logic or
//! numbers (NVForever #7302).

use crate::trick::BoardPose;
use crate::vec::{angle_diff, Vec3};

/// Rays down into the static world: where a ray from `from` to `to` first hits.
pub trait World {
    fn ray(&mut self, from: Vec3, to: Vec3) -> Option<Vec3>;
}

impl<F: FnMut(Vec3, Vec3) -> Option<Vec3>> World for F {
    fn ray(&mut self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self(from, to)
    }
}

/// A world with nothing to grind (tests of plain riding, or no rays to cast).
pub struct NoWorld;

impl World for NoWorld {
    fn ray(&mut self, _: Vec3, _: Vec3) -> Option<Vec3> {
        None
    }
}

/// How far a scan reaches across the path each way, units.
pub const SCAN_HALF: f32 = 24.0;
/// The spacing of a scan's rays, units (9 rays).
pub const SCAN_STEP: f32 = 6.0;
/// One step out, this much lower is an edge (steeper than 59°: no terrain slope).
pub const EDGE_DROP: f32 = 10.0;
/// One step out, this much higher is a wall beside the top, not an edge.
pub const WALL_RISE: f32 = 8.0;
/// Both edges at most this far apart: a rail or a log, ridden in its middle.
pub const NARROW: f32 = 30.0;
/// The board locks on when its feet are at most this far above the top ...
pub const LOCK_ABOVE: f32 = 16.0;
/// ... or this far below it (it touched this frame).
pub const LOCK_BELOW: f32 = 6.0;
/// The second scan's distance ahead, units.
pub const LOOK: f32 = 18.0;
/// The steepest line ridden (rise over run).
pub const MAX_SLOPE: f32 = 0.6;
/// The most the path may be off the line to lock on, radians (~70°).
pub const MAX_APPROACH: f32 = 1.2;
/// Coming in this far off the line (radians, ~34°) turns the board across: a boardslide.
pub const SLIDE_APPROACH: f32 = 0.6;
/// Slower than this along the line, the board stops grinding, units/s.
pub const MIN_SPEED: f32 = 50.0;
/// Speed lost to the trucks or the deck sliding, units/s².
pub const TRUCK_FRICTION: f32 = 70.0;
pub const SLIDE_FRICTION: f32 = 140.0;
/// The balance runs away by itself at this rate (1/s²) ...
pub const BALANCE_GROW: f32 = 1.4;
/// ... the steer pushes it back this hard (1/s²) ...
pub const BALANCE_STEER: f32 = 4.0;
/// ... and its motion is damped this much (1/s).
pub const BALANCE_DAMP: f32 = 1.2;
/// How hard the line pulls the feet back onto it, 1/s.
pub const HOLD_RATE: f32 = 14.0;
/// How far the board carries on with no line under it before it has run off the end,
/// units: a short gap (between two logs, a broken rail) is grinded across.
pub const GAP_LENGTH: f32 = 30.0;
/// Seconds the player may fail to keep up with the grind (blocked by something, or
/// unable to stay at the line's height) before it ends.
pub const STUCK_SECS: f32 = 0.2;
/// Less than this share of the grind's move made along the line is being held back.
pub const STUCK_SHARE: f32 = 0.5;
/// Further than this from the line's height, units, the feet are not on it.
pub const OFF_HEIGHT: f32 = 10.0;
/// The board's pitch onto its nose or tail in a nosegrind or 5-0, radians.
pub const TIP_PITCH: f32 = 0.2;

/// Where a scan found a line to ride.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    /// On the line, at the top's height.
    pub point: Vec3,
    /// Edges on both sides: a rail or a log.
    pub narrow: bool,
    /// For a ledge: the side the ground drops on, across the scan (+1 or -1).
    pub drop_side: f32,
}

/// A line found under a falling board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rail {
    pub edge: Edge,
    /// Unit direction along the line, the way the board travels.
    pub dir: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrindKind {
    /// Both trucks on the line.
    FiftyFifty,
    /// The back truck only (nose up).
    FiveO,
    /// The front truck only (tail up).
    Nosegrind,
    /// The deck across the line, sliding on its middle.
    Boardslide,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GrindEnd {
    /// The line ended (or turned away): the board rolls off it.
    RanOut,
    /// Too slow to keep going.
    TooSlow,
    /// The player is not keeping up with it (something in the way, or the feet are off
    /// the line's height).
    Blocked,
    /// Lost the balance, falling to this side (+1 right of the line's direction).
    Balance(f32),
}

/// The heading's right-hand side, horizontal.
fn right_of(dir: Vec3) -> Vec3 {
    let h = dir.horizontal().normalized_or(Vec3::new(0.0, 1.0, 0.0));
    Vec3::new(h.y, -h.x, 0.0)
}

/// One scan across `across` through `at`: the top nearest the middle whose height is
/// between `lo` and `hi`, and the line on it, if it has an edge within reach.
pub fn scan(world: &mut dyn World, at: Vec3, across: Vec3, lo: f32, hi: f32) -> Option<Edge> {
    let n = (SCAN_HALF / SCAN_STEP).round() as i32;
    let top_z = hi + 30.0;
    let bottom_z = lo - 200.0;
    let mut height = |off: f32| -> Option<f32> {
        let p = at + across * off;
        world.ray(Vec3::new(p.x, p.y, top_z), Vec3::new(p.x, p.y, bottom_z)).map(|h| h.z)
    };
    let hs: Vec<Option<f32>> = (-n..=n).map(|i| height(i as f32 * SCAN_STEP)).collect();
    let mid = n as usize;
    let in_window = |z: Option<f32>| z.is_some_and(|z| z >= lo && z <= hi);
    let top_i = (0..=mid).flat_map(|d| [mid - d, mid + d]).find(|&i| in_window(hs[i]))?;
    let zt = hs[top_i]?;
    // Out from the top each way to the first sudden drop; a wall or a gap with no
    // ground under it ends the search on that side.
    let edge_toward = |dir: i32| -> Option<(f32, f32)> {
        let mut i = top_i as i32;
        loop {
            let j = i + dir;
            if j < 0 || j > 2 * n {
                return None;
            }
            match hs[j as usize] {
                Some(z) if z > zt + WALL_RISE => return None,
                Some(z) if z >= zt - EDGE_DROP => i = j,
                Some(_) => return Some(((i - n) as f32 * SCAN_STEP, (j - n) as f32 * SCAN_STEP)),
                None => return None,
            }
        }
    };
    let refine = |height: &mut dyn FnMut(f32) -> Option<f32>, (mut on, mut off): (f32, f32)| {
        for _ in 0..3 {
            let m = (on + off) * 0.5;
            match height(m) {
                Some(z) if z >= zt - EDGE_DROP && z <= zt + WALL_RISE => on = m,
                _ => off = m,
            }
        }
        (on + off) * 0.5
    };
    let left = edge_toward(-1).map(|e| refine(&mut height, e));
    let right = edge_toward(1).map(|e| refine(&mut height, e));
    let (off, narrow, drop_side) = match (left, right) {
        (Some(l), Some(r)) if r - l <= NARROW => ((l + r) * 0.5, true, 0.0),
        (Some(l), Some(r)) => {
            if l.abs() <= r.abs() {
                (l, false, -1.0)
            } else {
                (r, false, 1.0)
            }
        }
        (Some(l), None) => (l, false, -1.0),
        (None, Some(r)) => (r, false, 1.0),
        (None, None) => return None,
    };
    let p = at + across * off;
    Some(Edge { point: Vec3::new(p.x, p.y, zt), narrow, drop_side })
}

/// A line to lock onto under a board at `feet` moving at `velocity`, if there is one.
pub fn find_rail(world: &mut dyn World, feet: Vec3, velocity: Vec3) -> Option<Rail> {
    let flat = velocity.horizontal();
    if flat.length() < MIN_SPEED || !feet.is_finite() {
        return None;
    }
    let fwd = flat.normalized_or(Vec3::new(0.0, 1.0, 0.0));
    let across = right_of(fwd);
    let here = scan(world, feet, across, feet.z - LOCK_ABOVE, feet.z + LOCK_BELOW)?;
    let reach = LOOK * MAX_SLOPE + 2.0;
    let ahead_at = Vec3::new(here.point.x, here.point.y, feet.z) + fwd * LOOK;
    let ahead = scan(world, ahead_at, across, here.point.z - reach, here.point.z + reach)?;
    let mut dir = (ahead.point - here.point).normalized_or(fwd);
    if dir.dot(fwd) < 0.0 {
        dir = -dir;
    }
    let off = angle_diff(fwd.heading(), dir.heading()).abs();
    let run = dir.horizontal().length();
    if off > MAX_APPROACH || run < 1e-3 || dir.z.abs() / run > MAX_SLOPE {
        return None;
    }
    Some(Rail { edge: here, dir })
}

/// A grind under way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grind {
    pub kind: GrindKind,
    /// Unit direction along the line.
    pub dir: Vec3,
    /// The line's last found point.
    pub point: Vec3,
    pub narrow: bool,
    /// Speed along the line, units/s.
    pub speed: f32,
    /// -1 .. 1: past either end the rider falls off that side (+ right).
    pub balance: f32,
    balance_rate: f32,
    /// For a boardslide: which way the body faces across (+1: the line's right).
    pub across_side: f32,
    pub t: f32,
    /// How far it has gone since a scan last found the line, units.
    gap: f32,
    /// Seconds the player has not kept up.
    stuck: f32,
    /// The feet last frame and the move asked then (along the line).
    last: Option<(Vec3, f32)>,
}

impl Grind {
    /// Lock on: `heading` the board's heading, `steer` and `tip` the left stick (or
    /// keys) as it lands: a held steer turns it into a boardslide, the stick forward
    /// or back puts it on the nose or the tail.
    pub fn start(rail: Rail, velocity: Vec3, heading: f32, steer: f32, tip: f32) -> Self {
        let line_heading = rail.dir.heading();
        let approach = angle_diff(heading, line_heading);
        let slide = approach.abs() > SLIDE_APPROACH || steer.abs() > 0.5;
        let kind = if slide {
            GrindKind::Boardslide
        } else if tip > 0.4 {
            GrindKind::Nosegrind
        } else if tip < -0.4 {
            GrindKind::FiveO
        } else {
            GrindKind::FiftyFifty
        };
        let across_side = if approach.abs() > 0.05 { approach.signum() } else if steer != 0.0 { steer.signum() } else { 1.0 };
        let speed = velocity.dot(rail.dir).max(MIN_SPEED + 10.0);
        Self {
            kind,
            dir: rail.dir,
            point: rail.edge.point,
            narrow: rail.edge.narrow,
            speed,
            // Coming in crooked starts it off balance.
            balance: (approach * 0.4).clamp(-0.3, 0.3),
            balance_rate: 0.0,
            across_side,
            t: 0.0,
            gap: 0.0,
            stuck: 0.0,
            last: None,
        }
    }

    /// The rider's heading: along the line (in a boardslide only the board turns across).
    pub fn facing(&self) -> f32 {
        self.dir.heading()
    }

    /// The board relative to the rider: across in a boardslide, tipped onto a truck in
    /// a nosegrind or 5-0, rocking with the balance.
    pub fn board(&self) -> BoardPose {
        let pitch = match self.kind {
            GrindKind::Nosegrind => -TIP_PITCH,
            GrindKind::FiveO => TIP_PITCH,
            _ => 0.0,
        };
        let yaw = if self.kind == GrindKind::Boardslide { self.across_side * std::f32::consts::FRAC_PI_2 } else { 0.0 };
        BoardPose { roll: self.balance * 0.15, yaw, pitch, lift: 0.0 }
    }

    /// One frame: the velocity that keeps the feet on the line, or how it ended.
    pub fn step(&mut self, world: &mut dyn World, feet: Vec3, dt: f32, steer: f32) -> Result<Vec3, GrindEnd> {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.1) } else { 0.0 };
        let steer = if steer.is_finite() { steer.clamp(-1.0, 1.0) } else { 0.0 };
        self.t += dt;
        // Keeping up: the move made along the line since last frame against the one
        // asked a frame before (the engine makes a move a frame late), and the height.
        if let Some((before, asked)) = self.last {
            let made = (feet - before).dot(self.dir);
            let behind = asked > 1.0 && made < asked * STUCK_SHARE;
            let off = (feet.z - self.point.z).abs() > OFF_HEIGHT;
            if self.t > 0.1 && (behind || off) {
                self.stuck += dt;
                if self.stuck > STUCK_SECS {
                    return Err(GrindEnd::Blocked);
                }
            } else {
                self.stuck = 0.0;
            }
        }
        self.last = Some((feet, self.speed * dt));
        let friction = if self.kind == GrindKind::Boardslide { SLIDE_FRICTION } else { TRUCK_FRICTION };
        self.speed -= (friction + crate::ride::GRAVITY * self.dir.z) * dt;
        if self.speed < MIN_SPEED {
            return Err(GrindEnd::TooSlow);
        }

        // Follow the line: where it is beside the feet now, and which way it goes on.
        let across = right_of(self.dir);
        let on_line = self.point + self.dir * (feet - self.point).dot(self.dir);
        let at = Vec3::new(on_line.x, on_line.y, feet.z.max(on_line.z));
        let near = |z: f32| (z - 8.0, z + 8.0);
        let (lo, hi) = near(on_line.z);
        match scan(world, at, across, lo, hi) {
            Some(e) => {
                self.point = e.point;
                self.gap = 0.0;
            }
            None => {
                self.gap += self.speed * dt;
                if self.gap > GAP_LENGTH {
                    return Err(GrindEnd::RanOut);
                }
                self.point = on_line + self.dir * (self.speed * dt);
            }
        }
        let ahead_z = self.point.z + self.dir.z / self.dir.horizontal().length().max(0.1) * LOOK;
        let ahead_at = self.point + self.dir.horizontal().normalized_or(self.dir) * LOOK;
        let reach = LOOK * MAX_SLOPE * 0.5 + 4.0;
        if let Some(e) = scan(world, Vec3::new(ahead_at.x, ahead_at.y, ahead_z), across, ahead_z - reach, ahead_z + reach) {
            let turned = (e.point - self.point).normalized_or(self.dir);
            if turned.dot(self.dir) > 0.8 {
                self.dir = (self.dir * 0.7 + turned * 0.3).normalized_or(self.dir);
            }
        }

        // Balance: it runs away by itself with a little wobble; steering away from the
    // lean (left when it tips right) brings it back.
        let wobble = 0.35 * (3.1 * self.t + 0.7).sin() + 0.2 * (7.3 * self.t).sin();
        let acc = BALANCE_GROW * self.balance + wobble * 0.5 + steer * BALANCE_STEER - BALANCE_DAMP * self.balance_rate;
        self.balance_rate += acc * dt;
        self.balance += self.balance_rate * dt;
        if self.balance.abs() > 1.0 {
            return Err(GrindEnd::Balance(self.balance.signum()));
        }

        // Along the line, plus a pull back onto it (across and up or down).
        let gap = self.point - feet;
        let side = across * gap.dot(across);
        let hold = (side + Vec3::UP * gap.z) * HOLD_RATE;
        let hold = if hold.length() > 250.0 { hold * (250.0 / hold.length()) } else { hold };
        Ok(self.dir * self.speed + hold)
    }

    /// Right of the line, horizontal (where a balance of +1 falls).
    pub fn right(&self) -> Vec3 {
        right_of(self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Flat ground at z 0 with a box (a ledge) from x 0 to x 200, along y, 20 tall.
    fn ledge(from: Vec3, to: Vec3) -> Option<Vec3> {
        let (x, y) = (from.x, from.y);
        let z = if (0.0..=200.0).contains(&x) && (-500.0..=500.0).contains(&y) { 20.0 } else { 0.0 };
        (from.z >= z && to.z <= z).then_some(Vec3::new(x, y, z))
    }

    /// A log 16 wide, 16 tall, along y from -300 to 300, centred on x 0.
    fn log(from: Vec3, to: Vec3) -> Option<Vec3> {
        let (x, y) = (from.x, from.y);
        let z = if x.abs() <= 8.0 && y.abs() <= 300.0 { 16.0 } else { 0.0 };
        (from.z >= z && to.z <= z).then_some(Vec3::new(x, y, z))
    }

    /// Gently rolling ground: no edges anywhere.
    fn hills(from: Vec3, to: Vec3) -> Option<Vec3> {
        let z = 30.0 * (from.x * 0.01).sin() + 20.0 * (from.y * 0.013).cos();
        (from.z >= z && to.z <= z).then_some(Vec3::new(from.x, from.y, z))
    }

    #[test]
    fn a_ledge_edge_is_found_where_the_box_ends() {
        let mut w = ledge;
        // Falling onto the ledge's near corner, riding along it (+y).
        let rail = find_rail(&mut w, Vec3::new(4.0, 0.0, 28.0), Vec3::new(0.0, 300.0, -100.0)).expect("a ledge");
        assert!(!rail.edge.narrow);
        assert!(rail.edge.point.x.abs() < 1.5, "the edge is at x 0: {:?}", rail.edge.point);
        assert!((rail.edge.point.z - 20.0).abs() < 1e-3);
        assert!(rail.dir.y > 0.99, "{:?}", rail.dir);
    }

    #[test]
    fn a_log_is_ridden_in_its_middle() {
        let mut w = log;
        let rail = find_rail(&mut w, Vec3::new(5.0, 0.0, 24.0), Vec3::new(40.0, 300.0, -80.0)).expect("a log");
        assert!(rail.edge.narrow);
        assert!(rail.edge.point.x.abs() < 1.5, "{:?}", rail.edge.point);
    }

    #[test]
    fn flat_or_rolling_ground_is_no_rail_and_neither_is_a_wrong_angle() {
        let mut w = hills;
        for x in [0.0, 130.0, -270.0] {
            let z = hills(Vec3::new(x, 50.0, 1e4), Vec3::new(x, 50.0, -1e4)).unwrap().z;
            assert!(find_rail(&mut w, Vec3::new(x, 50.0, z + 6.0), Vec3::new(0.0, 300.0, -50.0)).is_none());
        }
        // Straight across the log: no grind.
        let mut w = log;
        assert!(find_rail(&mut w, Vec3::new(0.0, 0.0, 24.0), Vec3::new(300.0, 0.0, -80.0)).is_none());
        // Far above it: not yet.
        assert!(find_rail(&mut w, Vec3::new(0.0, 0.0, 60.0), Vec3::new(0.0, 300.0, -80.0)).is_none());
    }

    #[test]
    fn a_grind_follows_the_log_to_its_end_and_runs_off() {
        let mut w = log;
        let rail = find_rail(&mut w, Vec3::new(5.0, 0.0, 24.0), Vec3::new(30.0, 320.0, -80.0)).unwrap();
        let mut g = Grind::start(rail, Vec3::new(30.0, 320.0, -80.0), 0.1, 0.0, 0.0);
        assert_eq!(g.kind, GrindKind::FiftyFifty);
        let mut feet = Vec3::new(5.0, 0.0, 24.0);
        let mut end = None;
        for _ in 0..240 {
            match g.step(&mut w, feet, DT, -g.balance) {
                Ok(v) => feet += v * DT,
                Err(e) => {
                    end = Some(e);
                    break;
                }
            }
        }
        assert_eq!(end, Some(GrindEnd::RanOut));
        assert!(feet.y > 295.0 && feet.y < 345.0, "off the end at y 300: {feet:?}");
        assert!(feet.x.abs() < 2.0, "pulled onto the middle: {feet:?}");
        assert!((feet.z - 16.0).abs() < 2.0, "on the top: {feet:?}");
    }

    #[test]
    fn a_short_gap_is_grinded_across_and_a_long_one_ends_it() {
        // Two logs on x 0: y -300..0 and y gap..300.
        fn run(gap: f32) -> f32 {
            let mut w = move |from: Vec3, to: Vec3| -> Option<Vec3> {
                let on = from.x.abs() <= 8.0 && ((-300.0..=0.0).contains(&from.y) || (gap..=300.0).contains(&from.y));
                let z = if on { 16.0 } else { 0.0 };
                (from.z >= z && to.z <= z).then_some(Vec3::new(from.x, from.y, z))
            };
            let rail = find_rail(&mut w, Vec3::new(0.0, -200.0, 20.0), Vec3::new(0.0, 400.0, -50.0)).unwrap();
            let mut g = Grind::start(rail, Vec3::new(0.0, 400.0, -50.0), 0.0, 0.0, 0.0);
            let mut feet = Vec3::new(0.0, -200.0, 16.0);
            for _ in 0..240 {
                match g.step(&mut w, feet, DT, -g.balance) {
                    Ok(v) => feet += v * DT,
                    Err(_) => break,
                }
            }
            feet.y
        }
        assert!(run(20.0) > 290.0, "across a 20-unit gap to the far end");
        let y = run(60.0);
        assert!((25.0..60.0).contains(&y), "off at the start of a 60-unit gap: {y}");
    }

    #[test]
    fn friction_ends_a_slow_grind_and_balance_untended_falls() {
        let mut w = log;
        let rail = find_rail(&mut w, Vec3::new(0.0, -250.0, 20.0), Vec3::new(0.0, 120.0, -50.0)).unwrap();
        let mut g = Grind::start(rail, Vec3::new(0.0, 120.0, -50.0), 0.0, 0.0, 0.0);
        let mut feet = Vec3::new(0.0, -250.0, 16.0);
        let end = (0..600).find_map(|_| match g.step(&mut w, feet, DT, 0.0) {
            Ok(v) => {
                feet += v * DT;
                None
            }
            Err(e) => Some(e),
        });
        assert_eq!(end, Some(GrindEnd::TooSlow));

        // Fast and long with no steering: the balance goes before the end.
        let long = |from: Vec3, to: Vec3| -> Option<Vec3> {
            let z = if from.x.abs() <= 8.0 { 16.0 } else { 0.0 };
            (from.z >= z && to.z <= z).then_some(Vec3::new(from.x, from.y, z))
        };
        let mut w = long;
        let rail = find_rail(&mut w, Vec3::new(0.0, 0.0, 20.0), Vec3::new(0.0, 900.0, -50.0)).unwrap();
        let mut g = Grind::start(rail, Vec3::new(0.0, 900.0, -50.0), 0.0, 0.0, 0.0);
        let mut feet = Vec3::new(0.0, 0.0, 16.0);
        let end = (0..900).find_map(|_| match g.step(&mut w, feet, DT, 0.0) {
            Ok(v) => {
                feet += v * DT;
                None
            }
            Err(e) => Some(e),
        });
        assert!(matches!(end, Some(GrindEnd::Balance(_))), "{end:?}");
        assert!(g.t > 1.0, "not at once: {}", g.t);
    }

    #[test]
    fn a_grind_the_player_cannot_follow_ends() {
        let mut w = log;
        let rail = find_rail(&mut w, Vec3::new(0.0, -200.0, 20.0), Vec3::new(0.0, 400.0, -50.0)).unwrap();
        let mut g = Grind::start(rail, Vec3::new(0.0, 400.0, -50.0), 0.0, 0.0, 0.0);
        // The feet never move (a wall in the way).
        let feet = Vec3::new(0.0, -200.0, 16.0);
        let end = (0..120).find_map(|_| g.step(&mut w, feet, DT, -g.balance).err());
        assert_eq!(end, Some(GrindEnd::Blocked));
        assert!(g.t < 0.5, "{}", g.t);
    }

    #[test]
    fn the_approach_and_the_stick_pick_the_grind() {
        let rail = Rail { edge: Edge { point: Vec3::ZERO, narrow: true, drop_side: 0.0 }, dir: Vec3::new(0.0, 1.0, 0.0) };
        let v = Vec3::new(0.0, 300.0, 0.0);
        assert_eq!(Grind::start(rail, v, 0.0, 0.0, 0.0).kind, GrindKind::FiftyFifty);
        assert_eq!(Grind::start(rail, v, 0.0, 0.0, 1.0).kind, GrindKind::Nosegrind);
        assert_eq!(Grind::start(rail, v, 0.0, 0.0, -1.0).kind, GrindKind::FiveO);
        let slide = Grind::start(rail, v, 0.9, 0.0, 0.0);
        assert_eq!(slide.kind, GrindKind::Boardslide);
        assert!(angle_diff(slide.facing(), 0.0).abs() < 1e-4, "the rider faces along");
        assert!((slide.board().yaw.abs() - std::f32::consts::FRAC_PI_2).abs() < 1e-4, "the board across");
        assert_eq!(Grind::start(rail, v, 0.0, -1.0, 0.0).kind, GrindKind::Boardslide);
    }
}
