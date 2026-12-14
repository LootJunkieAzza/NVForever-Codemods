// SPDX-License-Identifier: MIT OR Apache-2.0
//! Skate: the code mod. A thin adapter between the engine and `skate-core`, which holds
//! all the riding, trick and bail logic. Each frame it reads the controls and the
//! player's ground contact, steps the rider, and hands the result back to the engine:
//! the player's velocity and facing, the board model's place and the sounds. Each
//! drawn frame (the visual tick) it poses the rider's whole body through
//! `visual-bones`: skate-core's body animator and solver (side-on hips, a springy
//! crouch, carve lean, the push stroke, head and arms, both feet on the deck) on top of
//! the player's own calm standing pose, taken while the player last stood still.

use std::cell::RefCell;

use nvforever_codemod::events::{self, Filter, Kind};
use nvforever_codemod::types::{Quat as WQuat, Transform, Vec3 as WVec3};
use nvforever_codemod::v02::{
    audio_3d, events_v02, input_camera, physics_movement, spatial_query, vfx_render, AxisKind, BlendMode,
    CameraLayerPatch, EventKindV02, EventV02, LayerSpec, MeshInstanceSpec, OwnedHandle,
    SoundSource,
};
use nvforever_codemod::v03::{pad_input, player_facing, visual_share, CodeModV03, PadAxisKind, PadStick};
use nvforever_codemod::visual_bones;
use nvforever_codemod::script::{self, CallCtx, ParamType};
use nvforever_codemod::types::{ErrorCode, Value};
use nvforever_codemod::{export_codemod_v03, log, refs, Event};
use skate_core::body::{Body, Moment};
use skate_core::loose::Loose;
use skate_core::gesture::{Side, TrickKind};
use skate_core::pose::{self, PoseInput, Rig, Xf};
use skate_core::quat::Quat;
use skate_core::ride::{Ground, RideControls};
use skate_core::rider::{Controls, Event as RiderEvent, Frame, Rider, State};
use skate_core::vec::Vec3;

const BOARD_MESH: &str = "assets/meshes/board.glb";
const CAMERA_LAYER: &str = "skate.camera";
/// The player's reference (the form id the visual stage takes).
const PLAYER_REF: u32 = 0x14;
/// The board model's wheels reach this far below its deck top (tools/make_assets.py).
const DECK_HEIGHT: f32 = 6.2;
/// The board model was built in game units: drawn at its own size.
const BOARD_SCALE: f32 = 1.0;
/// While rolling, a small downward speed keeps the player on the ground over crests;
/// the engine's collision stops it at the ground.
const STICK_DOWN: f32 = -160.0;
/// The engine's character speed limit; nothing faster is asked for.
const MAX_SPEED: f32 = 1500.0;

struct Sounds {
    roll: Option<OwnedHandle>,
    grind: Option<OwnedHandle>,
}

/// The console's demo run (`Skate_Demo`): a scripted ride that drives the same
/// controls a player does, to watch the mod or test it without hands on the controls.
#[derive(Clone, Copy, Debug, Default)]
struct Demo {
    t: f32,
    /// The next scripted trick to pop (index into `DEMO_TRICKS`).
    next: usize,
}

/// When the demo pops each trick, seconds after it starts, and which.
const DEMO_TRICKS: [(f32, TrickKind); 3] = [
    (3.0, TrickKind::Ollie),
    (5.5, TrickKind::Flip(Side::Toe)),
    (8.0, TrickKind::ShoveIt(Side::Heel)),
];
const DEMO_SECS: f32 = 10.5;

#[derive(Default)]
struct Riding {
    demo: Option<Demo>,
    fn_toggle: u32,
    fn_demo: u32,
    fn_film: u32,
    fn_trace: u32,
    /// The ground's normal under the board, smoothed (up until measured).
    ground_normal: Option<Vec3>,
    /// Skate_Trace: one log line a frame (time, height, speeds, state, board) for tests.
    trace: bool,
    trace_t: f32,
    /// The filmer's camera: beside the rider, as in a skate video (Skate_Film).
    film: bool,
    film_at: Option<Vec3>,
    rider: Option<Rider>,
    board: Option<OwnedHandle>,
    sounds: Option<Sounds>,
    /// What the last frame asked the engine for, compared with what it did.
    wanted: Option<Vec3>,
    /// The asked and the made moves, summed over the last ~0.1 s, and the time they
    /// cover: what the wall check compares (one frame's alone jitters).
    moves: (Vec3, Vec3, f32),
    /// Where the player was last frame (the made move is the position's change).
    prev_feet: Option<Vec3>,
    /// The move asked the frame before last: the engine makes a move a frame late.
    asked_before: Option<Vec3>,
    /// Seconds left of the last wall contact the engine reported (the wall check runs
    /// only then: a start or a frame the engine skipped is no wall).
    wall_seen: f32,
    /// The player's ground contact and velocity from the latest movement tick.
    grounded: bool,
    velocity: Vec3,
    feet: Vec3,
    /// The body over time, and this frame's pose for the visual tick (none: the
    /// game's own animation has the body).
    body: Body,
    pose: Option<PoseInput>,
    vis: Vis,
    /// Stepping off: the body's last moments with the board (it rolls on from under
    /// the feet), the heading kept and the player's speed running down.
    leaving: bool,
    leave_heading: f32,
    leave_vel: Vec3,
    /// The board loose from the feet (thrown on a bail, left rolling on stepping off),
    /// drawn here until the body is back on it.
    loose: Option<Loose>,
    /// Where the board was drawn last (deck top, rotation).
    board_at: (Vec3, Quat),
}

