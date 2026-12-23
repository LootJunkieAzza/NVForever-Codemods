// SPDX-License-Identifier: GPL-3.0-or-later
//! The drinking contest (NVForever's own mini-game, not in the original): who stays on
//! their feet longest at the Prospector Saloon's bar. The rules are in the `rules` crate
//! (`nvforever-extras-rules`); this file is everything the game shows of them.
//!
//! Off unless `drink_contest` is on in the mod's settings (while NVForever's engine still
//! has its own copy, both on would put two bottles on the bar).
//!
//! - **The bottle and the bill**: a whiskey bottle on a bank note on the counter, both
//!   made by this mod (`content.define-world-object`, the models read from the load
//!   order's `Whiskey` and `NCRMoney100` records), placed when the mod starts. The bottle
//!   says "Drink Whiskey" (`register-activator-prompt`).
//! - **The stake**: using the bottle opens a message box: no bet, or a tenth, a quarter or
//!   half of the caps carried. Each of the two nearest people who may drink puts in the
//!   same; the winner takes the pot, a draw gives the stake back. The stake is taken when
//!   the contest starts: a game loaded in the middle of one is as it was saved.
//! - **Who drinks**: the player and up to two of the nearest NPCs within [`NEAR`] units
//!   that are people (no creature, no child), alive, on their feet and not fighting. With
//!   nobody near the contest is the player's alone, until they pass out.
//! - **The contest**: the player steps onto the first mark facing the counter, the weapon
//!   away, and one fixed camera across the counter shows the drinkers from the front. On
//!   screen: a target ring that shrinks with each drink and a ball to keep inside it,
//!   steered with the move keys or the left stick; the names and drinks on the left.
//!   Tab gives up.
//! - **Passing out**: the player's body is knocked down backwards from the counter and
//!   held down (`actor-control-v04`) until the contest is over.
//! - **Winning**: the winner (when it is the player) steps onto the bar's stage, seen by
//!   the stage's camera, until the result has shown.
//!
//! Alone against NPCs only: in a co-op game every player's copy of the mod would run a
//! contest of its own, so the bottle does nothing there until the mod has an API for one
//! shared contest (NVForever #7405).

use nvforever_codemod::events::{self, Filter, Kind};
use nvforever_codemod::v02::content::{self, SpawnRefSpec, WorldObjectDef, WorldObjectKind};
use nvforever_codemod::v02::dialogue_audio::{self, ActivatorTarget};
use nvforever_codemod::v02::hud_overlay::{self, HudTextSpec, Rgba, TextAlign};
use nvforever_codemod::v02::input_camera::{self, AxisKind, CameraLayerPatch};
use nvforever_codemod::v02::modifier_types::{BlendMode, LayerSpec, OwnedHandle};
use nvforever_codemod::v02::{events_v02, mod_scope, spatial_query, EventKindV02, EventV02};
use nvforever_codemod::v03::{coop_net, player_facing};
use nvforever_codemod::v031::input_camera_ext::{self, BodyVisibility};
use nvforever_codemod::v031::render_ext::{self, Stroke};
use nvforever_codemod::v04::{actor_control_v04, lang_v04, screen_v04};
use nvforever_codemod::types::Vec3;
use nvforever_codemod::{actors, config, forms, inventory, log, refs, script, ui, Event, Value};
use nvforever_extras_rules::drink_bar::{self as bar, Bar};
use nvforever_extras_rules::drink_contest::{self as dc, Drinker, Event as Happened, Who};
use nvforever_extras_rules::drink_session::{self as ds, Page, Session};
use std::cell::RefCell;

