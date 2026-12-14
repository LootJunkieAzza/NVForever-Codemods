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
/// The push: how far beside the board (toe side) the pushing foot meets the ground,
/// where along the board it lands and where it leaves, units.
pub const PUSH_SIDE: f32 = 15.0;
pub const PUSH_PLANT: f32 = 12.0;
pub const PUSH_END: f32 = -55.0;
/// How much of the stance turn the hips give up at the push's middle (they square up
/// to the way of travel), and how much they drop for it (0..1 of a crouch).
pub const PUSH_SQUARE: f32 = 0.35;
pub const PUSH_CROUCH: f32 = 0.4;
/// The push stance (`square` 1): how much of the side-on turn the hips give up (the
/// rider faces nearly straight down the board, as when pushing off), and where the
/// back foot waits on the ground between kicks (beside the board, along it).
pub const SQUARE_TURN: f32 = 0.85;
pub const READY_ALONG: f32 = -4.0;
/// Getting on: how high the front foot lifts as it steps onto the deck, units.
pub const STEP_LIFT: f32 = 12.0;
/// The fall: down flat on the back, arms out on the ground; the hips' height over the
/// ground and how far behind the feet' line, the lean back (radians), how far ahead the
/// feet land and how far apart, the chest and head curling up a little.
pub const FALL_SIT: f32 = 9.0;
pub const FALL_BACK: f32 = 8.0;
pub const FALL_LEAN: f32 = 1.4;
pub const FALL_FEET: f32 = 36.0;
pub const FALL_SPREAD: f32 = 11.0;
pub const FALL_CURL: f32 = 0.2;
pub const FALL_NOD: f32 = 0.25;
/// How much of that turn the chest and head take back to look ahead.
pub const SPINE_RETURN: f32 = 0.35;
pub const HEAD_RETURN: f32 = 0.3;
/// How far a full crouch drops the hips, units (~33 cm); some bend is always kept.
pub const CROUCH_DROP: f32 = 23.0;
pub const STAND_BEND: f32 = 3.5;
/// The feet's small gap over the deck in the air (the tuck lifts the board with them), units.
pub const AIR_TUCK: f32 = 2.0;
/// The legs never fold past this share of their length (hip to ankle), on the ground
/// or in the air: when the board comes up under a body that lags it, the hips rise
/// with it instead of the knees jutting out.
pub const MIN_LEG_REACH: f32 = 0.5;
/// Arms: how far below level they hang, radians, calm and at full balance.
pub const ARM_DROP_CALM: f32 = 0.8;
pub const ARM_DROP_BALANCE: f32 = 0.2;
/// How far the arms reach in front of the body (toward the toes), as a share of their
/// reach along the board, and the elbows' bend calm and at full balance (radians).
pub const ARM_FORWARD: f32 = 0.25;
pub const ARM_BEND_CALM: f32 = 0.6;
pub const ARM_BEND_BALANCE: f32 = 0.45;
/// How much of the arms' turn is taken toward the balance pose.
pub const ARM_WEIGHT: f32 = 0.9;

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

    /// The lowest bone that is `a` or `b` or an ancestor of both.
    fn common_ancestor(&self, a: usize, b: usize) -> Option<usize> {
        let chain = |mut i: usize| {
            let mut out = vec![i];
            while let Some(p) = self.parent(i).filter(|&p| p < i) {
                out.push(p);
                i = p;
            }
            out
        };
        let up = chain(b);
        chain(a).into_iter().find(|i| up.contains(i))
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
    /// The lowest bone carrying both the spine and the thighs: turning it turns the
    /// whole body (on the game's skeletons the spine need not hang under the pelvis).
    hips: usize,
    /// The spine's base: the upper body bends forward here.
    spine: Option<usize>,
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
        let pelvis = skel.find("Bip01 Pelvis")?;
        let legs = [leg("L")?, leg("R")?];
        let spine = skel.find("Bip01 Spine").or_else(|| skel.find("Bip01 Spine1"));
        let spine_base = spine;
        let mut hips = pelvis;
        for b in [Some(legs[0].thigh), Some(legs[1].thigh), spine].into_iter().flatten() {
            hips = skel.common_ancestor(hips, b).unwrap_or(hips);
        }
        // Never the skeleton's root (the actor's place in the world).
        if skel.parent(hips).is_none() {
            hips = pelvis;
        }
        Some(Rig {
            hips,
            spine: spine_base,
            chest: skel.find("Bip01 Spine2").or_else(|| skel.find("Bip01 Spine1")),
            head: skel.find("Bip01 Head"),
            legs,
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
    /// The push's phase: 0 none, else 0..1 through one push of the back foot.
    pub push: f32,
    /// The head's extra turn toward where the rider is going, radians.
    pub look: f32,
    /// Extra drop of the hips, units (negative: taller), for bumps and the pop.
    pub bob: f32,
    /// Where the board's ground point is, in model space: the drawn body may lag
    /// the board (the engine smooths it), and the feet go where the board is.
    pub deck_at: Vec3,
    /// The upper body's forward bend at the waist, radians (toward the toes).
    pub torso: f32,
    /// The arms' rise: 0 hanging calm .. 1 out level for balance (a little past on a pop).
    pub arms: f32,
    /// The arms' swing about the body, radians (with the push and the carve).
    pub arm_swing: f32,
    /// The head's nod down toward the board, radians.
    pub head_down: f32,
    /// The shoulders' twist against the board's own turn, radians.
    pub twist: f32,
    /// 0 side-on (riding) .. 1 facing down the board with the back foot on the ground
    /// (starting off and pushing).
    pub square: f32,
    /// 0 the calm standing pose (the game's own) .. 1 the rider's: getting on (the
    /// front foot steps up onto the deck on the way) and off.
    pub blend: f32,
    /// 0 .. 1 toward lying fallen on the ground (a bail), over everything else.
    pub fallen: f32,
}

impl Default for PoseInput {
    fn default() -> Self {
        Self {
            crouch: 0.0,
            lean: 0.0,
            board: BoardPose::default(),
            normal: Vec3::UP,
            airborne: false,
            regular: true,
            push: 0.0,
            look: 0.0,
            bob: 0.0,
            deck_at: Vec3::ZERO,
            torso: 0.0,
            arms: 0.3,
            arm_swing: 0.0,
            head_down: 0.0,
            twist: 0.0,
            square: 0.0,
            blend: 1.0,
            fallen: 0.0,
        }
    }
}

impl PoseInput {
    const FIELDS: usize = 25;

    /// The input as bytes, to hand from the gameplay tier to the visual tier (the
    /// engine runs them as separate instances; little-endian f32s).
    pub fn to_bytes(&self) -> Vec<u8> {
        let b = self.board;
        let n = self.normal;
        let flag = |v: bool| if v { 1.0 } else { 0.0 };
        [
            self.crouch, self.lean, b.roll, b.yaw, b.pitch, b.lift, n.x, n.y, n.z,
            flag(self.airborne), flag(self.regular), self.push, self.look, self.bob,
            self.deck_at.x, self.deck_at.y, self.deck_at.z,
            self.torso, self.arms, self.arm_swing, self.head_down, self.twist, self.square,
            self.blend, self.fallen,
        ]
        .iter()
        .flat_map(|f| f.to_le_bytes())
        .collect()
    }

    /// Bytes from [`PoseInput::to_bytes`]; none for any other length (an empty
    /// buffer: no pose).
    pub fn from_bytes(bytes: &[u8]) -> Option<PoseInput> {
        if bytes.len() != Self::FIELDS * 4 {
            return None;
        }
        let f: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        Some(PoseInput {
            crouch: f[0],
            lean: f[1],
            board: BoardPose { roll: f[2], yaw: f[3], pitch: f[4], lift: f[5] },
            normal: Vec3::new(f[6], f[7], f[8]),
            airborne: f[9] > 0.5,
            regular: f[10] > 0.5,
            push: f[11],
            look: f[12],
            bob: f[13],
            deck_at: Vec3::new(f[14], f[15], f[16]),
            torso: f[17],
            arms: f[18],
            arm_swing: f[19],
            head_down: f[20],
            twist: f[21],
            square: f[22],
            blend: f[23],
            fallen: f[24],
        })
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
    let on = finite_or(input.blend, 1.0).clamp(0.0, 1.0);
    let fallen = finite_or(input.fallen, 0.0).clamp(0.0, 1.0);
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
    let deck_at = if input.deck_at.is_finite() && input.deck_at.length() < 80.0 { input.deck_at } else { Vec3::ZERO };
    let deck_mid = deck_at + Vec3::UP * DECK_TOP + Vec3::UP * lift;
    let trick = Quat::from_axis_angle(Vec3::UP, finite_or(input.board.yaw, 0.0))
        * Quat::from_axis_angle(travel, finite_or(input.board.roll, 0.0));
    let board = Xf { rot: (deck_frame * trick).normalized(), pos: deck_mid };

    // The push, on the ground only: 0 none, its strength peaks mid-push.
    let push = if input.airborne { 0.0 } else { finite_or(input.push, 0.0).clamp(0.0, 1.0) };
    let push_w = if push > 0.0 { (std::f32::consts::PI * push).sin() } else { 0.0 };

    // Hips: turned to the board's side (squaring up mid-push), dropped, leaned.
    let side_turn = if input.regular { -STANCE_TURN } else { STANCE_TURN };
    let square = finite_or(input.square, 0.0).clamp(0.0, 1.0);
    let stance = side_turn * (1.0 - PUSH_SQUARE * push_w) * (1.0 - SQUARE_TURN * square);
    let turn = Quat::from_axis_angle(Vec3::UP, stance);
    let lean_q = Quat::from_axis_angle(travel, lean);
    let p = rig.hips;
    let crouch = (crouch + PUSH_CROUCH * push_w).min(1.0);
    let drop = STAND_BEND + crouch * CROUCH_DROP + finite_or(input.bob, 0.0).clamp(-6.0, 12.0);
    // Over the board: the drawn body may lag the board (the engine smooths it), and the
    // hips stay over its middle, across and along it, as the feet do.
    let mut hips_at = world[p].pos - Vec3::UP * drop + Vec3::new(deck_at.x, deck_at.y, 0.0);
    // Keep the legs from folding too far: the hip joints stay this high over the ankles.
    let tuck = if input.airborne { AIR_TUCK } else { 0.0 };
    if let Some(leg) = rig.legs.first() {
        let len = (world[leg.calf].pos - world[leg.thigh].pos).length() + (world[leg.foot].pos - world[leg.calf].pos).length();
        let hip_below_root = world[p].pos.z - world[leg.thigh].pos.z;
        let ankle_z = deck_mid.z + tuck + leg.ankle;
        let lowest = ankle_z + MIN_LEG_REACH * len + hip_below_root;
        if hips_at.z < lowest {
            hips_at.z = lowest;
        }
    }
    let hips = Xf { rot: (lean_q * turn * world[p].rot).normalized(), pos: hips_at };
    set_world(skel, &mut local, &mut world, p, hips);

    // The upper body bends forward at the waist, toward the toes.
    let fwd = turn.rotate(travel);
    let bend_axis = Vec3::UP.cross(fwd).normalized_or(Vec3::new(1.0, 0.0, 0.0));
    if let Some(sp) = rig.spine {
        let bend = finite_or(input.torso, 0.0).clamp(-0.2, 0.9);
        let w = Xf { rot: (Quat::from_axis_angle(bend_axis, bend) * world[sp].rot).normalized(), pos: world[sp].pos };
        set_world(skel, &mut local, &mut world, sp, w);
    }

    // Chest and head take some of the turn back; the shoulders twist against the board.
    if let Some(c) = rig.chest {
        let twist = finite_or(input.twist, 0.0).clamp(-0.6, 0.6);
        let back = Quat::from_axis_angle(Vec3::UP, -stance * SPINE_RETURN + twist);
        let w = Xf { rot: (back * world[c].rot).normalized(), pos: world[c].pos };
        set_world(skel, &mut local, &mut world, c, w);
    }
    if let Some(h) = rig.head {
        let look = finite_or(input.look, 0.0).clamp(-0.6, 0.6);
        let back = Quat::from_axis_angle(Vec3::UP, -stance * HEAD_RETURN - look);
        // Nod toward the board, about the head's own side axis.
        let head_fwd = (back * Quat::from_axis_angle(Vec3::UP, stance)).rotate(travel);
        let nod_axis = Vec3::UP.cross(head_fwd).normalized_or(bend_axis);
        let nod = Quat::from_axis_angle(nod_axis, finite_or(input.head_down, 0.0).clamp(-0.3, 0.8));
        let w = Xf { rot: (nod * back * world[h].rot).normalized(), pos: world[h].pos };
        set_world(skel, &mut local, &mut world, h, w);
    }

    // Feet on the deck: the front foot toward the nose; mid-push the back foot steps
    // off to the toe side, drives back along the ground and steps on again.
    let facing = turn.rotate(travel);
    let toe = Quat::from_axis_angle(Vec3::UP, side_turn).rotate(travel);
    let mut front_goal = None;
    for (side, leg) in rig.legs.iter().enumerate() {
        let front = (side == 0) == input.regular;
        let along = if front { FOOT_FROM_MIDDLE } else { -FOOT_FROM_MIDDLE };
        let mut sole = deck_mid + deck_frame.rotate(travel * along) + Vec3::UP * tuck;
        if !front {
            // Squared up, the back foot waits on the ground beside the board.
            let rest = sole - deck_at;
            let rest = rest + (on_ground(toe * PUSH_SIDE + travel * READY_ALONG, normal) - rest) * square;
            sole = deck_at + if push > 0.0 { push_sole(push, rest, toe, normal) } else { rest };
        }
        let target = sole + deck_frame.rotate(Vec3::UP) * leg.ankle;
        if front {
            front_goal = Some((side, target));
        }
        // Knees toward the toes; in the air up toward the chest as well.
        let pole = facing + if input.airborne { Vec3::UP * 0.6 } else { Vec3::ZERO };
        two_bone_ik(skel, &mut local, &mut world, leg, target, pole);
        // Sole flat on the deck.
        let f = leg.foot;
        let up_now = world[f].rot.rotate(leg.sole_up);
        let flat = Quat::from_to(up_now, deck_frame.rotate(Vec3::UP));
        let w = Xf { rot: (flat * world[f].rot).normalized(), pos: world[f].pos };
        set_world(skel, &mut local, &mut world, f, w);
    }

    // Arms out along the board for balance, raised and swung by the body's motion
    // (the input's rise and swing), elbows bent when calm and straighter when raised.
    let balance = finite_or(input.arms, 0.3).clamp(0.0, 1.4);
    let drop_angle = ARM_DROP_CALM + (ARM_DROP_BALANCE - ARM_DROP_CALM) * balance;
    let swing = Quat::from_axis_angle(Vec3::UP, finite_or(input.arm_swing, 0.0).clamp(-0.8, 0.8));
    for (side, arm) in rig.arms.iter().enumerate() {
        let Some(arm) = arm else { continue };
        let front = (side == 0) == input.regular;
        let out = if front { travel } else { -travel };
        let want = swing.rotate((out * drop_angle.cos() - Vec3::UP * drop_angle.sin() + facing * ARM_FORWARD).normalized_or(out));
        let u = arm.upper;
        let now = world[arm.forearm].pos - world[u].pos;
        let turn_arm = Quat::IDENTITY.nlerp(Quat::from_to(now, want), ARM_WEIGHT);
        let w = Xf { rot: (turn_arm * world[u].rot).normalized(), pos: world[u].pos };
        set_world(skel, &mut local, &mut world, u, w);
        // The elbow bends toward the front of the body.
        let f = arm.forearm;
        let elbow_axis = want.cross(facing).normalized_or(bend_axis);
        let bend = (ARM_BEND_CALM - (ARM_BEND_CALM - ARM_BEND_BALANCE) * balance.min(1.0)) * if front { -1.0 } else { 1.0 };
        let w = Xf { rot: (Quat::from_axis_angle(elbow_axis, bend) * world[f].rot).normalized(), pos: world[f].pos };
        set_world(skel, &mut local, &mut world, f, w);
    }

    // Getting on and off: from the calm stance; a fall: over all of it.
    if on < 1.0 {
        local = mix_pose(base, &local, ease(on));
        // The front foot steps from where it stands up and onto the deck.
        if let Some((side, goal)) = front_goal {
            let leg = &rig.legs[side];
            let from = skel.world(base)[leg.foot].pos;
            let mut world = skel.world(&local);
            let at = from + (goal - from) * ease(on) + Vec3::UP * ((std::f32::consts::PI * on).sin() * STEP_LIFT);
            two_bone_ik(skel, &mut local, &mut world, leg, at, facing + Vec3::UP * 0.3);
        }
    }
    if fallen > 0.0 {
        let fall = fall_pose(rig, skel, base);
        local = mix_pose(&local, &fall, ease(fallen));
    }
    if local.iter().any(|x| !x.rot.is_finite() || !x.pos.is_finite()) {
        return None;
    }
    Some(PoseOut { local, board })
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Each bone part way from `a` to `b` (both local poses of one skeleton).
fn mix_pose(a: &[Xf], b: &[Xf], t: f32) -> Vec<Xf> {
    a.iter()
        .zip(b)
        .map(|(a, b)| Xf { rot: a.rot.nlerp(b.rot, t), pos: a.pos + (b.pos - a.pos) * t })
        .collect()
}

/// Fallen off: flat on the back, arms out on the ground, legs out ahead with the knees
/// up, the head lifted a little. In model space (+y the way the body
/// faces), built on `base` (the calm pose).
pub fn fall_pose(rig: &Rig, skel: &Skeleton, base: &[Xf]) -> Vec<Xf> {
    let mut local = base.to_vec();
    let mut world = skel.world(&local);
    let side = Vec3::new(1.0, 0.0, 0.0);
    let p = rig.hips;
    let back = Quat::from_axis_angle(side, FALL_LEAN);
    let at = Vec3::new(world[p].pos.x, world[p].pos.y - FALL_BACK, FALL_SIT);
    let hips = Xf { rot: (back * world[p].rot).normalized(), pos: at };
    set_world(skel, &mut local, &mut world, p, hips);
    for (bone, angle) in [(rig.chest, -FALL_CURL), (rig.head, -FALL_NOD)] {
        if let Some(b) = bone {
            let w = Xf { rot: (Quat::from_axis_angle(side, angle) * world[b].rot).normalized(), pos: world[b].pos };
            set_world(skel, &mut local, &mut world, b, w);
        }
    }
    for leg in &rig.legs {
        let x = if world[leg.thigh].pos.x < world[p].pos.x { -FALL_SPREAD } else { FALL_SPREAD };
        let target = Vec3::new(x, FALL_FEET, leg.ankle);
        two_bone_ik(skel, &mut local, &mut world, leg, target, Vec3::UP + Vec3::new(0.0, 0.3, 0.0));
        let f = leg.foot;
        let flat = Quat::from_to(world[f].rot.rotate(leg.sole_up), Vec3::UP);
        let w = Xf { rot: (flat * world[f].rot).normalized(), pos: world[f].pos };
        set_world(skel, &mut local, &mut world, f, w);
    }
    for arm in rig.arms.iter().flatten() {
        let u = arm.upper;
        let x = if world[u].pos.x < world[p].pos.x { -1.0 } else { 1.0 };
        let want = Vec3::new(0.85 * x, -0.25, -0.45).normalized_or(-Vec3::UP);
        let now = world[arm.forearm].pos - world[u].pos;
        let w = Xf { rot: (Quat::from_to(now, want) * world[u].rot).normalized(), pos: world[u].pos };
        set_world(skel, &mut local, &mut world, u, w);
    }
    local
}

/// Where the pushing foot's sole is at phase `p` (0..1) of a push: from the deck down
/// to the ground beside the board, back along the ground, up onto the deck again.
/// `v` dropped onto the ground plane through the model's origin (the feet).
fn on_ground(v: Vec3, normal: Vec3) -> Vec3 {
    let z = -(normal.x * v.x + normal.y * v.y) / normal.z.max(0.3);
    Vec3::new(v.x, v.y, z)
}

fn push_sole(p: f32, deck: Vec3, toe: Vec3, normal: Vec3) -> Vec3 {
    let travel = Vec3::new(0.0, 1.0, 0.0);
    let plant = on_ground(toe * PUSH_SIDE + travel * PUSH_PLANT, normal);
    let end = on_ground(toe * (PUSH_SIDE - 2.0) + travel * PUSH_END, normal);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let arc = |t: f32, h: f32| Vec3::UP * ((std::f32::consts::PI * t).sin() * h);
    let mix = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
    if p < 0.25 {
        let t = p / 0.25;
        mix(deck, plant, ease(t)) + arc(t, 6.0)
    } else if p < 0.65 {
        mix(plant, end, (p - 0.25) / 0.4)
    } else {
        let t = (p - 0.65) / 0.35;
        mix(end, deck, ease(t)) + arc(t, 9.0)
    }
}

fn finite_or(v: f32, or: f32) -> f32 {
    if v.is_finite() {
        v
    } else {
        or
    }
}

/// Put bone `i` at model-space `w` and refresh every model-space transform after it.
fn set_world(skel: &Skeleton, local: &mut [Xf], world: &mut [Xf], i: usize, w: Xf) {
    local[i] = skel.local_of(world, i, w);
    // Bones come after their parents: only `i` and later ones can move.
    for j in i..local.len() {
        world[j] = match skel.parent(j).filter(|&p| p < j) {
            Some(p) => world[p].then(local[j]),
            None => local[j],
        };
    }
}

/// Bend the leg so the foot bone reaches `target` (or as near as the leg allows),
/// the knee toward `pole`.
fn two_bone_ik(skel: &Skeleton, local: &mut [Xf], world: &mut [Xf], leg: &Leg, target: Vec3, pole: Vec3) {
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
        let pelvis = w[rig.hips].pos;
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
            arms: 0.95,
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
    fn mid_push_the_back_foot_is_on_the_ground_beside_the_board_and_the_front_stays() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let out = solve(&rig, &skel, &skel.rest, &PoseInput { push: 0.45, ..Default::default() }).unwrap();
        let [l, r] = feet(&skel, &out);
        // Regular: the right (back) foot pushes, on the toe side (+x), its sole on the ground.
        assert!(r.z < 8.0 + 1.0 && r.x > PUSH_SIDE - 4.0, "back foot {r:?}");
        assert!((l.y - FOOT_FROM_MIDDLE).abs() < 1.0 && l.z > DECK_TOP + 7.0, "front foot {l:?}");
        let done = solve(&rig, &skel, &skel.rest, &PoseInput { push: 1.0, ..Default::default() }).unwrap();
        let [_, r] = feet(&skel, &done);
        assert!((r - Vec3::new(0.0, -FOOT_FROM_MIDDLE, DECK_TOP + 8.0)).length() < 0.5, "back on the deck {r:?}");
    }

    #[test]
    fn squared_up_the_body_faces_down_the_board_and_the_back_foot_waits_on_the_ground() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let out = solve(&rig, &skel, &skel.rest, &PoseInput { square: 1.0, ..Default::default() }).unwrap();
        let w = skel.world(&out.local);
        let hips = w[skel.find("Bip01 R Thigh").unwrap()].pos - w[skel.find("Bip01 L Thigh").unwrap()].pos;
        // Facing +y: the hip line runs across the board (x), not along it.
        assert!(hips.x.abs() > hips.y.abs() * 3.0, "{hips:?}");
        let [l, r] = feet(&skel, &out);
        assert!((l.y - FOOT_FROM_MIDDLE).abs() < 1.0 && l.z > DECK_TOP + 7.0, "front foot on the deck {l:?}");
        assert!(r.z < 8.0 + 1.0 && (r.x - PUSH_SIDE).abs() < 1.0, "back foot on the ground beside {r:?}");
        // A push from there kicks back along the ground and comes back to wait.
        let mid = solve(&rig, &skel, &skel.rest, &PoseInput { square: 1.0, push: 0.5, ..Default::default() }).unwrap();
        let [_, rm] = feet(&skel, &mid);
        assert!(rm.y < r.y - 10.0 && rm.z < 9.0, "kicking back {rm:?}");
    }

    #[test]
    fn getting_on_starts_from_the_calm_pose_and_lifts_the_front_foot_on_the_way() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let off = solve(&rig, &skel, &skel.rest, &PoseInput { blend: 0.0, ..Default::default() }).unwrap();
        for (a, b) in off.local.iter().zip(&skel.rest) {
            let same = |v: Vec3| a.rot.rotate(v).dot(b.rot.rotate(v)) > 0.9999;
            assert!((a.pos - b.pos).length() < 1e-3 && same(Vec3::UP) && same(Vec3::new(0.0, 1.0, 0.0)));
        }
        let full = solve(&rig, &skel, &skel.rest, &PoseInput::default()).unwrap();
        let half = solve(&rig, &skel, &skel.rest, &PoseInput { blend: 0.5, ..Default::default() }).unwrap();
        let [lf, _] = feet(&skel, &full);
        let [lh, _] = feet(&skel, &half);
        assert!(lh.z > lf.z + 2.0, "the front foot is up mid-step: {lh:?} vs {lf:?}");
    }

    #[test]
    fn fallen_the_hips_sit_low_and_back_and_the_feet_rest_ahead_on_the_ground() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let out = solve(&rig, &skel, &skel.rest, &PoseInput { fallen: 1.0, ..Default::default() }).unwrap();
        let w = skel.world(&out.local);
        let pelvis = w[rig.hips].pos;
        assert!((pelvis.z - FALL_SIT).abs() < 0.5 && pelvis.y < -FALL_BACK + 0.5, "{pelvis:?}");
        let [l, r] = feet(&skel, &out);
        for f in [l, r] {
            assert!(f.y > pelvis.y + 20.0 && f.z < 12.0, "a foot out ahead on the ground: {f:?}");
        }
        assert!(l.x < r.x - 10.0, "apart: {l:?} {r:?}");
    }

    #[test]
    fn the_input_survives_its_bytes_and_other_lengths_are_none() {
        let input = PoseInput {
            crouch: 0.4,
            lean: -0.2,
            board: BoardPose { roll: 1.0, yaw: 2.0, pitch: 0.3, lift: 5.0 },
            normal: Vec3::new(0.1, 0.0, 0.99),
            airborne: true,
            regular: true,
            push: 0.6,
            look: 0.1,
            bob: -2.0,
            deck_at: Vec3::new(1.0, -2.0, 3.0),
            torso: 0.3,
            arms: 0.8,
            arm_swing: -0.1,
            head_down: 0.2,
            twist: 0.05,
            square: 0.7,
            blend: 0.5,
            fallen: 0.25,
        };
        assert_eq!(PoseInput::from_bytes(&input.to_bytes()), Some(input));
        assert_eq!(PoseInput::from_bytes(&[]), None);
        assert_eq!(PoseInput::from_bytes(&[0; 7]), None);
    }

    #[test]
    fn the_body_turns_side_on_when_the_spine_does_not_hang_under_the_pelvis() {
        // A skeleton where the spine and the pelvis are siblings under a hips bone.
        let bones: &[(&str, i32, [f32; 3])] = &[
            ("Scene Root", -1, [0.0, 0.0, 0.0]),
            ("Bip01", 0, [0.0, 0.0, 96.0]),
            ("Bip01 Pelvis", 1, [0.0, 0.0, 0.0]),
            ("Bip01 L Thigh", 2, [-9.0, 0.0, 0.0]),
            ("Bip01 L Calf", 3, [0.0, 0.0, -45.0]),
            ("Bip01 L Foot", 4, [0.0, 0.0, -43.0]),
            ("Bip01 R Thigh", 2, [9.0, 0.0, 0.0]),
            ("Bip01 R Calf", 6, [0.0, 0.0, -45.0]),
            ("Bip01 R Foot", 7, [0.0, 0.0, -43.0]),
            ("Bip01 Spine", 1, [0.0, 0.0, 10.0]),
            ("Bip01 Spine2", 9, [0.0, 0.0, 25.0]),
            ("Bip01 L Clavicle", 10, [-10.0, 0.0, 10.0]),
            ("Bip01 R Clavicle", 10, [10.0, 0.0, 10.0]),
        ];
        let skel = Skeleton {
            names: bones.iter().map(|b| b.0.to_string()).collect(),
            parents: bones.iter().map(|b| b.1).collect(),
            rest: bones.iter().map(|b| Xf { rot: Quat::IDENTITY, pos: Vec3::new(b.2[0], b.2[1], b.2[2]) }).collect(),
        };
        let rig = Rig::find(&skel).unwrap();
        assert_eq!(skel.names[rig.hips], "Bip01");
        let out = solve(&rig, &skel, &skel.rest, &PoseInput::default()).unwrap();
        let w = skel.world(&out.local);
        let shoulders = w[12].pos - w[11].pos;
        // Square (along x) standing; side-on, the shoulder line runs mostly along the board (y).
        assert!(shoulders.y.abs() > shoulders.x.abs(), "{shoulders:?}");
    }

    #[test]
    fn the_feet_reach_the_board_where_it_is_when_the_body_lags() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let input = PoseInput { deck_at: Vec3::new(0.0, 0.0, 12.0), ..Default::default() };
        let out = solve(&rig, &skel, &skel.rest, &input).unwrap();
        let [l, _] = feet(&skel, &out);
        assert!((l.z - (12.0 + DECK_TOP + 8.0)).abs() < 0.5, "{l:?}");
        assert!((out.board.pos.z - (12.0 + DECK_TOP)).abs() < 1e-3);
    }

    #[test]
    fn the_torso_bends_toward_the_toes_and_the_arms_rise_with_the_input() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let chest = |o: &PoseOut| skel.world(&o.local)[skel.find("Bip01 Spine2").unwrap()].pos;
        let fore = |o: &PoseOut| skel.world(&o.local)[skel.find("Bip01 L Forearm").unwrap()].pos.z;
        let upright = solve(&rig, &skel, &skel.rest, &PoseInput::default()).unwrap();
        let bent = solve(&rig, &skel, &skel.rest, &PoseInput { torso: 0.5, ..Default::default() }).unwrap();
        // Regular rides facing +x: the chest moves that way.
        assert!(chest(&bent).x > chest(&upright).x + 5.0, "{:?} {:?}", chest(&bent), chest(&upright));
        let raised = solve(&rig, &skel, &skel.rest, &PoseInput { arms: 1.0, ..Default::default() }).unwrap();
        assert!(fore(&raised) > fore(&upright) + 2.0);
    }

    #[test]
    fn a_board_high_under_the_body_lifts_the_hips_instead_of_folding_the_legs() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        // The board 40 units up: the drawn body lags far below it.
        let input = PoseInput { airborne: true, deck_at: Vec3::new(0.0, 0.0, 40.0), ..Default::default() };
        let out = solve(&rig, &skel, &skel.rest, &input).unwrap();
        let w = skel.world(&out.local);
        for (t, f) in [("Bip01 L Thigh", "Bip01 L Foot"), ("Bip01 R Thigh", "Bip01 R Foot")] {
            let reach = (w[skel.find(t).unwrap()].pos - w[skel.find(f).unwrap()].pos).length();
            assert!(reach >= MIN_LEG_REACH * 88.0 - 0.5, "{t}: {reach}");
        }
        let [l, _] = feet(&skel, &out);
        assert!((l.z - (40.0 + DECK_TOP + AIR_TUCK + 8.0)).abs() < 0.5, "feet still on the board: {l:?}");
    }

    #[test]
    fn the_hips_stay_over_the_board_when_the_body_lags_it() {
        let skel = skeleton();
        let rig = Rig::find(&skel).unwrap();
        let input = PoseInput { deck_at: Vec3::new(6.0, -9.0, 0.0), ..Default::default() };
        let out = solve(&rig, &skel, &skel.rest, &input).unwrap();
        let w = skel.world(&out.local);
        let hips = w[rig.hips].pos;
        assert!((hips.x - 6.0).abs() < 0.5 && (hips.y + 9.0).abs() < 0.5, "{hips:?}");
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