/// What the visual tick keeps: the skeleton's layout and calm pose, and which bones it
/// set this frame.
#[derive(Default)]
struct Vis {
    skel: Option<pose::Skeleton>,
    rig: Option<Rig>,
    /// The calm pose was taken standing still (else it is the first pose seen).
    calm: bool,
    posed: Vec<u32>,
    logged: bool,
    /// Each bone's own scale, kept from the calm pose.
    scales: Vec<f32>,
    /// The pelvis's index when the layout was read (a new skeleton moves it).
    pelvis: Option<u32>,
    since_capture: f32,
    capture: Option<Capture>,
    /// The bones the pose sets (see [`posed_bone`]).
    posed_bones: Vec<usize>,
    /// The calm pose was read with the hands down (no weapon held out): the rider is
    /// built on it. A pose read with a weapon out never replaces one that was.
    good: bool,
    /// Seconds riding while waiting for a calm pose with the hands down (the holster
    /// clip playing).
    waiting: f32,
}

/// The player slows to a stand this fast while stepping off (per second).
const LEAVE_STOP: f32 = 7.0;
/// The longest the rider waits for the hands to come down before posing anyway, s.
const HOLSTER_WAIT: f32 = 2.5;
/// A calm pose has its hands down when both are below the pelvis plus this, units.
const HANDS_DOWN: f32 = 12.0;
/// The board thrown on a bail: its share of the rider's speed, its kick up (units/s)
/// and its tumble (radians per second).
const THROW_SHARE: f32 = 0.9;
const THROW_UP: f32 = 140.0;
const THROW_SPIN: f32 = 13.0;
/// Controls kept from the game while on the board: walking, jumping and sneaking (the
/// same keys ride it), and drawing, firing and aiming the weapon (the hands are busy).
const TAKEN_CONTROLS: [&str; 9] = ["Forward", "Back", "Left", "Right", "Jump", "Sneak", "Attack", "ReadyItem", "Block"];

thread_local! {
    static STATE: RefCell<Riding> = RefCell::new(Riding::default());
}

fn v(w: WVec3) -> Vec3 {
    Vec3::new(w.x, w.y, w.z)
}

fn w(v: Vec3) -> WVec3 {
    WVec3 { x: v.x, y: v.y, z: v.z }
}

fn wq(q: Quat) -> WQuat {
    WQuat { x: q.x, y: q.y, z: q.z, w: q.w }
}

fn warn(what: &str, e: impl std::fmt::Debug) {
    log::write(log::Level::Warn, &format!("skate: {what}: {e:?}"));
}

fn info(msg: &str) {
    log::write(log::Level::Info, &format!("skate: {msg}"));
}

/// Register a control; a bind the player's game refuses is only logged.
fn action(name: &str, bind: &str) {
    if let Err(e) = input_camera::register_action(name, bind) {
        warn(&format!("bind {name} = {bind}"), e);
    }
}

fn pressed(name: &str) -> bool {
    input_camera::is_pressed(name)
}

/// The board's turn in the world: the deck's yaw to the rider's heading, then the
/// trick's own turn (pitch from the pop, yaw and roll from flips and shove-its) and the
/// slope under it. The board model lies along the world's north-south line with its
/// deck up, so its turn is the rider frame's.
fn board_rotation(heading: f32, board: skate_core::trick::BoardPose, normal: Vec3) -> Quat {
    let travel = Vec3::new(0.0, 1.0, 0.0);
    let yaw = Quat::from_axis_angle(Vec3::UP, -heading);
    let tilt = Quat::from_to(Vec3::UP, yaw.conjugate().rotate(normal));
    let pitch = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), board.pitch);
    let trick = Quat::from_axis_angle(Vec3::UP, board.yaw) * Quat::from_axis_angle(travel, board.roll);
    (yaw * tilt * pitch * trick).normalized()
}

fn mount(st: &mut Riding) {
    if st.leaving {
        finish_dismount(st);
    }
    let player = refs::player();
    // The hands go to the board: the weapon is put away (the game's holster clip).
    if let Err(e) = player_facing::put_weapon_away() {
        warn("weapon away", e);
    }
    st.loose = None;
    let feet = refs::position(player).map(v).unwrap_or(st.feet);
    let velocity = physics_movement::get_velocity(player).map(v).unwrap_or_default();
    let angle = refs::angle(player).map(v).unwrap_or_default();
    let flat = velocity.horizontal();
    // Moving: ride on the way the player moves. Standing: the way the player faces.
    let heading = if flat.length() > 30.0 { flat.heading() } else { angle.z };
    info(&format!(
        "on the board at ({:.0}, {:.0}, {:.0}), heading {:.2} rad (player angle z {:.2})",
        feet.x, feet.y, feet.z, heading, angle.z
    ));
    st.rider = Some(Rider::new(heading, flat, true));
    st.feet = feet;
    st.wanted = None;
    st.prev_feet = None;
    st.asked_before = None;
    st.moves = (Vec3::ZERO, Vec3::ZERO, 0.0);
    let spec = MeshInstanceSpec {
        asset: BOARD_MESH.into(),
        transform: Transform {
            translation: w(feet + Vec3::UP * DECK_HEIGHT),
            rotation: wq(board_rotation(heading, Default::default(), Vec3::UP)),
            scale: BOARD_SCALE,
        },
        tint: None,
        visible: true,
    };
    st.board = vfx_render::spawn_mesh_instance(&spec).map_err(|e| warn("board model", e)).ok();
    st.board_at = (feet + Vec3::UP * DECK_HEIGHT, board_rotation(heading, Default::default(), Vec3::UP));
    let roll = audio_3d::attach_sound_to_ref(
        &SoundSource::Asset("assets/sounds/roll.wav".into()),
        player,
        0.0,
        1.0,
        64.0,
        2400.0,
        true,
    )
    .map_err(|e| warn("rolling sound", e))
    .ok();
    let grind = audio_3d::attach_sound_to_ref(
        &SoundSource::Asset("assets/sounds/grind.wav".into()),
        player,
        0.0,
        1.0,
        64.0,
        2400.0,
        true,
    )
    .map_err(|e| warn("grinding sound", e))
    .ok();
    st.sounds = Some(Sounds { roll, grind });
    st.body = Body::default();
    orbit_camera();
}