const PLAYER: u32 = 0x14;
/// The game's caps, by Editor ID.
const CAPS: &str = "Caps001";
/// How near the bottle an NPC must stand to be drawn in, game units [design: the bar's
/// own room].
const NEAR: f32 = 700.0;
/// The most NPCs in a contest [design].
const NPCS: usize = 2;
/// The stakes offered, as shares of the caps carried (0: no bet).
const SHARES: [f32; 4] = [0.0, 0.10, 0.25, 0.50];
/// How fast a passing-out body is tipped backwards, game units a second.
const TIP_SPEED: f32 = 70.0;
/// This mod's action that gives up, and its key.
const GIVE_UP: &str = "drink-give-up";
const GIVE_UP_KEY: &str = "Tab";
/// The camera layer's name.
const CAMERA: &str = "drink-contest";
/// The screen is laid out 960 units high, as NVForever's interface is.
const VIEW_HIGH: f32 = 960.0;
/// The first target's radius and the circles' centre, in those units from the top.
const SCALE: f32 = 130.0;
const CIRCLE_Y: f32 = 560.0;
/// The prompt's line under the circles.
const PROMPT_Y: f32 = 735.0;
/// How far the camera stops short of what is in its way, and the nearest it comes (a
/// share of the way).
const CAMERA_CLEAR: f32 = 8.0;
const CAMERA_NEAREST: f32 = 0.4;

fn amber(a: f32) -> Rgba {
    Rgba { r: 1.0, g: 0.71, b: 0.26, a }
}

/// What is on the bar.
struct Prop {
    bar: &'static Bar,
    bottle: u32,
}

/// The stake box that is open.
struct Asking {
    bar: &'static Bar,
    box_id: u32,
    /// The stake of each button; the last button backs off.
    stakes: Vec<u32>,
}

/// A running contest and what it has on the screen.
struct Running {
    bar: &'static Bar,
    session: Session,
    /// The contest's own clock, seconds (the game's simulated time).
    now: f32,
    held_down: bool,
    /// The text lines: the roster, the prompt and the keys.
    roster: Option<OwnedHandle>,
    prompt: Option<OwnedHandle>,
    help: Option<OwnedHandle>,
    /// The circles, drawn again every frame.
    circles: Vec<OwnedHandle>,
}

