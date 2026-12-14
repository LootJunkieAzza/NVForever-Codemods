//! The rider's body on the board, built on the engine's own pose each frame
//! (`actor-post.vanilla-pose` under a pose claim): hips turned sideways to the
//! board, dropped by the crouch and leaned into carves; the spine and head turned
//! back to look the way of travel; both feet planted on the deck by two-bone IK with
//! the soles flat on it; the arms out for balance. It also gives where to draw the
//! board. All in the actor's model space (origin at the feet, +y forward, +x right,
//! +z up) [design].
//!
//! The solver needs only positions: bones are found by their names on the game's
//! skeletons ("Bip01 Pelvis", "Bip01 L Thigh", …, as the engine's own foot IK and head
//! look use them), and each foot's sole is taken as flat in the skeleton's rest pose
//! [hypothesis: the rest pose stands on flat ground].

use crate::quat::Quat;
use crate::trick::BoardPose;
use crate::vec::Vec3;

/// Deck top over the ground, units (~9 cm): the board model's wheels reach 6.2
/// below its deck top (tools/make_assets.py).
pub const DECK_TOP: f32 = 6.2;
/// Each foot's distance from the deck's middle along the board, units (~20 cm).
pub const FOOT_FROM_MIDDLE: f32 = 14.0;
/// The hips' turn toward the board's side, radians (a little short of square).
pub const STANCE_TURN: f32 = 1.35;
/// How much of that turn the chest and head take back to look ahead.
pub const SPINE_RETURN: f32 = 0.35;
pub const HEAD_RETURN: f32 = 0.3;
/// How far a full crouch drops the hips, units (~33 cm); some bend is always kept.
pub const CROUCH_DROP: f32 = 23.0;
pub const STAND_BEND: f32 = 3.5;
/// The feet's tuck in the air above the deck, units.
pub const AIR_TUCK: f32 = 4.0;
/// Arms: how far below level they hang, radians, calm and at full balance.
pub const ARM_DROP_CALM: f32 = 1.0;
pub const ARM_DROP_BALANCE: f32 = 0.35;
/// How much of the arms' turn is taken toward the balance pose.
pub const ARM_WEIGHT: f32 = 0.65;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Xf {
    pub rot: Quat,
    pub pos: Vec3,
}

impl Xf {
    pub fn then(self, local: Xf) -> Xf {
        Xf { rot: (self.rot * local.rot).normalized(), pos: self.pos + self.rot.rotate(local.pos) }
    }

    pub fn inverse(self) -> Xf {
        let inv = self.rot.conjugate();
        Xf { rot: inv, pos: -inv.rotate(self.pos) }
    }
}

/// A skeleton as the engine describes it: bone names, each bone's parent (-1 for a
/// root, which is then in model space) and the rest pose (parent-local).
#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    pub names: Vec<String>,
    pub parents: Vec<i32>,
    pub rest: Vec<Xf>,
}