/// The game's camera behind the rider, a little further back.
fn orbit_camera() {
    let camera = CameraLayerPatch {
        local_offset: None,
        world_target: None,
        override_pos: None,
        look_at: None,
        lock_player_movement: None,
        fov_offset: Some(4.0),
        fov_multiplier: None,
        roll_deg: None,
        trauma_shake: None,
        orbit_distance: Some(260.0),
        pitch_min_deg: None,
        pitch_max_deg: None,
    };
    if let Err(e) = input_camera::set_camera_layer(&LayerSpec::new(CAMERA_LAYER, 10, 1.0, BlendMode::Override), camera) {
        warn("camera", e);
    }
}

/// The filmer: beside the rider on the toe side and a little ahead, low, following
/// smoothly, aimed at the rider's middle.
fn film_camera(st: &mut Riding, heading: f32, dt: f32) {
    let along = Vec3::from_heading(heading);
    let toe = Vec3::from_heading(heading + std::f32::consts::FRAC_PI_2);
    let want = st.feet + toe * 230.0 + along * 70.0 + Vec3::UP * 60.0;
    let k = 1.0 - (-6.0 * dt).exp();
    let at = match st.film_at {
        Some(c) if c.is_finite() && (c - want).length() < 1500.0 => c + (want - c) * k,
        _ => want,
    };
    st.film_at = Some(at);
    let look = st.feet + Vec3::UP * 50.0;
    let patch = CameraLayerPatch {
        local_offset: None,
        world_target: None,
        override_pos: Some(w(at)),
        look_at: Some(w(look)),
        lock_player_movement: None,
        fov_offset: None,
        fov_multiplier: None,
        roll_deg: None,
        trauma_shake: None,
        orbit_distance: None,
        pitch_min_deg: None,
        pitch_max_deg: None,
    };
    if let Err(e) = input_camera::set_camera_layer(&LayerSpec::new(CAMERA_LAYER, 10, 1.0, BlendMode::Override), patch) {
        warn("camera", e);
    }
}

/// Step off: the body steps down over a moment while the board rolls on from under the
/// feet ([`leave_step`]); then [`finish_dismount`].
fn dismount(st: &mut Riding) {
    let Some(rider) = st.rider.as_ref() else {
        return;
    };
    if st.leaving {
        return;
    }
    st.leaving = true;
    st.demo = None;
    st.leave_heading = rider.ride.heading;
    let vel = rider.ride.velocity.horizontal();
    st.leave_vel = vel;
    if st.loose.is_none() {
        let (pos, rot) = st.board_at;
        st.loose = Some(Loose::new(pos, rot, vel, Vec3::ZERO));
    }
    if let Some(s) = st.sounds.take() {
        for h in [s.roll, s.grind].into_iter().flatten() {
            let _ = audio_3d::stop_sound(h);
        }
    }
    info("stepping off the board");
}

/// The body's last moments on the board, stepping off.
fn leave_step(st: &mut Riding, dt: f32) {
    for control in TAKEN_CONTROLS {
        let _ = input_camera::consume_control(control);
    }
    let player = refs::player();
    st.leave_vel = st.leave_vel * (-LEAVE_STOP * dt).exp();
    let _ = physics_movement::set_velocity(player, w(Vec3::new(st.leave_vel.x, st.leave_vel.y, STICK_DOWN)));
    let _ = player_facing::hold_facing(st.leave_heading);
    draw_loose_board(st, dt, None);
    let calm = Frame {
        displacement: Vec3::ZERO,
        facing: st.leave_heading,
        board: Default::default(),
        crouch: 0.0,
        lean: 0.0,
        normal: st.ground_normal.unwrap_or(Vec3::UP),
        speed: 0.0,
        events: Vec::new(),
    };
    let mut p = st.body.step_with(dt, &calm, false, false, 0.0, Moment::Leaving);
    p.deck_at = st.feet;
    st.pose = Some(p);
    publish_pose(st.pose);
    if st.body.off() {
        finish_dismount(st);
    }
}

/// The board loose from the feet, moved on by its own physics and drawn; `back_on`: the
/// deck under the feet and how far on the body is (the board slides back under them as
/// the rider steps on, then is held there again).
fn draw_loose_board(st: &mut Riding, dt: f32, back_on: Option<(Vec3, Quat, f32)>) {
    let Some(l) = st.loose.as_mut() else {
        return;
    };
    let mut world = |from: Vec3, to: Vec3| -> Option<Vec3> {
        match spatial_query::raycast(w(from), w(to)) {
            Ok(Some(h)) => Some(v(h.point)),
            _ => None,
        }
    };
    l.step(dt, &mut world);
    let (mut pos, mut rot) = (l.pos, l.rot);
    if let Some((deck, under, on)) = back_on {
        let t = on * on * (3.0 - 2.0 * on);
        pos = pos + (deck - pos) * t;
        rot = rot.nlerp(under, t);
        if on >= 1.0 {
            st.loose = None;
        }
    }
    st.board_at = (pos, rot);
    if let Some(b) = &st.board {
        let tf = Transform { translation: w(pos), rotation: wq(rot), scale: BOARD_SCALE };
        let _ = vfx_render::update_mesh_instance(*b, tf, true);
    }
}