#[derive(Default)]
struct State {
    on: bool,
    caps: Option<u32>,
    props: Vec<Prop>,
    asking: Option<Asking>,
    running: Option<Running>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn warn(text: &str) {
    log::write(log::Level::Warn, text);
}

fn info(text: &str) {
    log::write(log::Level::Info, text);
}

fn v3(p: [f32; 3]) -> Vec3 {
    Vec3 { x: p[0], y: p[1], z: p[2] }
}

fn number(v: Result<Value, nvforever_codemod::types::Error>) -> f64 {
    match v {
        Ok(Value::Int(n)) => f64::from(n),
        Ok(Value::Number(n)) => n,
        _ => 0.0,
    }
}

/// One prop's base: a world object of this mod with the model of the record `edid`.
fn define(key: &str, edid: &str, kind: WorldObjectKind) -> Option<u32> {
    let Some(like) = forms::by_editor_id(edid) else {
        warn(&format!("drink contest: no {edid} in this load order"));
        return None;
    };
    let spec = WorldObjectDef {
        key: key.into(),
        clone_from: None,
        kind,
        name: forms::name(like).unwrap_or_default(),
        model: forms::model_path(like),
        light_radius: None,
        light_color: None,
    };
    match content::define_world_object(&spec) {
        Ok(form) => Some(form.form_id),
        Err(e) => {
            warn(&format!("drink contest: {key} was not made: {}", e.message));
            None
        }
    }
}

fn place(base: u32, cell: u32, pos: [f32; 3], heading: f32) -> Option<u32> {
    let spec = SpawnRefSpec { base, cell: Some(cell), position: v3(pos), rotation: v3([0.0, 0.0, heading]), scale: 1.0 };
    match content::spawn_world_ref(spec) {
        Ok(made) => Some(made.ref_id),
        Err(e) => {
            warn(&format!("drink contest: a prop was not placed: {}", e.message));
            None
        }
    }
}

/// Read the switch, put the bottles on the bars and ask for the events.
pub fn init() {
    if !config::get_bool("drink_contest").unwrap_or(false) {
        return;
    }
    let (Some(bottle), Some(bill)) = (define("drink-bottle", bar::BOTTLE_EDID, WorldObjectKind::Activator), define("drink-bill", bar::BILL_EDID, WorldObjectKind::Static)) else {
        return;
    };
    let mut props = Vec::new();
    for b in bar::BARS {
        let Some(cell) = forms::by_editor_id(b.cell) else {
            warn(&format!("drink contest: no cell {} in this load order", b.cell));
            continue;
        };
        place(bill, cell, b.bill_pos(), b.heading);
        let Some(r) = place(bottle, cell, b.bottle_pos(), b.heading) else { continue };
        // "Drink Whiskey": the verb, then the bottle's name.
        let name = forms::name(bottle).unwrap_or_default();
        if let Err(e) = dialogue_audio::register_activator_prompt(ActivatorTarget::WorldRef(r), &name, &lang_v04::translate("Drink")) {
            warn(&format!("drink contest: the bottle has no prompt: {}", e.message));
            continue;
        }
        props.push(Prop { bar: b, bottle: r });
    }
    if props.is_empty() {
        return;
    }
    if let Err(e) = input_camera::register_action(GIVE_UP, GIVE_UP_KEY) {
        warn(&format!("drink contest: no key to give up with: {}", e.message));
    }
    let _ = events_v02::subscribe(EventKindV02::CustomActivate);
    for kind in [Kind::Tick, Kind::MessageBoxAnswer, Kind::GameLoaded] {
        let _ = events::subscribe(Filter { kind, subject: None, form: None });
    }
    info(&format!("drink contest: {} bottle(s) on the bar", props.len()));
    STATE.with_borrow_mut(|s| {
        s.on = true;
        s.caps = forms::by_editor_id(CAPS);
        s.props = props;
    });
}

/// Whether `r` may drink: a person, alive, on its feet, not fighting.
fn may_drink(r: u32) -> bool {
    if r == PLAYER || actors::is_dead(r) || actors::in_combat(r) {
        return false;
    }
    let person = refs::base(r).ok().and_then(|b| forms::form_type(b).ok()).is_some_and(|t| t == "NPC_");
    let flag = |name: &str| number(script::call(name, Some(r), &[])) > 0.0;
    person && !flag("IsChild") && !flag("GetUnconscious") && !flag("GetKnockedState")
}

fn endurance(r: u32) -> u8 {
    actors::get_av(r, "Endurance").unwrap_or(5.0).round().clamp(1.0, 10.0) as u8
}

/// The player, then the nearest NPCs that may drink.
fn drinkers(near: [f32; 3]) -> Vec<Drinker> {
    let mut out = vec![Drinker { who: Who::Player(0), name: lang_v04::translate("You"), endurance: endurance(PLAYER) }];
    let mut npcs: Vec<(f32, u32)> = spatial_query::actors_in_radius(v3(near), NEAR, 32)
        .unwrap_or_default()
        .into_iter()
        .filter(|&r| may_drink(r))
        .filter_map(|r| {
            let p = refs::position(r).ok()?;
            Some(((p.x - near[0]).powi(2) + (p.y - near[1]).powi(2), r))
        })
        .collect();
    npcs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (_, r) in npcs.into_iter().take(NPCS) {
        let name = refs::base(r).ok().and_then(forms::name).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{r:08X}"));
        out.push(Drinker { who: Who::Npc(r), name, endurance: endurance(r) });
    }
    out
}

/// The bottle was used: open the stake box.
fn ask(b: &'static Bar) {
    if coop_net::get_lobby_status().connected {
        let _ = ui::show_message(&lang_v04::translate("The drinking contest is not played in co-op yet."));
        return;
    }
    let purse = STATE.with_borrow(|s| s.caps).map_or(0, |c| inventory::count(PLAYER, c).max(0)) as f32;
    let mut stakes: Vec<u32> = SHARES.iter().map(|share| (purse * share).floor() as u32).collect();
    stakes.dedup();
    let mut buttons: Vec<String> = stakes.iter().map(|&s| if s == 0 { lang_v04::translate("No stake") } else { format!("{s}") }).collect();
    buttons.push(lang_v04::translate("Back off"));
    match ui::show_message_box(&lang_v04::translate("A drinking contest: the last one standing takes the pot. Your stake, in caps?"), &buttons) {
        Ok(box_id) => STATE.with_borrow_mut(|s| s.asking = Some(Asking { bar: b, box_id, stakes })),
        Err(e) => warn(&format!("drink contest: the stake box did not open: {}", e.message)),
    }
}

/// The camera at `camera` looking at `look_at`, pulled in to the first thing in between.
fn shot(camera: [f32; 3], look_at: [f32; 3]) {
    let d = [camera[0] - look_at[0], camera[1] - look_at[1], camera[2] - look_at[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-3);
    let reach = match spatial_query::raycast(v3(look_at), v3(camera)) {
        Ok(Some(hit)) => (hit.distance - CAMERA_CLEAR).max(len * CAMERA_NEAREST).min(len),
        _ => len,
    };
    let at = [look_at[0] + d[0] / len * reach, look_at[1] + d[1] / len * reach, look_at[2] + d[2] / len * reach];
    let spec = LayerSpec { name: CAMERA.into(), priority: 100, weight: 1.0, mode: BlendMode::Override };
    let patch = CameraLayerPatch {
        local_offset: None,
        world_target: None,
        override_pos: Some(v3(at)),
        look_at: Some(v3(look_at)),
        lock_player_movement: Some(true),
        fov_offset: None,
        fov_multiplier: None,
        roll_deg: None,
        trauma_shake: None,
        orbit_distance: None,
        pitch_min_deg: None,
        pitch_max_deg: None,
    };
    // The body is shown whatever the view was: the camera stands outside it.
    if let Err(e) = input_camera_ext::set_camera_layer_with_body(&spec, patch, BodyVisibility::Inherit) {
        warn(&format!("drink contest: the camera was not set: {}", e.message));
    }
}

/// The stake is chosen: take it, stand the player on the mark and start.
fn start(b: &'static Bar, stake: u32) {
    let drinkers = drinkers(b.bottle_pos());
    let caps = STATE.with_borrow(|s| s.caps);
    if let (Some(caps), true) = (caps, stake > 0) {
        if inventory::count(PLAYER, caps) < stake as i32 || inventory::remove(PLAYER, caps, stake as i32, true).is_err() {
            let _ = ui::show_message(&lang_v04::translate("You cannot cover that stake."));
            return;
        }
    }
    let seed = u64::from(nvforever_codemod::random::next_u32()) << 32 | u64::from(nvforever_codemod::random::next_u32());
    let (feet, heading) = bar::mark(b, 0);
    if let Err(e) = refs::set_position(PLAYER, v3(feet)) {
        warn(&format!("drink contest: the player was not moved to the mark: {}", e.message));
    }
    let _ = player_facing::put_weapon_away();
    let _ = player_facing::hold_facing(heading);
    let (camera, look_at) = bar::contest_shot(b, drinkers.len());
    shot(camera, look_at);
    info(&format!("drink contest: {} drinker(s) at {}, stake {stake}, seed {seed:016x}", drinkers.len(), b.key));
    let session = Session::start(drinkers, seed, stake, 0.0);
    STATE.with_borrow_mut(|s| {
        s.running = Some(Running { bar: b, session, now: 0.0, held_down: false, roster: None, prompt: None, help: None, circles: Vec::new() });
    });
}

fn text(x: f32, y: f32, line: String, size: f32, align: TextAlign) -> HudTextSpec {
    HudTextSpec { x, y, text: line, font_size: size, color: amber(1.0), align, shadow: true, z_order: 50, ttl_secs: None }
}

fn drinks_text(n: u32) -> String {
    if n == 1 {
        lang_v04::translate("1 drink")
    } else {
        lang_v04::translate("{n} drinks").replace("{n}", &n.to_string())
    }
}

/// The names and drinks, one line each; after the end, in the standings' order.
fn roster(s: &Session) -> String {
    let c = &s.contest;
    let order: Vec<usize> = if s.page == Page::Result { ds::standings(c) } else { (0..c.slots.len()).collect() };
    let mut lines = Vec::new();
    if s.page == Page::Result {
        // The winner's name over the standings.
        lines.push(c.winner.flatten().map_or_else(|| lang_v04::translate("Nobody"), |w| c.drinkers[w].name.clone()));
    }
    for i in order {
        let slot = &c.slots[i];
        let out = slot.out.map_or_else(String::new, |(t, _)| format!("  {}", lang_v04::translate("out at {n}s").replace("{n}", &format!("{:.0}", t as f32 * dc::DT))));
        lines.push(format!("{}  {}{out}", c.drinkers[i].name, drinks_text(ds::finished_drinks(slot))));
    }
    lines.join("\n")
}

fn prompt(s: &Session) -> String {
    let c = &s.contest;
    if s.page == Page::Result {
        return match s.won() {
            Some(true) => format!("{}  {}", lang_v04::translate("YOU WIN"), s.my_payout()),
            _ if s.draw() => lang_v04::translate("A draw: your stake is back"),
            _ => lang_v04::translate("You lost"),
        };
    }
    let Some(me) = s.my_slot() else { return String::new() };
    if c.tick < dc::COUNTDOWN {
        format!("{}", c.countdown_left().ceil() as i32)
    } else if me.out.is_some() {
        lang_v04::translate("You passed out")
    } else if me.outside > 0 {
        lang_v04::translate("Get back in!")
    } else {
        lang_v04::translate("Keep it centered")
    }
}

/// Draw the screen again: the two text lines are updated, the circles made anew.
fn draw(r: &mut Running) {
    for h in r.circles.drain(..) {
        let _ = mod_scope::release_handle(h);
    }
    let roster_spec = text(0.03, 0.30, roster(&r.session), 22.0, TextAlign::Left);
    match r.roster {
        Some(h) => drop(hud_overlay::update_text(h, &roster_spec)),
        None => r.roster = hud_overlay::draw_text(&roster_spec).ok(),
    }
    let prompt_spec = text(0.5, PROMPT_Y / VIEW_HIGH, prompt(&r.session), 28.0, TextAlign::Center);
    match r.prompt {
        Some(h) => drop(hud_overlay::update_text(h, &prompt_spec)),
        None => r.prompt = hud_overlay::draw_text(&prompt_spec).ok(),
    }
    let keys = if r.session.page == Page::Play { lang_v04::translate("Left stick or WASD: steer    Tab: give up") } else { String::new() };
    let help_spec = text(0.5, 0.94, keys, 18.0, TextAlign::Center);
    match r.help {
        Some(h) => drop(hud_overlay::update_text(h, &help_spec)),
        None => r.help = hud_overlay::draw_text(&help_spec).ok(),
    }
    let (Some(me), Page::Play) = (r.session.my_slot(), r.session.page) else { return };
    // Positions are shares of the screen, radii and widths logical pixels.
    let Some(screen) = screen_v04::size() else { return };
    let unit = screen.height / VIEW_HIGH;
    let (cx, cy) = (0.5, CIRCLE_Y / VIEW_HIGH);
    let c = &r.session.contest;
    let mut ring = |x: f32, y: f32, radius: f32, width: f32, alpha: f32| {
        let stroke = Stroke { x, y, width: width * unit, color: amber(alpha), z_order: 50, ttl_secs: None };
        if let Ok(h) = render_ext::draw_circle(stroke, (radius * SCALE * unit).max(1.0)) {
            r.circles.push(h);
        }
    };
    // The first target's size, faintly: how far it has shrunk.
    ring(cx, cy, 1.0, 1.0, 0.18);
    let blink = me.outside > 0 && (r.now * 6.0).fract() < 0.5;
    ring(cx, cy, me.radius, 3.0, if blink { 1.0 } else { 0.86 });
    let warned = me.out.is_none() && c.tick >= dc::COUNTDOWN && (me.drink_in(c.tick) as f32 * dc::DT) < ds::WARN;
    let next = dc::radius(me.step + 1);
    if warned && next < me.radius {
        ring(cx, cy, next, 1.5, 0.45);
    }
    // The ball: a thick ring as wide as its radius reads as a disc.
    let (bx, by) = (cx + me.pos[0] * SCALE * unit / screen.width, cy - me.pos[1] * SCALE * unit / screen.height);
    let half = dc::BALL / 2.0;
    let stroke = Stroke { x: bx, y: by, width: half * SCALE * unit, color: amber(if me.out.is_some() { 0.3 } else { 0.85 }), z_order: 51, ttl_secs: None };
    if let Ok(h) = render_ext::draw_circle(stroke, (dc::BALL * SCALE * unit).max(2.0)) {
        r.circles.push(h);
    }
}

/// What the contest's events do to the player's body.
fn happened(r: &mut Running, events: &[Happened]) {
    for e in events {
        match *e {
            Happened::PassedOut { slot, .. } if Some(slot) == r.session.me => {
                let (_, heading) = bar::mark(r.bar, slot);
                let (s, c) = heading.sin_cos();
                let _ = player_facing::release_facing();
                match actor_control_v04::knock_down(PLAYER, v3([-s * TIP_SPEED, -c * TIP_SPEED, 0.0])) {
                    Ok(true) => {
                        r.held_down = actor_control_v04::set_held_down(PLAYER, true).is_ok();
                    }
                    Ok(false) => info("drink contest: the player could not be laid down"),
                    Err(e) => warn(&format!("drink contest: the player was not laid down: {}", e.message)),
                }
            }
            Happened::Winner { slot, pot } => {
                info(&format!("drink contest: settled, winner {slot:?}, pot {pot}"));
                if slot.is_some() && slot == r.session.me {
                    // The winner steps onto the stage, seen by the stage's camera.
                    let st = bar::stage(r.bar);
                    let _ = refs::set_position(PLAYER, v3(st.feet));
                    let _ = player_facing::hold_facing(st.heading);
                    shot(st.camera, st.look_at);
                }
            }
            _ => {}
        }
    }
}

/// The contest is over: pay, let the body go, give the view and the controls back.
fn end(mut r: Running) {
    let paid = r.session.my_payout();
    if let (Some(caps), true) = (STATE.with_borrow(|s| s.caps), paid > 0) {
        let _ = inventory::add(PLAYER, caps, paid as i32, false);
    }
    release(&mut r);
    info(&format!("drink contest: over, paid {paid}"));
}

/// Everything a contest holds, let go (also when a save is loaded under it).
fn release(r: &mut Running) {
    for h in r.circles.drain(..).chain(r.roster.take()).chain(r.prompt.take()).chain(r.help.take()) {
        let _ = mod_scope::release_handle(h);
    }
    if r.held_down {
        let _ = actor_control_v04::set_held_down(PLAYER, false);
        r.held_down = false;
    }
    let _ = input_camera::clear_camera_layer(CAMERA);
    let _ = player_facing::release_facing();
}

/// One frame of a running contest.
fn tick(dt: f32) {
    let Some(mut r) = STATE.with_borrow_mut(|s| s.running.take()) else { return };
    r.now += dt.clamp(0.0, 0.25);
    r.session.steer = {
        let (x, y) = (input_camera::axis(AxisKind::MoveX), input_camera::axis(AxisKind::MoveY));
        let len = (x * x + y * y).sqrt().max(1.0);
        [x / len, y / len]
    };
    if r.session.page == Page::Play && input_camera::is_pressed(GIVE_UP) {
        r.session.want_leave = true;
    }
    let events = r.session.step(r.now);
    happened(&mut r, &events);
    if r.session.over(r.now) {
        end(r);
        return;
    }
    draw(&mut r);
    STATE.with_borrow_mut(|s| s.running = Some(r));
}

pub fn on_event(event: &Event) {
    if !STATE.with_borrow(|s| s.on) {
        return;
    }
    match *event {
        Event::Tick(dt) => tick(dt),
        Event::MessageBoxAnswer((box_id, button)) => {
            let Some(a) = STATE.with_borrow_mut(|s| s.asking.take_if(|a| a.box_id == box_id)) else { return };
            // The last button backs off.
            if let Some(&stake) = a.stakes.get(button as usize) {
                start(a.bar, stake);
            }
        }
        Event::GameLoaded => {
            // Another game: the contest that ran is not this one's.
            let old = STATE.with_borrow_mut(|s| {
                s.asking = None;
                s.running.take()
            });
            if let Some(mut r) = old {
                // The loaded game's own state stands: the hold is the save's to keep.
                r.held_down = false;
                release(&mut r);
            }
        }
        _ => {}
    }
}

pub fn on_event_v02(event: &EventV02) {
    let EventV02::CustomActivate(a) = event else { return };
    if a.actor != PLAYER {
        return;
    }
    let found = STATE.with_borrow(|s| {
        if !s.on || s.asking.is_some() || s.running.is_some() {
            return None;
        }
        s.props.iter().find(|p| p.bottle == a.target).map(|p| p.bar)
    });
    if let Some(b) = found {
        ask(b);
    }
}
