//! Trick input from the right stick: a gesture is read from every stick reading the
//! engine passes (`pad-input.stick-samples`), not one value a frame, so a flick that
//! goes out and back inside a frame still counts [design].
//!
//! The gestures (all ours [design]):
//! - **Set**: the stick held down (toward the rider's tail) crouches; how long it has
//!   been held (up to [`FULL_CHARGE_SECS`]) is the pop's charge.
//! - **Ollie**: from set, up through the middle.
//! - **Kickflip / heelflip**: from set, up and out to the toe side / heel side.
//! - **Shove-it**: from set, a sweep out to one side that comes back without going up.
//! - **Varial**: from set, out to one side, then up.
//! - **Nollie**: the same shapes started with the stick up (the nose) and finished down.
//!
//! Sides are told in the rider's terms: `toe_side` is the stick side the rider's toes
//! point to (left for a regular stance, right for goofy).

/// Readings above this length are "out" at the rim [design].
pub const RIM: f32 = 0.7;
/// The stick near the middle [design].
pub const CENTRE: f32 = 0.3;
/// A set held this long gives a full-strength pop [design].
pub const FULL_CHARGE_SECS: f32 = 0.5;
/// The whole flick, from leaving the set to its end, must take at most this [design].
pub const FLICK_WINDOW_SECS: f32 = 0.35;
/// A pop with no charge still has this much of a full pop [design].
pub const MIN_CHARGE: f32 = 0.45;
/// Resting in the middle this long after leaving the set lets the set go: a flick
/// passes the middle far quicker [design].
pub const LET_GO_SECS: f32 = 0.08;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Toe,
    Heel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrickKind {
    Ollie,
    Flip(Side),
    ShoveIt(Side),
    Varial(Side),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pop {
    pub kind: TrickKind,
    /// Popped off the nose (the stick started up).
    pub nollie: bool,
    /// 0..1: the pop's strength from how long the set was held.
    pub charge: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GestureEvent {
    /// The rider crouches (the stick reached the set).
    Crouch { nollie: bool },
    /// The set was let go without a trick.
    Uncrouch,
    Pop(Pop),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Idle,
    /// A gesture just ended; nothing starts until the stick is back in the middle
    /// (so the stick left up after an ollie does not arm a nollie).
    Spent,
    /// Held at the set since `held` seconds.
    Set { nollie: bool, held: f32 },
    /// Left the set `since` seconds ago; `side` is where it went out, if anywhere;
    /// `resting` how long it has now sat in the middle.
    Flick {
        nollie: bool,
        charge: f32,
        since: f32,
        side: Option<Side>,
        resting: f32,
    },
}

/// Reads gestures from stick readings. Feed every reading in order with the time it
/// stands for (a frame's readings share the frame's time evenly).
#[derive(Clone, Debug)]
pub struct GestureReader {
    phase: Phase,
    /// Which stick x the rider's toes point to: -1 left (regular), 1 right (goofy).
    pub toe_x: f32,
}

impl Default for GestureReader {
    fn default() -> Self {
        Self::new(true)
    }
}

impl GestureReader {
    pub fn new(regular: bool) -> Self {
        Self {
            phase: Phase::Idle,
            toe_x: if regular { -1.0 } else { 1.0 },
        }
    }

    pub fn crouched(&self) -> bool {
        matches!(self.phase, Phase::Set { .. })
    }

    /// Read one frame: `samples` the stick's readings since the last frame (oldest
    /// first; empty if it did not move), `now` the stick where it rests at the end of
    /// the frame, `dt` the frame's seconds.
    pub fn frame(&mut self, samples: &[[f32; 2]], now: [f32; 2], dt: f32, out: &mut Vec<GestureEvent>) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.25) } else { 0.0 };
        if samples.is_empty() {
            self.reading(now, dt, out);
            return;
        }
        let step = dt / samples.len() as f32;
        for &s in samples {
            self.reading(s, step, out);
        }
    }

    fn side_of(&self, x: f32) -> Side {
        if x * self.toe_x > 0.0 {
            Side::Toe
        } else {
            Side::Heel
        }
    }

    /// One reading `[x, y]` (y up), standing for `dt` seconds.
    pub fn reading(&mut self, [x, y]: [f32; 2], dt: f32, out: &mut Vec<GestureEvent>) {
        let (x, y) = (sanitize(x), sanitize(y));
        let len = (x * x + y * y).sqrt();
        match self.phase {
            Phase::Spent => {
                if len < CENTRE {
                    self.phase = Phase::Idle;
                }
            }
            Phase::Idle => {
                if y <= -RIM && x.abs() < RIM {
                    self.phase = Phase::Set { nollie: false, held: 0.0 };
                    out.push(GestureEvent::Crouch { nollie: false });
                } else if y >= RIM && x.abs() < RIM {
                    self.phase = Phase::Set { nollie: true, held: 0.0 };
                    out.push(GestureEvent::Crouch { nollie: true });
                }
            }
            Phase::Set { nollie, held } => {
                // "Back" is down for an ollie's set, up for a nollie's.
                let back = if nollie { y } else { -y };
                if back >= RIM * 0.85 {
                    self.phase = Phase::Set { nollie, held: held + dt };
                } else {
                    let charge = MIN_CHARGE + (1.0 - MIN_CHARGE) * (held / FULL_CHARGE_SECS).min(1.0);
                    self.phase = Phase::Flick { nollie, charge, since: 0.0, side: None, resting: 0.0 };
                    self.reading([x, y], dt, out);
                }
            }
            Phase::Flick { nollie, charge, since, side, resting } => {
                let since = since + dt;
                let fore = if nollie { -y } else { y };
                let mut side = side;
                if x.abs() >= RIM && fore < 0.5 {
                    side = Some(self.side_of(x));
                }
                if since > FLICK_WINDOW_SECS {
                    self.phase = Phase::Spent;
                    out.push(GestureEvent::Uncrouch);
                    return;
                }
                if fore >= RIM {
                    // Up (or down, for a nollie): the pop. Where it ends says the trick.
                    let kind = match side {
                        Some(s) => TrickKind::Varial(s),
                        None if x.abs() >= 0.45 => TrickKind::Flip(self.side_of(x)),
                        None => TrickKind::Ollie,
                    };
                    self.phase = Phase::Spent;
                    out.push(GestureEvent::Pop(Pop { kind, nollie, charge }));
                } else if len < CENTRE {
                    match side {
                        // Out to a side and back: a shove-it.
                        Some(s) => {
                            self.phase = Phase::Spent;
                            out.push(GestureEvent::Pop(Pop { kind: TrickKind::ShoveIt(s), nollie, charge }));
                        }
                        None if resting + dt >= LET_GO_SECS => {
                            self.phase = Phase::Idle;
                            out.push(GestureEvent::Uncrouch);
                        }
                        None => {
                            self.phase = Phase::Flick { nollie, charge, since, side, resting: resting + dt };
                        }
                    }
                } else {
                    // Out of the middle again: a slow drift back into the set
                    // re-crouches (the hold starts over).
                    let back = if nollie { y } else { -y };
                    self.phase = if back >= RIM * 0.85 {
                        Phase::Set { nollie, held: 0.0 }
                    } else {
                        Phase::Flick { nollie, charge, since, side, resting: 0.0 }
                    };
                }
            }
        }
    }
}