fn finish_dismount(st: &mut Riding) {
    st.leaving = false;
    st.loose = None;
    if st.rider.take().is_none() {
        return;
    }
    if let Some(b) = st.board.take() {
        let _ = vfx_render::update_mesh_instance(b, hidden(), false);
    }
    if let Some(s) = st.sounds.take() {
        for h in [s.roll, s.grind].into_iter().flatten() {
            let _ = audio_3d::stop_sound(h);
        }
    }
    st.pose = None;
    publish_pose(None);
    let _ = input_camera::clear_camera_layer(CAMERA_LAYER);
    let _ = player_facing::release_facing();
    info("off the board");
}

/// The board thrown off on a bail: on with the rider's speed, kicked up, tumbling end
/// over end and a little round.
fn thrown_board(at: (Vec3, Quat), velocity: Vec3, heading: f32) -> Loose {
    let along = Vec3::from_heading(heading);
    let across = Vec3::new(along.y, -along.x, 0.0);
    let spin = (across * 0.8 + Vec3::UP * 0.6).normalized_or(across) * THROW_SPIN;
    Loose::new(at.0, at.1, velocity.horizontal() * THROW_SHARE + Vec3::UP * THROW_UP, spin)
}

fn hidden() -> Transform {
    Transform {
        translation: WVec3 { x: 0.0, y: 0.0, z: -100000.0 },
        rotation: WQuat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
        scale: BOARD_SCALE,
    }
}

fn one_shot(name: &str, at: Vec3, volume: f32, pitch: f32) {
    let src = SoundSource::Asset(format!("assets/sounds/{name}.wav"));
    if let Err(e) = audio_3d::play_sound_3d(&src, w(at), volume, pitch, 64.0, 2400.0) {
        warn(name, e);
    }
}

/// The keyboard's trick: the held modifier picks it, popped when the pop key is let go.
fn key_trick() -> TrickKind {
    if pressed("Skate_FlipToe") {
        TrickKind::Flip(Side::Toe)
    } else if pressed("Skate_FlipHeel") {
        TrickKind::Flip(Side::Heel)
    } else if pressed("Skate_ShoveToe") {
        TrickKind::ShoveIt(Side::Toe)
    } else if pressed("Skate_ShoveHeel") {
        TrickKind::ShoveIt(Side::Heel)
    } else {
        TrickKind::Ollie
    }
}

/// How long the wall check's sums remember, seconds.
const MOVE_WINDOW: f32 = 0.1;

/// Half the board's length, units: where the nose and tail rays fall.
const PROBE_ALONG: f32 = 30.0;
/// Half the board's width plus a little, units: the rail rays.
const PROBE_SIDE: f32 = 12.0;
/// How fast the measured slope is taken up, 1/s (smooths over the terrain's facets).
const NORMAL_RATE: f32 = 14.0;

/// The ground's slope under the board: four rays down at the nose, the tail and the two
/// rails give a plane; its normal, smoothed. In the air the board keeps the last one
/// and eases toward up.
fn ground_normal(feet: Vec3, heading: f32, airborne: bool, last: Option<Vec3>, dt: f32) -> Vec3 {
    let last = last.unwrap_or(Vec3::UP);
    let target = if airborne {
        Vec3::UP
    } else {
        let along = Vec3::from_heading(heading);
        let side = Vec3::from_heading(heading + std::f32::consts::FRAC_PI_2);
        let hit = |offset: Vec3| -> Option<Vec3> {
            let from = feet + offset + Vec3::UP * 40.0;
            let to = feet + offset - Vec3::UP * 60.0;
            match spatial_query::raycast(w(from), w(to)) {
                Ok(Some(h)) if h.hit_ref != Some(refs::player()) => Some(v(h.point)),
                _ => None,
            }
        };
        match (hit(along * PROBE_ALONG), hit(along * -PROBE_ALONG), hit(side * PROBE_SIDE), hit(side * -PROBE_SIDE)) {
            (Some(nose), Some(tail), Some(left), Some(right)) => {
                let n = (nose - tail).cross(left - right).normalized_or(Vec3::UP);
                let n = if n.z < 0.0 { n * -1.0 } else { n };
                // Steeper than the controller walks is a wall or a curb's face, not a slope.
                if n.z > 0.6 { n } else { last }
            }
            (Some(nose), Some(tail), _, _) => {
                let a = nose - tail;
                let n = a.cross(side).cross(a).normalized_or(Vec3::UP);
                let n = if n.z < 0.0 { n * -1.0 } else { n };
                if n.z > 0.6 { n } else { last }
            }
            _ => last,
        }
    };
    let k = 1.0 - (-NORMAL_RATE * dt).exp();
    (last + (target - last) * k).normalized_or(Vec3::UP)
}