impl Skeleton {
    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n.eq_ignore_ascii_case(name))
    }

    fn parent(&self, i: usize) -> Option<usize> {
        let p = *self.parents.get(i)?;
        usize::try_from(p).ok().filter(|&p| p < self.names.len() && p != i)
    }

    /// Model-space transforms of a local pose. Bones must come after their parents
    /// (the engine's order); a bone that doesn't is placed as a root.
    pub fn world(&self, local: &[Xf]) -> Vec<Xf> {
        let mut out: Vec<Xf> = Vec::with_capacity(local.len());
        for (i, l) in local.iter().enumerate() {
            let w = match self.parent(i).filter(|&p| p < i) {
                Some(p) => out[p].then(*l),
                None => *l,
            };
            out.push(w);
        }
        out
    }

    /// The local pose that puts bone `i` at model-space `w`.
    fn local_of(&self, world: &[Xf], i: usize, w: Xf) -> Xf {
        match self.parent(i).filter(|&p| p < i) {
            Some(p) => world[p].inverse().then(w),
            None => w,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Leg {
    thigh: usize,
    calf: usize,
    foot: usize,
    /// The sole's up, in the foot bone's own frame.
    sole_up: Vec3,
    /// The foot bone's height over the sole.
    ankle: f32,
}

#[derive(Clone, Copy, Debug)]
struct Arm {
    upper: usize,
    forearm: usize,
}

/// The bones the solver works with, found once per skeleton.
#[derive(Clone, Debug)]
pub struct Rig {
    pelvis: usize,
    chest: Option<usize>,
    head: Option<usize>,
    /// Left, right.
    legs: [Leg; 2],
    arms: [Option<Arm>; 2],
}

impl Rig {
    /// The rig on `skel`, or none when it lacks the pelvis or a leg (a creature).
    pub fn find(skel: &Skeleton) -> Option<Rig> {
        let n = skel.names.len();
        if skel.parents.len() != n || skel.rest.len() != n || n == 0 {
            return None;
        }
        let rest = skel.world(&skel.rest);
        let leg = |side: &str| -> Option<Leg> {
            let thigh = skel.find(&format!("Bip01 {side} Thigh"))?;
            let calf = skel.find(&format!("Bip01 {side} Calf"))?;
            let foot = skel.find(&format!("Bip01 {side} Foot"))?;
            let sole_up = rest[foot].rot.conjugate().rotate(Vec3::UP);
            Some(Leg { thigh, calf, foot, sole_up, ankle: rest[foot].pos.z.clamp(1.0, 15.0) })
        };
        let arm = |side: &str| -> Option<Arm> {
            Some(Arm {
                upper: skel.find(&format!("Bip01 {side} UpperArm"))?,
                forearm: skel.find(&format!("Bip01 {side} Forearm"))?,
            })
        };
        Some(Rig {
            pelvis: skel.find("Bip01 Pelvis")?,
            chest: skel.find("Bip01 Spine2").or_else(|| skel.find("Bip01 Spine1")),
            head: skel.find("Bip01 Head"),
            legs: [leg("L")?, leg("R")?],
            arms: [arm("L"), arm("R")],
        })
    }
}

/// What the rider is doing, for the pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseInput {
    /// 0 standing .. 1 full crouch.
    pub crouch: f32,
    /// Lean into a carve, radians, positive to the right.
    pub lean: f32,
    /// The board relative to the rider (trick turn, pop pitch, tuck).
    pub board: BoardPose,
    /// The ground's normal, in model space (up in the air).
    pub normal: Vec3,
    pub airborne: bool,
    /// Left foot forward.
    pub regular: bool,
}

impl Default for PoseInput {
    fn default() -> Self {
        Self { crouch: 0.0, lean: 0.0, board: BoardPose::default(), normal: Vec3::UP, airborne: false, regular: true }
    }
}

#[derive(Clone, Debug)]
pub struct PoseOut {
    /// The whole local pose (the engine's with the rider's changes).
    pub local: Vec<Xf>,
    /// Where to draw the board: the deck's middle, top surface, in model space.
    pub board: Xf,
}

/// The rider's pose for this frame on top of `base` (the engine's local pose).
pub fn solve(rig: &Rig, skel: &Skeleton, base: &[Xf], input: &PoseInput) -> Option<PoseOut> {
    if base.len() != skel.names.len() {
        return None;
    }
    let crouch = finite_or(input.crouch, 0.0).clamp(0.0, 1.0);
    let lean = finite_or(input.lean, 0.0).clamp(-0.6, 0.6);
    let normal = input.normal.normalized_or(Vec3::UP);
    let normal = if normal.z < 0.3 { Vec3::UP } else { normal };
    let mut local = base.to_vec();
    let mut world = skel.world(&local);

    // The deck's frame without the trick's own turn: what the feet stand on.
    let travel = Vec3::new(0.0, 1.0, 0.0);
    let tilt = Quat::from_to(Vec3::UP, normal) * Quat::from_axis_angle(travel, lean * 0.25);
    let pitch = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), finite_or(input.board.pitch, 0.0));
    let deck_frame = (tilt * pitch).normalized();
    let lift = finite_or(input.board.lift, 0.0).clamp(0.0, 30.0);
    let deck_mid = Vec3::UP * DECK_TOP + Vec3::UP * lift;
    let trick = Quat::from_axis_angle(Vec3::UP, finite_or(input.board.yaw, 0.0))
        * Quat::from_axis_angle(travel, finite_or(input.board.roll, 0.0));
    let board = Xf { rot: (deck_frame * trick).normalized(), pos: deck_mid };

    // Hips: turned to the board's side, dropped, leaned.
    let stance = if input.regular { -STANCE_TURN } else { STANCE_TURN };
    let turn = Quat::from_axis_angle(Vec3::UP, stance);
    let lean_q = Quat::from_axis_angle(travel, lean);
    let p = rig.pelvis;
    let drop = STAND_BEND + crouch * CROUCH_DROP;
    let hips = Xf { rot: (lean_q * turn * world[p].rot).normalized(), pos: world[p].pos - Vec3::UP * drop };
    set_world(skel, &mut local, &mut world, p, hips);

    // Chest and head take some of the turn back.
    if let Some(c) = rig.chest {
        let back = Quat::from_axis_angle(Vec3::UP, -stance * SPINE_RETURN);
        let w = Xf { rot: (back * world[c].rot).normalized(), pos: world[c].pos };
        set_world(skel, &mut local, &mut world, c, w);
    }
    if let Some(h) = rig.head {
        let back = Quat::from_axis_angle(Vec3::UP, -stance * HEAD_RETURN);
        let w = Xf { rot: (back * world[h].rot).normalized(), pos: world[h].pos };
        set_world(skel, &mut local, &mut world, h, w);
    }

    // Feet on the deck: the front foot toward the nose.
    let facing = turn.rotate(travel);
    let tuck = if input.airborne { AIR_TUCK } else { 0.0 };
    for (side, leg) in rig.legs.iter().enumerate() {
        let front = (side == 0) == input.regular;
        let along = if front { FOOT_FROM_MIDDLE } else { -FOOT_FROM_MIDDLE };
        let sole = deck_mid + deck_frame.rotate(travel * along) + Vec3::UP * tuck;
        let target = sole + deck_frame.rotate(Vec3::UP) * leg.ankle;
        let pole = facing + travel * (along * 0.02);
        two_bone_ik(skel, &mut local, &mut world, leg, target, pole);
        // Sole flat on the deck.
        let f = leg.foot;
        let up_now = world[f].rot.rotate(leg.sole_up);
        let flat = Quat::from_to(up_now, deck_frame.rotate(Vec3::UP));
        let w = Xf { rot: (flat * world[f].rot).normalized(), pos: world[f].pos };
        set_world(skel, &mut local, &mut world, f, w);
    }

    // Arms out along the board for balance, more in the air and in a lean.
    let balance = (if input.airborne { 0.7 } else { 0.25 } + lean.abs() * 1.5).min(1.0);
    let drop_angle = ARM_DROP_CALM + (ARM_DROP_BALANCE - ARM_DROP_CALM) * balance;
    for (side, arm) in rig.arms.iter().enumerate() {
        let Some(arm) = arm else { continue };
        let front = (side == 0) == input.regular;
        let out = if front { travel } else { -travel };
        let want = (out * drop_angle.cos() - Vec3::UP * drop_angle.sin() + facing * 0.15).normalized_or(out);
        let u = arm.upper;
        let now = world[arm.forearm].pos - world[u].pos;
        let turn_arm = Quat::IDENTITY.nlerp(Quat::from_to(now, want), ARM_WEIGHT);
        let w = Xf { rot: (turn_arm * world[u].rot).normalized(), pos: world[u].pos };
        set_world(skel, &mut local, &mut world, u, w);
    }

    if local.iter().any(|x| !x.rot.is_finite() || !x.pos.is_finite()) {
        return None;
    }
    Some(PoseOut { local, board })
}