fn sanitize(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(reader: &mut GestureReader, path: &[[f32; 2]], dt_each: f32) -> Vec<GestureEvent> {
        let mut out = Vec::new();
        for &p in path {
            reader.reading(p, dt_each, &mut out);
        }
        out
    }

    fn pops(events: &[GestureEvent]) -> Vec<Pop> {
        events
            .iter()
            .filter_map(|e| match e {
                GestureEvent::Pop(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn down_then_up_is_an_ollie_charged_by_the_hold() {
        let mut r = GestureReader::new(true);
        let mut path = vec![[0.0, -1.0]; 31]; // held 0.5 s at 60 readings a second
        path.extend([[0.0, 0.0], [0.0, 1.0]]);
        let ev = run(&mut r, &path, 1.0 / 60.0);
        assert_eq!(ev[0], GestureEvent::Crouch { nollie: false });
        let p = pops(&ev);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].kind, TrickKind::Ollie);
        assert!(!p[0].nollie);
        assert!((p[0].charge - 1.0).abs() < 1e-4, "{}", p[0].charge);
    }

    #[test]
    fn a_quick_flick_counts_even_inside_one_frame() {
        // Everything inside one 33 ms frame, read from that frame's samples.
        let mut r = GestureReader::new(true);
        let mut out = Vec::new();
        r.frame(&[[0.0, -0.95], [0.0, -1.0], [-0.1, 0.2], [-0.05, 0.98]], [0.0, 0.0], 1.0 / 30.0, &mut out);
        let p = pops(&out);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].kind, TrickKind::Ollie);
        assert!((p[0].charge - MIN_CHARGE).abs() < 0.05, "a flick with no hold has little charge");
    }

    #[test]
    fn up_and_out_flips_toward_that_side_by_stance() {
        let flick = [[0.0, -1.0], [0.0, -1.0], [-0.4, 0.3], [-0.7, 0.72]];
        let mut regular = GestureReader::new(true);
        assert_eq!(pops(&run(&mut regular, &flick, 0.01))[0].kind, TrickKind::Flip(Side::Toe));
        let mut goofy = GestureReader::new(false);
        assert_eq!(pops(&run(&mut goofy, &flick, 0.01))[0].kind, TrickKind::Flip(Side::Heel));
    }

    #[test]
    fn out_to_a_side_and_back_is_a_shove_it_and_then_up_a_varial() {
        let mut r = GestureReader::new(true);
        let shove = [[0.0, -1.0], [0.0, -1.0], [0.9, -0.3], [1.0, 0.0], [0.1, 0.0]];
        assert_eq!(pops(&run(&mut r, &shove, 0.01))[0].kind, TrickKind::ShoveIt(Side::Heel));
        let varial = [[0.0, 0.0], [0.0, -1.0], [0.0, -1.0], [-0.9, -0.3], [-1.0, 0.1], [-0.4, 0.8]];
        assert_eq!(pops(&run(&mut r, &varial, 0.01))[0].kind, TrickKind::Varial(Side::Toe));
    }

    #[test]
    fn nollies_start_up_and_finish_down() {
        let mut r = GestureReader::new(true);
        let ev = run(&mut r, &[[0.0, 1.0], [0.0, 1.0], [0.0, 0.0], [0.0, -1.0]], 0.01);
        assert_eq!(ev[0], GestureEvent::Crouch { nollie: true });
        let p = pops(&ev)[0];
        assert!(p.nollie);
        assert_eq!(p.kind, TrickKind::Ollie);
    }

    #[test]
    fn letting_go_slowly_or_flicking_too_slowly_does_nothing() {
        let mut r = GestureReader::new(true);
        let mut slow = vec![[0.0, -1.0], [0.0, -0.5], [0.0, -0.1]];
        slow.extend(std::iter::repeat_n([0.0, 0.0], 10));
        let ev = run(&mut r, &slow, 0.01);
        assert!(pops(&ev).is_empty());
        assert_eq!(ev.last(), Some(&GestureEvent::Uncrouch));
        assert!(!r.crouched());
        // Out of the set, then dawdling at half-up longer than the window.
        let mut path = vec![[0.0, -1.0], [0.0, 0.4]];
        path.extend(std::iter::repeat_n([0.0, 0.5], 40));
        path.push([0.0, 1.0]);
        assert!(pops(&run(&mut r, &path, 0.01)).is_empty());
    }

    #[test]
    fn the_stick_left_up_after_an_ollie_does_not_arm_a_nollie() {
        let mut r = GestureReader::new(true);
        let mut path = vec![[0.0, -1.0], [0.0, -1.0], [0.0, 1.0]];
        path.extend(std::iter::repeat_n([0.0, 1.0], 20));
        let ev = run(&mut r, &path, 0.01);
        assert_eq!(ev.len(), 2, "{ev:?}");
        assert!(!r.crouched());
        // Back in the middle, the next set works again.
        let ev = run(&mut r, &[[0.0, 0.0], [0.0, -1.0], [0.0, 1.0]], 0.01);
        assert_eq!(pops(&ev).len(), 1);
    }

    #[test]
    fn bad_readings_are_ignored() {
        let mut r = GestureReader::new(true);
        let mut out = Vec::new();
        r.frame(&[[f32::NAN, f32::INFINITY]], [0.0, 0.0], f32::NAN, &mut out);
        assert!(out.is_empty());
    }
}