fn frame(st: &mut Riding, dt: f32) {
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }
    let dt = dt.min(0.1);
    if st.rider.is_none() {
        return;
    }
    if let Ok(p) = refs::position(refs::player()) {
        st.feet = v(p);
    }
    if st.leaving {
        leave_step(st, dt);
        return;
    }
    let player = refs::player();
    // The player's live position: the movement tick's feet are not sent in the air.
    if let Ok(p) = refs::position(player) {
        st.feet = v(p);
    }
    let Some(rider) = st.rider.as_mut() else {
        return;
    };
    // The game's own walking, jumping and sneaking stay off while riding: the same keys
    // and stick steer, push and pop the board.
    for control in TAKEN_CONTROLS {
        let _ = input_camera::consume_control(control);
    }
    // How last frame's move went: a wall or a drop shows as a gap between asked and done.
    let made = st.prev_feet.map(|p| st.feet - p);
    st.prev_feet = Some(st.feet);
    let asked_now = st.wanted.take();
    // The engine makes an asked move a frame late: hold the made move to the shorter of
    // the last two asked, so speeding up never reads as running into something.
    // Until two frames have asked, nothing is judged (the first move is still on its way).
    let asked = match (asked_now, st.asked_before) {
        (Some(a), Some(b)) if b.horizontal().length() < a.horizontal().length() => Some(b),
        (Some(a), Some(_)) => Some(a),
        _ => None,
    };
    st.asked_before = asked_now;
    let touching = st.wall_seen > 0.0;
    st.wall_seen = (st.wall_seen - dt).max(0.0);
    if !touching {
        st.moves = (Vec3::ZERO, Vec3::ZERO, 0.0);
    }
    // On a line the rail's own corner touches the capsule: no wall check there.
    let touching = touching && rider.state != State::Grind;
    if let (Some(asked), Some(made), true) = (asked, made, touching) {
        // Put somewhere (a teleport, a load): start the sums again.
        if made.length() > 300.0 {
            st.moves = (Vec3::ZERO, Vec3::ZERO, 0.0);
        }
        let keep = (-dt / MOVE_WINDOW).exp();
        let (w0, a0, t0) = st.moves;
        st.moves = (w0 * keep + asked, a0 * keep + made, t0 * keep + dt);
        let (w_sum, a_sum, t_sum) = st.moves;
        // after_move compares the moves (displacements) over the window.
        for e in rider.after_move(w_sum, a_sum, t_sum) {
            if let RiderEvent::Bail(reason) = e {
                info(&format!("bail: {reason:?}"));
                one_shot("bail", st.feet, 1.0, 1.0);
                st.loose = Some(thrown_board(st.board_at, rider.ride.velocity, rider.ride.heading));
            }
        }
    }
    let move_x = input_camera::axis(AxisKind::MoveX);
    let move_y = input_camera::axis(AxisKind::MoveY);
    let mut controls = Controls {
        ride: RideControls { steer: move_x.clamp(-1.0, 1.0), push: move_y > 0.4, brake: move_y < -0.4 },
        ..Default::default()
    };
    if let Some(demo) = st.demo.as_mut() {
        demo.t += dt;
        // Push up to speed, carve gently right then left, then let it roll.
        let t = demo.t;
        controls.ride = RideControls {
            steer: if t < 2.0 { 0.0 } else { 0.35 * (t * 0.9).sin() },
            push: t < 2.5,
            brake: t > DEMO_SECS - 1.0,
        };
        if let Some(&(at, kind)) = DEMO_TRICKS.get(demo.next) {
            if t >= at {
                controls.key_trick = Some(kind);
                demo.next += 1;
            }
        }
        if t >= DEMO_SECS {
            info("demo: done");
            st.demo = None;
        }
    }
    if pad_input::pad_active() {
        controls.stick_samples = pad_input::stick_samples(PadStick::Right).iter().map(|s| [s.x, s.y]).collect();
        controls.stick_now = [pad_input::pad_axis(PadAxisKind::RightX), pad_input::pad_axis(PadAxisKind::RightY)];
    }
    if input_camera::just_released("Skate_Pop") {
        controls.key_trick = Some(key_trick());
    }
    let normal = ground_normal(st.feet, rider.ride.heading, rider.state != State::Rolling, st.ground_normal, dt);
    st.ground_normal = Some(normal);
    let ground = Ground { grounded: st.grounded, normal };
    let fall_speed = -rider.ride.velocity.z;
    // Rails and ledges: rays down into the static world.
    let mut world = |from: Vec3, to: Vec3| -> Option<Vec3> {
        match spatial_query::raycast(w(from), w(to)) {
            Ok(Some(h)) => Some(v(h.point)),
            _ => None,
        }
    };
    let out = rider.step_in(dt, &controls, ground, &mut world, st.feet);
    let state = rider.state;

    // Movement: the rider's speed, kept on the ground while rolling.
    let mut vel = out.displacement * (1.0 / dt);
    if state == State::Rolling && vel.z <= 0.0 {
        vel.z = STICK_DOWN;
    }
    if vel.length() > MAX_SPEED {
        vel = vel * (MAX_SPEED / vel.length());
    }
    if let Err(e) = physics_movement::set_velocity(player, w(vel)) {
        warn("velocity", e);
    }
    // The move asked of this frame (it is made before the next frame reads the position).
    st.wanted = Some(vel * dt);
    // The body faces along the board (the pose turns the hips side-on); while bailed
    // the look input has it.
    let _ = player_facing::hold_facing(out.facing);

    if st.trace {
        st.trace_t += dt;
        // In the air: what a lock scan sees under the board (rails and edges).
        let scan = if state == State::Air {
            let fwd = rider.ride.velocity.horizontal().normalized_or(Vec3::from_heading(rider.ride.heading));
            let across = Vec3::new(fwd.y, -fwd.x, 0.0);
            match skate_core::grind::scan(&mut world, st.feet, across, st.feet.z - 40.0, st.feet.z + 6.0) {
                Some(e) => format!("{:.0},{:.0},{:.1}{}", e.point.x, e.point.y, e.point.z, if e.narrow { "n" } else { "e" }),
                None => {
                    let hs: Vec<String> = (-4..=4)
                        .map(|i| {
                            let p = st.feet + across * (i as f32 * 6.0);
                            match spatial_query::raycast(w(Vec3::new(p.x, p.y, st.feet.z + 36.0)), w(Vec3::new(p.x, p.y, st.feet.z - 240.0))) {
                                Ok(Some(h)) => format!("{:.0}", h.point.z - st.feet.z),
                                _ => "x".into(),
                            }
                        })
                        .collect();
                    format!("none[{}]", hs.join("|"))
                }
            }
        } else {
            "-".into()
        };
        let ev: Vec<String> = out.events.iter().map(|e| format!("{e:?}")).collect();
        info(&format!(
            "trace t={:.4} dt={:.4} move_y={:.2} x={:.1} y={:.1} z={:.2} vz_engine={:.1} vz_ride={:.1} speed={:.0} grounded={} state={:?} roll={:.3} yaw={:.3} pitch={:.3} lift={:.2} nz={:.3} grind={} scan={} ev=[{}]",
            st.trace_t, dt, input_camera::axis(AxisKind::MoveY), st.feet.x, st.feet.y, st.feet.z, st.velocity.z, rider.ride.velocity.z,
            (rider.ride.velocity.x.hypot(rider.ride.velocity.y)), st.grounded, state,
            out.board.roll, out.board.yaw, out.board.pitch, out.board.lift, normal.z,
            rider.grind.map_or("-".to_string(), |g| format!("{:?}/{:.0}/{:.2}", g.kind, g.speed, g.balance)),
            scan,
            ev.join(",")
        ));
    }

    // The body's pose, handed to the visual tick (its own instance): on a bail it goes
    // down, gets up and steps back on.
    let moment = match state {
        State::Bailed { left } => Moment::Bailed { left },
        _ => Moment::Riding,
    };
    let mut p = st.body.step_with(dt, &out, state == State::Air, pressed("Skate_Pop"), fall_speed, moment);
    // The board's ground point in the world; the visual tick makes it model space.
    p.deck_at = st.feet;
    st.pose = Some(p);

    // The board under the feet.
    let heading = rider.ride.heading;
    // Drawn from the pose's board: the air tuck lifts it with the feet.
    let shown_board = st.pose.map_or(out.board, |p| p.board);
    let rot = board_rotation(heading, shown_board, out.normal);
    let deck = st.feet + Vec3::UP * (DECK_HEIGHT + shown_board.lift);
    let bailed = matches!(state, State::Bailed { .. });
    for e in &out.events {
        if let RiderEvent::Bail(_) = e {
            st.loose = Some(thrown_board(st.board_at, out.displacement * (1.0 / dt), heading));
        }
    }
    if st.loose.is_some() {
        // Thrown off, or sliding back under the feet as the rider steps on again.
        let back_on = (!bailed).then(|| (deck, rot, st.body.on()));
        draw_loose_board(st, dt, back_on);
    } else {
        st.board_at = (deck, rot);
        if let Some(b) = &st.board {
            let tf = Transform { translation: w(deck), rotation: wq(rot), scale: BOARD_SCALE };
            let _ = vfx_render::update_mesh_instance(*b, tf, true);
        }
    }

    publish_pose(st.pose);
    if st.film {
        film_camera(st, heading, dt);
    }

    // Sounds.
    for e in &out.events {
        match e {
            RiderEvent::Push => one_shot("push", st.feet, 0.7, 1.0),
            RiderEvent::Pop(p) => {
                info(&format!("pop: {:?}{}", p.kind, if p.nollie { " (nollie)" } else { "" }));
                one_shot("pop", deck, 0.9, 1.0);
            }
            RiderEvent::Landed { trick, nollie, air_time } => {
                info(&format!("landed {trick:?}{} after {air_time:.2} s", if *nollie { " (nollie)" } else { "" }));
                one_shot("land", deck, 1.0, 1.0);
            }
            RiderEvent::Bail(reason) => {
                info(&format!("bail: {reason:?}"));
                one_shot("bail", st.feet, 1.0, 1.0);
            }
            RiderEvent::Recovered => info("back on the board"),
            RiderEvent::GrindStart { kind, trick } => {
                info(&format!("grind: {kind:?} from {trick:?}"));
                one_shot("land", deck, 0.6, 1.2);
            }
            RiderEvent::GrindEnd { kind, secs, how } => {
                let how = how.map_or("popped off".to_string(), |h| format!("{h:?}"));
                info(&format!("grind over: {kind:?} after {secs:.2} s ({how})"));
            }
            RiderEvent::Crouch => {}
        }
    }
    if let Some(sounds) = &st.sounds {
        if let Some(h) = sounds.roll {
            let rolling = state == State::Rolling;
            let volume = if rolling { (out.speed / 600.0).clamp(0.0, 1.0) * 0.8 } else { 0.0 };
            let pitch = 0.8 + (out.speed / 1200.0).clamp(0.0, 0.6);
            let _ = audio_3d::update_sound(h, volume, pitch, None);
        }
        if let Some(h) = sounds.grind {
            let grinding = state == State::Grind;
            let volume = if grinding { 0.35 + (out.speed / 700.0).clamp(0.0, 0.5) } else { 0.0 };
            let pitch = 0.85 + (out.speed / 1500.0).clamp(0.0, 0.4);
            let _ = audio_3d::update_sound(h, volume, pitch, None);
        }
    }
}