fn finite_or(v: f32, or: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        or
    }
}

/// Put bone `i` at model-space `w` and refresh every model-space transform after it.
fn set_world(skel: &Skeleton, local: &mut [Xf], world: &mut Vec<Xf>, i: usize, w: Xf) {
    local[i] = skel.local_of(world, i, w);
    *world = skel.world(local);
}

/// Bend the leg so the foot bone reaches `target` (or as near as the leg allows),
/// the knee toward `pole`.
fn two_bone_ik(skel: &Skeleton, local: &mut [Xf], world: &mut Vec<Xf>, leg: &Leg, target: Vec3, pole: Vec3) {
    let a = world[leg.thigh].pos;
    let b = world[leg.calf].pos;
    let c = world[leg.foot].pos;
    let l1 = (b - a).length();
    let l2 = (c - b).length();
    if l1 < 1e-3 || l2 < 1e-3 {
        return;
    }
    let to = target - a;
    let d = to.length().clamp((l1 - l2).abs() + 1e-3, l1 + l2 - 1e-3);
    let dir = to.normalized_or(Vec3::new(0.0, 0.0, -1.0));
    let side = (pole - dir * pole.dot(dir)).normalized_or((b - a - dir * (b - a).dot(dir)).normalized_or(Vec3::new(0.0, 1.0, 0.0)));
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let knee = a + dir * (cos_a * l1) + side * ((1.0 - cos_a * cos_a).sqrt() * l1);
    let thigh_turn = Quat::from_to(b - a, knee - a);
    let t = leg.thigh;
    set_world(skel, local, world, t, Xf { rot: (thigh_turn * world[t].rot).normalized(), pos: world[t].pos });
    let foot_goal = a + dir * d;
    let (k, f) = (world[leg.calf].pos, world[leg.foot].pos);
    let calf_turn = Quat::from_to(f - k, foot_goal - k);
    let cl = leg.calf;
    set_world(skel, local, world, cl, Xf { rot: (calf_turn * world[cl].rot).normalized(), pos: world[cl].pos });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A plain test skeleton standing at the origin: hips 95 up, legs 45 + 43 with the
    /// ankle 8 over the ground, arms hanging.
    pub(crate) fn skeleton() -> Skeleton {
        let bones: &[(&str, i32, [f32; 3])] = &[
            ("Bip01", -1, [0.0, 0.0, 0.0]),
            ("Bip01 Pelvis", 0, [0.0, 0.0, 96.0]),
            ("Bip01 L Thigh", 1, [-9.0, 0.0, 0.0]),
            ("Bip01 L Calf", 2, [0.0, 0.0, -45.0]),
            ("Bip01 L Foot", 3, [0.0, 0.0, -43.0]),
            ("Bip01 R Thigh", 1, [9.0, 0.0, 0.0]),
            ("Bip01 R Calf", 5, [0.0, 0.0, -45.0]),
            ("Bip01 R Foot", 6, [0.0, 0.0, -43.0]),
            ("Bip01 Spine", 1, [0.0, 0.0, 10.0]),
            ("Bip01 Spine2", 8, [0.0, 0.0, 25.0]),
            ("Bip01 Head", 9, [0.0, 0.0, 30.0]),
            ("Bip01 L UpperArm", 9, [-18.0, 0.0, 15.0]),
            ("Bip01 L Forearm", 11, [0.0, 0.0, -28.0]),
            ("Bip01 R UpperArm", 9, [18.0, 0.0, 15.0]),
            ("Bip01 R Forearm", 13, [0.0, 0.0, -28.0]),
        ];
        Skeleton {
            names: bones.iter().map(|b| b.0.to_string()).collect(),
            parents: bones.iter().map(|b| b.1).collect(),
            rest: bones.iter().map(|b| Xf { rot: Quat::IDENTITY, pos: Vec3::new(b.2[0], b.2[1], b.2[2]) }).collect(),
        }
    }

    fn feet(skel: &Skeleton, out: &PoseOut) -> [Vec3; 2] {
        let w = skel.world(&out.local);
        [w[skel.find("Bip01 L Foot").unwrap()].pos, w[skel.find("Bip01 R Foot").unwrap()].pos]
    }

    #[test]
    fn standing_on_the_board_puts_both_feet_on_the_deck_front_foot_forward() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let out = solve(&rig, &skel, &skel.rest, &PoseInput::default()).unwrap();
        let [l, r] = feet(&skel, &out);
        let ankle = 8.0;
        assert!((l - Vec3::new(0.0, FOOT_FROM_MIDDLE, DECK_TOP + ankle)).length() < 0.5, "left {l:?}");
        assert!((r - Vec3::new(0.0, -FOOT_FROM_MIDDLE, DECK_TOP + ankle)).length() < 0.5, "right {r:?}");
        let goofy = solve(&rig, &skel, &skel.rest, &PoseInput { regular: false, ..Default::default() }).unwrap();
        let [l, r] = feet(&skel, &goofy);
        assert!(l.y < 0.0 && r.y > 0.0, "goofy rides right foot forward");
    }

    #[test]
    fn the_hips_turn_sideways_and_the_knees_bend_forward_of_the_body() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let out = solve(&rig, &skel, &skel.rest, &PoseInput { crouch: 1.0, ..Default::default() }).unwrap();
        let w = skel.world(&out.local);
        let hip_l = w[skel.find("Bip01 L Thigh").unwrap()].pos;
        let hip_r = w[skel.find("Bip01 R Thigh").unwrap()].pos;
        // Regular: the left hip toward the nose (+y), the body facing +x.
        assert!(hip_l.y > hip_r.y + 10.0, "{hip_l:?} {hip_r:?}");
        let knee = w[skel.find("Bip01 L Calf").unwrap()].pos;
        assert!(knee.x > hip_l.x + 5.0, "the knee bends toward the facing: {knee:?}");
        let pelvis = w[rig.pelvis].pos;
        assert!((pelvis.z - (96.0 - STAND_BEND - CROUCH_DROP)).abs() < 1e-3);
    }

    #[test]
    fn soles_lie_flat_on_a_sloped_deck_and_the_board_tilts_with_it() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let a = 0.25_f32;
        let normal = Vec3::new(0.0, -a.sin(), a.cos());
        let out = solve(&rig, &skel, &skel.rest, &PoseInput { normal, crouch: 0.5, ..Default::default() }).unwrap();
        let w = skel.world(&out.local);
        for name in ["Bip01 L Foot", "Bip01 R Foot"] {
            let up = w[skel.find(name).unwrap()].rot.rotate(Vec3::UP);
            assert!(up.dot(normal) > 0.999, "{name}: {up:?}");
        }
        assert!(out.board.rot.rotate(Vec3::UP).dot(normal) > 0.999);
    }

    #[test]
    fn a_flip_turns_the_board_but_not_the_feet_and_arms_rise_in_the_air() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let calm = solve(&rig, &skel, &skel.rest, &PoseInput::default()).unwrap();
        let input = PoseInput {
            airborne: true,
            board: BoardPose { roll: std::f32::consts::PI, yaw: 0.0, pitch: 0.0, lift: 6.0 },
            ..Default::default()
        };
        let air = solve(&rig, &skel, &skel.rest, &input).unwrap();
        assert!(air.board.rot.rotate(Vec3::UP).z < -0.99, "upside down mid-flip");
        let [l, _] = feet(&skel, &air);
        assert!((l.z - (DECK_TOP + 6.0 + AIR_TUCK + 8.0)).abs() < 0.5, "feet tucked over the deck: {l:?}");
        let hand_z = |o: &PoseOut| skel.world(&o.local)[skel.find("Bip01 L Forearm").unwrap()].pos.z;
        assert!(hand_z(&air) > hand_z(&calm) + 2.0, "{} vs {}", hand_z(&air), hand_z(&calm));
    }

    #[test]
    fn creatures_and_bad_input_are_refused_or_kept_finite() {
        let mut skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let bad = PoseInput { crouch: f32::NAN, lean: f32::INFINITY, normal: Vec3::new(f32::NAN, 0.0, 0.0), ..Default::default() };
        let out = solve(&rig, &skel, &skel.rest, &bad).unwrap();
        assert!(out.local.iter().all(|x| x.rot.is_finite() && x.pos.is_finite()));
        assert!(solve(&rig, &skel, &skel.rest[..3], &PoseInput::default()).is_none());
        skel.names[2] = "Bip01 L Leg".into();
        assert!(Rig::find(&skel).is_none());
    }
}
