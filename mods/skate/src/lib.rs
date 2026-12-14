// SPDX-License-Identifier: MIT OR Apache-2.0
//! Skate: the code mod. A thin adapter between the engine and `skate-core`, which holds
//! all the riding, trick and bail logic. Each frame it reads the controls and the
//! player's ground contact, steps the rider, and hands the result back to the engine:
//! the player's velocity and facing, the board model's place, both feet planted on the
//! deck by IK, and the sounds.
//!
//! This is the prototype on API 0.3. The full body pose (hips, crouch, lean,
//! arms) comes with API 0.4's pose control (NVForever #7968). Here the engine's own
//! standing pose rides the board, with the feet planted by IK.

use std::cell::RefCell;

use nvforever_codemod::events::{self, Filter, Kind};
use nvforever_codemod::types::{Quat as WQuat, Transform, Vec3 as WVec3};
use nvforever_codemod::v02::{
    audio_3d, events_v02, input_camera, physics_movement, vfx_render, AxisKind, BlendMode,
    CameraLayerPatch, EventKindV02, EventV02, LayerSpec, MeshInstanceSpec, OwnedHandle,
    SoundSource,
};
use nvforever_codemod::v03::{
    anim_ik, pad_input, player_facing, CodeModV03, IkLimb, IkSolver, IkSubject, IkTargetSpec,
    PadAxisKind, PadStick,
};
use nvforever_codemod::script::{self, CallCtx, ParamType};
use nvforever_codemod::types::Value;
use nvforever_codemod::{export_codemod_v03, log, refs, Event};
use skate_core::gesture::{Side, TrickKind};
use skate_core::quat::Quat;
use skate_core::ride::{Ground, RideControls};
use skate_core::rider::{Controls, Event as RiderEvent, Rider, State};
use skate_core::vec::Vec3;

const BOARD_MESH: &str = "assets/meshes/board.glb";
const CAMERA_LAYER: &str = "skate.camera";
const IK_LEFT: &str = "skate.foot.left";
const IK_RIGHT: &str = "skate.foot.right";
/// The board model's wheels reach this far below its deck top (tools/make_assets.py).
const DECK_HEIGHT: f32 = 6.2;
/// Each foot's distance from the deck's middle, along the board.
const FOOT_SPREAD: f32 = 14.0;
/// The ankle bone's height over the sole.
const ANKLE: f32 = 8.0;
/// The board model was built in game units: drawn at its own size.
const BOARD_SCALE: f32 = 1.0;
/// While rolling, a small downward speed keeps the player on the ground over crests;
/// the engine's collision stops it at the ground.
const STICK_DOWN: f32 = -160.0;
/// The engine's character speed limit; nothing faster is asked for.
const MAX_SPEED: f32 = 1500.0;
/// The body's turn from the board's path, riding regular (left foot forward): chest to
/// the toe side, a little short of square (skate-core's `pose::STANCE_TURN`).
const STANCE_TURN: f32 = skate_core::pose::STANCE_TURN;
/// The chase camera: this far behind the board along its path and this high above the
/// feet, aimed at a point this high and this far ahead.
const CHASE_BACK: f32 = 230.0;
const CHASE_UP: f32 = 105.0;
const AIM_UP: f32 = 55.0;
const AIM_AHEAD: f32 = 60.0;
/// How fast the chase camera follows, per second.
const CHASE_RATE: f32 = 7.0;

struct Sounds {
    roll: Option<OwnedHandle>,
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
    rider: Option<Rider>,
    board: Option<OwnedHandle>,
    sounds: Option<Sounds>,
    /// What the last frame asked the engine for, compared with what it did.
    wanted: Option<Vec3>,
    /// The player's ground contact and velocity from the latest movement tick.
    grounded: bool,
    velocity: Vec3,
    feet: Vec3,
    /// Where the chase camera is, smoothed.
    camera: Option<Vec3>,
}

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
    let player = refs::player();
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
    st.sounds = Some(Sounds { roll });
    st.camera = None;
}

fn dismount(st: &mut Riding) {
    if st.rider.take().is_none() {
        return;
    }
    if let Some(b) = st.board.take() {
        let _ = vfx_render::update_mesh_instance(b, hidden(), false);
    }
    if let Some(s) = st.sounds.take() {
        if let Some(h) = s.roll {
            let _ = audio_3d::stop_sound(h);
        }
    }
    let _ = anim_ik::clear_ik_target(IK_LEFT);
    let _ = anim_ik::clear_ik_target(IK_RIGHT);
    let _ = input_camera::clear_camera_layer(CAMERA_LAYER);
    let _ = player_facing::release_facing();
    info("off the board");
}

fn hidden() -> Transform {
    Transform {
        translation: WVec3 { x: 0.0, y: 0.0, z: -100000.0 },
        rotation: WQuat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
        scale: BOARD_SCALE,
    }
}