/// Hand the pose to the visual tick; none: the game's animation has the body.
fn publish_pose(pose: Option<PoseInput>) {
    let bytes = pose.map(|p| p.to_bytes()).unwrap_or_default();
    match visual_share::publish(&bytes) {
        // The game is closing: nothing to hand over.
        Err(e) if e.code == ErrorCode::WrongStage => {}
        Err(e) => warn("pose to the visual tick", e),
        Ok(()) => {}
    }
}

fn xf(t: Transform) -> Xf {
    Xf { rot: Quat { x: t.rotation.x, y: t.rotation.y, z: t.rotation.z, w: t.rotation.w }, pos: v(t.translation) }
}

/// The skeleton as the solver takes it: in the actor's model space, so each root's
/// local transform (the actor's place in the world) is the identity.
fn model_skeleton(names: Vec<String>, parents: Vec<i32>, live: &[Transform]) -> pose::Skeleton {
    let rest = live
        .iter()
        .zip(&parents)
        .map(|(t, &p)| if p < 0 { Xf::default() } else { xf(*t) })
        .collect();
    pose::Skeleton { names, parents, rest }
}

/// Bones read per visual tick while taking the calm pose: the tick has about a
/// millisecond of wall time, and one overrun ends the visual tier for the session.
const CAPTURE_STEP: usize = 12;

/// A calm pose being read a few bones per tick.
struct Capture {
    names: Vec<String>,
    parents: Vec<i32>,
    live: Vec<Transform>,
    still: bool,
}

/// The bones the rider pose sets: the body's, not the fingers or extra nodes (which
/// keep the game's animation and cost nothing).
fn posed_bone(name: &str) -> bool {
    name.starts_with("Bip01") && !name.contains("Finger") && !name.contains("Xtra")
}

/// Both hands hang below the hips (no weapon held out, no fists up).
fn hands_down(skel: &pose::Skeleton) -> bool {
    let world = skel.world(&skel.rest);
    let Some(pelvis) = skel.find("Bip01 Pelvis").map(|i| world[i].pos.z) else {
        return true;
    };
    ["Bip01 L Hand", "Bip01 R Hand"]
        .iter()
        .all(|n| skel.find(n).is_none_or(|i| world[i].pos.z < pelvis + HANDS_DOWN))
}

/// Read some more of the calm pose; true once it is complete and installed.
fn capture_step(sk: &visual_bones::Skeleton, vis: &mut Vis, still: bool) -> bool {
    let cap = vis.capture.get_or_insert_with(|| {
        let names = sk.bone_names();
        Capture { parents: Vec::with_capacity(names.len()), live: Vec::with_capacity(names.len()), names, still }
    });
    cap.still &= still;
    let start = cap.live.len();
    let end = (start + CAPTURE_STEP).min(cap.names.len());
    for i in start..end {
        cap.live.push(sk.local_transform(i as u32));
        cap.parents.push(sk.parent(i as u32).map_or(-1, |p| p as i32));
    }
    if cap.live.len() < cap.names.len() {
        return false;
    }
    let cap = vis.capture.take().expect("capture in progress");
    let skel = model_skeleton(cap.names.clone(), cap.parents.clone(), &cap.live);
    let good = hands_down(&skel);
    if !good && vis.good {
        // A weapon held out: keep the calm pose read with the hands down.
        vis.since_capture = 0.0;
        return true;
    }
    vis.good = good;
    vis.scales = cap.live.iter().map(|t| t.scale).collect();
    vis.posed_bones = cap.names.iter().enumerate().filter(|(_, n)| posed_bone(n)).map(|(i, _)| i).collect();
    vis.rig = Rig::find(&skel);
    vis.pelvis = sk.bone("Bip01 Pelvis");
    vis.skel = Some(skel);
    vis.calm = cap.still;
    vis.since_capture = 0.0;
    true
}