/// A chase camera behind the board along its path (the body faces sideways, so the
/// game's own camera behind the body would look across the path), smoothed.
fn chase_camera(camera: &mut Option<Vec3>, feet: Vec3, heading: f32, dt: f32) {
    let along = Vec3::from_heading(heading);
    let want = feet - along * CHASE_BACK + Vec3::UP * CHASE_UP;
    let k = 1.0 - (-CHASE_RATE * dt).exp();
    let at = match *camera {
        Some(c) if c.is_finite() && (c - want).length() < 1500.0 => c + (want - c) * k,
        _ => want,
    };
    *camera = Some(at);
    let look = feet + Vec3::UP * AIM_UP + along * AIM_AHEAD;
    let patch = CameraLayerPatch {
        local_offset: None,
        world_target: None,
        override_pos: Some(w(at)),
        look_at: Some(w(look)),
        lock_player_movement: None,
        fov_offset: Some(4.0),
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

fn frame(st: &mut Riding, dt: f32) {
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }
    let dt = dt.min(0.1);
    let Some(rider) = st.rider.as_mut() else {
        return;
    };
    let player = refs::player();
    // The game's own walking, jumping and sneaking stay off while riding: the same keys
    // and stick steer, push and pop the board.
    for control in ["Forward", "Back", "Left", "Right", "Jump", "Sneak"] {
        let _ = input_camera::consume_control(control);
    }
    // How last frame's move went: a wall or a drop shows as a gap between asked and done.
    if let Some(wanted) = st.wanted.take() {
        // after_move compares the frame's moves (displacements), not velocities.
        for e in rider.after_move(wanted * dt, st.velocity * dt, dt) {
            if let RiderEvent::Bail(reason) = e {
                info(&format!("bail: {reason:?}"));
                one_shot("bail", st.feet, 1.0, 1.0);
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
    let ground = Ground { grounded: st.grounded, normal: Vec3::UP };
    let out = rider.step(dt, &controls, ground);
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
    st.wanted = Some(vel);
    // The body stands side-on to the board, chest to the toe side; while bailed the
    // look input has the body.
    if !matches!(state, State::Bailed { .. }) {
        let _ = player_facing::hold_facing(out.facing + STANCE_TURN);
    }
    chase_camera(&mut st.camera, st.feet, out.facing, dt);

    // The board under the feet.
    let heading = rider.ride.heading;
    let rot = board_rotation(heading, out.board, out.normal);
    let deck = st.feet + Vec3::UP * (DECK_HEIGHT + out.board.lift);
    if let Some(b) = &st.board {
        let tf = Transform { translation: w(deck), rotation: wq(rot), scale: BOARD_SCALE };
        let shown = !matches!(state, State::Bailed { .. });
        let _ = vfx_render::update_mesh_instance(*b, tf, shown);
    }

    // Feet on the deck: front foot (left, riding regular) toward the nose.
    if matches!(state, State::Bailed { .. }) {
        let _ = anim_ik::clear_ik_target(IK_LEFT);
        let _ = anim_ik::clear_ik_target(IK_RIGHT);
    } else {
        let along = Vec3::from_heading(heading);
        let deck_up = rot.rotate(Vec3::UP);
        let flat_yaw = Quat::from_axis_angle(Vec3::UP, -heading);
        let facing = flat_yaw.rotate(Vec3::new(1.0, 0.0, 0.0));
        for (layer, limb, sign) in [(IK_LEFT, IkLimb::LeftLeg, 1.0), (IK_RIGHT, IkLimb::RightLeg, -1.0)] {
            let target = deck + along * (FOOT_SPREAD * sign) + deck_up * ANKLE;
            let spec = IkTargetSpec {
                subject: IkSubject::Actor(player),
                solver: IkSolver::TwoBone,
                limb,
                chain_bones: Vec::new(),
                target_pos: w(target),
                pole_vec: Some(w(target + facing * 40.0 + Vec3::UP * 30.0)),
                weight: 1.0,
                iterations: 1,
            };
            if let Err(e) = anim_ik::set_ik_target(layer, &spec) {
                warn("foot IK", e);
            }
        }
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
            RiderEvent::Crouch => {}
        }
    }
    if let Some(Sounds { roll: Some(h) }) = &st.sounds {
        let rolling = state == State::Rolling;
        let volume = if rolling { (out.speed / 600.0).clamp(0.0, 1.0) * 0.8 } else { 0.0 };
        let pitch = 0.8 + (out.speed / 1200.0).clamp(0.0, 0.6);
        let _ = audio_3d::update_sound(*h, volume, pitch, None);
    }
}

struct Skate;

impl CodeModV03 for Skate {
    fn init() -> Result<(), String> {
        let tick = Filter { kind: Kind::Tick, subject: None, form: None };
        events::subscribe(tick).map_err(|e| e.message)?;
        events_v02::subscribe(EventKindV02::MovementTick).map_err(|e| e.message)?;
        let toggle = script::register("Skate_Toggle", &[], ParamType::Int).map_err(|e| e.message)?;
        let demo = script::register("Skate_Demo", &[], ParamType::Int).map_err(|e| e.message)?;
        STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.fn_toggle = toggle;
            st.fn_demo = demo;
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
                if st.rider.is_some() {
                    dismount(&mut st);
                } else {
                    mount(&mut st);
                }
                Ok(Value::Int(i32::from(st.rider.is_some())))
            } else if id == st.fn_demo {
                if st.rider.is_none() {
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

    fn on_event(event: Event) {
        if let Event::Tick(dt) = event {
            STATE.with(|s| {
                let mut st = s.borrow_mut();
                if input_camera::just_pressed("Skate_Toggle") || input_camera::just_pressed("Skate_TogglePad") {
                    if st.rider.is_some() {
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
                st.feet = v(info.feet);
            });
        }
    }

    fn on_shutdown() {
        STATE.with(|s| dismount(&mut s.borrow_mut()));
    }
}

export_codemod_v03!(Skate);