/// The visual tick: pose the rider's body, or hand it back to the game's animation.
/// Each tick does a small, steady amount of work (see [`CAPTURE_STEP`]).
fn visual(st: &mut Riding, dt: f32) {
    let Ok(sk) = visual_bones::skeleton_of(PLAYER_REF) else {
        return;
    };
    let vis = &mut st.vis;
    let new_skeleton = vis.skel.is_some() && sk.bone("Bip01 Pelvis") != vis.pelvis;
    if new_skeleton {
        vis.skel = None;
        vis.rig = None;
        vis.capture = None;
        vis.posed.clear();
        vis.good = false;
    }
    // The visual instance shares no memory with gameplay: the pose comes by
    // visual-share.
    let pose = visual_share::latest().ok().flatten().and_then(|b| PoseInput::from_bytes(&b));
    let Some(mut input) = pose else {
        vis.waiting = 0.0;
        for b in vis.posed.drain(..) {
            sk.clear_override(b);
        }
        // Keep the calm pose fresh while the player stands still off the board.
        vis.since_capture += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let still = v(visual_bones::velocity(PLAYER_REF)).horizontal().length() < 5.0;
        if vis.capture.is_some() || vis.skel.is_none() || (still && vis.since_capture > 2.0) {
            capture_step(&sk, vis, still);
        }
        return;
    };
    if vis.skel.is_none() || (!vis.good && vis.waiting < HOLSTER_WAIT) {
        // Riding before a calm pose with the hands down was read (the weapon still
        // being put away): the game's animation has the body while one is read.
        vis.waiting += if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        for b in vis.posed.drain(..) {
            sk.clear_override(b);
        }
        capture_step(&sk, vis, false);
        return;
    }
    let (Some(skel), Some(rig)) = (vis.skel.as_ref(), vis.rig.as_ref()) else {
        return;
    };
    // The model frame: the skeleton root's world transform (the actor's feet and
    // heading).
    let Some(root) = skel.parents.iter().position(|&p| p < 0) else {
        return;
    };
    let anchor = xf(sk.world_transform(root as u32));
    input.normal = anchor.rot.conjugate().rotate(input.normal);
    input.deck_at = anchor.inverse().then(Xf { rot: Quat::IDENTITY, pos: input.deck_at }).pos;
    let Some(out) = pose::solve(rig, skel, &skel.rest, &input) else {
        return;
    };
    if !vis.logged {
        vis.logged = true;
        info(&format!(
            "posing the rider: {} body bones of {} from the calm pose ({})",
            vis.posed_bones.len(),
            skel.names.len(),
            if vis.calm { "read standing still" } else { "read while moving" },
        ));
    }
    vis.posed.clear();
    for &i in &vis.posed_bones {
        let l = out.local[i];
        let scale = vis.scales.get(i).copied().unwrap_or(1.0);
        sk.set_local_override(i as u32, Transform { translation: w(l.pos), rotation: wq(l.rot), scale });
        vis.posed.push(i as u32);
    }
}

struct Skate;

impl CodeModV03 for Skate {
    fn init() -> Result<(), String> {
        let tick = Filter { kind: Kind::Tick, subject: None, form: None };
        match events::subscribe(tick) {
            Ok(()) => {}
            // `init` runs again on the visual instance, where gameplay calls are refused:
            // it needs nothing set up.
            Err(e) if e.code == ErrorCode::WrongStage => return Ok(()),
            Err(e) => return Err(e.message),
        }
        events_v02::subscribe(EventKindV02::MovementTick).map_err(|e| e.message)?;
        let toggle = script::register("Skate_Toggle", &[], ParamType::Int).map_err(|e| e.message)?;
        let demo = script::register("Skate_Demo", &[], ParamType::Int).map_err(|e| e.message)?;
        let film = script::register("Skate_Film", &[], ParamType::Int).map_err(|e| e.message)?;
        let trace = script::register("Skate_Trace", &[], ParamType::Int).map_err(|e| e.message)?;
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.fn_toggle = toggle;
            st.fn_demo = demo;
            st.fn_film = film;
            st.fn_trace = trace;
        });
        action("Skate_Toggle", "J");
        action("Skate_TogglePad", "PadBack");
        action("Skate_Pop", "Space");
        action("Skate_FlipToe", "Q");
        action("Skate_FlipHeel", "E");
        action("Skate_ShoveToe", "Z");
        action("Skate_ShoveHeel", "C");
        info("ready: J (or the controller's Back) gets on and off the board; Skate_Demo in the console rides a demo");
        Ok(())
    }

    fn call_function(id: u32, _args: &[Value], _ctx: &CallCtx) -> Result<Value, String> {
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            if id == st.fn_toggle {
                if st.rider.is_some() && !st.leaving {
                    dismount(&mut st);
                } else {
                    mount(&mut st);
                }
                Ok(Value::Int(i32::from(st.rider.is_some() && !st.leaving)))
            } else if id == st.fn_trace {
                st.trace = !st.trace;
                st.trace_t = 0.0;
                info(if st.trace { "trace on" } else { "trace off" });
                Ok(Value::Int(i32::from(st.trace)))
            } else if id == st.fn_film {
                st.film = !st.film;
                st.film_at = None;
                if !st.film && st.rider.is_some() {
                    orbit_camera();
                }
                info(if st.film { "filmer camera on" } else { "filmer camera off" });
                Ok(Value::Int(i32::from(st.film)))
            } else if id == st.fn_demo {
                if st.rider.is_none() || st.leaving {
                    mount(&mut st);
                }
                st.demo = Some(Demo::default());
                info("demo: push, carve, ollie, kickflip, shove-it");
                Ok(Value::Int(1))
            } else {
                Err(format!("unknown function {id}"))
            }
        })
    }

    fn on_visual_tick(dt: f32) {
        STATE.with(|s| visual(&mut s.borrow_mut(), dt));
    }

    fn on_event(event: Event) {
        if let Event::Tick(dt) = event {
            STATE.with(|s| {
                let mut st = s.borrow_mut();
                if input_camera::just_pressed("Skate_Toggle") || input_camera::just_pressed("Skate_TogglePad") {
                    if st.rider.is_some() && !st.leaving {
                        dismount(&mut st);
                    } else {
                        mount(&mut st);
                    }
                }
                frame(&mut st, dt);
            });
        }
    }

    fn on_event_v02(event: EventV02) {
        if let EventV02::MovementTick(info) = event {
            if info.actor != refs::player() {
                return;
            }
            STATE.with(|s| {
                let mut st = s.borrow_mut();
                st.grounded = info.grounded;
                st.velocity = v(info.velocity);
                // Held for a few ticks: the frame reads it after the engine's steps.
                if info.wall_normal.is_some() {
                    st.wall_seen = 0.15;
                }
            });
        }
    }

    fn on_shutdown() {
        STATE.with(|s| finish_dismount(&mut s.borrow_mut()));
    }
}

export_codemod_v03!(Skate);
