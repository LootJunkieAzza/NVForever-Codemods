// SPDX-License-Identifier: GPL-3.0-or-later
//! Lighting cold campfires (NVForever's own, not in the original game).
//!
//! Many of the game's campfires stand cold: logs and stones, nothing burning, and the
//! game has no way to light one. With the `light_campfires` switch on, a campfire under
//! the crosshair with no fire at it gets a second action, "Light fire", on Ready Item;
//! Activate still opens crafting. Lighting places one small fire and one orange light at
//! the campfire, as PlaceAtMe places them: they are saved with the game, so a lit
//! campfire stays lit, and nothing puts it out.
//!
//! The rule, as the engine had it before this moved here (NVForever #9732):
//! - **A campfire**: a reference whose base is an activator whose script names the recipe
//!   category `CampfireRecipes`, so a campfire another plugin makes from those scripts
//!   counts too (`world-read-v04.script-forms`).
//! - **Burning**: an enabled reference stands in its cell within [`FIRE_NEAR`] units of
//!   it whose base is a light, or a moveable static whose model path contains "fire"
//!   (`world-read-v04.refs-near`, which also finds references with no physics body).
//! - **Lighting**: the light first, then the fire; if the fire cannot be placed the light
//!   is taken back, so a campfire is never left looking lit with no flame.

use nvforever_codemod::v02::{events_v02, EventKindV02, EventV02};
use nvforever_codemod::v04::{lang_v04, second_action_v04, world_read_v04};
use nvforever_codemod::{config, forms, log, refs};
use std::cell::RefCell;

/// The recipe category the campfires' scripts open.
const CATEGORY: &str = "CampfireRecipes";
/// The fire and the light placed at a cold campfire, by Editor ID.
const FIRE: &str = "FXFireSmall01";
const LIGHT: &str = "FireBrightOrange";
/// A fire this near a campfire (game units, in its cell) is the campfire's own.
const FIRE_NEAR: f32 = 150.0;
/// The words on the prompt, in English; shown in the player's language.
const WORD: &str = "Light fire";
const ACTIVATE_WORD: &str = "Craft";

#[derive(Default)]
struct State {
    on: bool,
    category: Option<u32>,
    fire: Option<u32>,
    light: Option<u32>,
    /// The cold campfire under the crosshair that holds the second action now.
    claimed: Option<u32>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn warn(text: &str) {
    log::write(log::Level::Warn, text);
}

/// Read the switch and the forms, and ask for the crosshair's changes.
pub fn init() {
    let on = config::get_bool("light_campfires").unwrap_or(false);
    if !on {
        return;
    }
    let state = State {
        on,
        category: forms::by_editor_id(CATEGORY),
        fire: forms::by_editor_id(FIRE),
        light: forms::by_editor_id(LIGHT),
        claimed: None,
    };
    if state.category.is_none() || state.fire.is_none() || state.light.is_none() {
        warn("lighting campfires: the recipe category, the fire or the light is not in this load order; nothing will be lit");
    }
    STATE.with_borrow_mut(|s| *s = state);
    if let Err(e) = events_v02::subscribe(EventKindV02::CrosshairTarget) {
        warn(&format!("lighting campfires: no crosshair events: {}", e.message));
    }
    log::write(log::Level::Info, "lighting cold campfires is on");
}

/// Whether reference `r` is a campfire.
fn is_campfire(r: u32, category: u32) -> bool {
    let Ok(base) = refs::base(r) else { return false };
    forms::form_type(base).is_ok_and(|t| t == "ACTI")
        && world_read_v04::script_forms(base).is_ok_and(|named| named.contains(&category))
}

/// Whether a fire burns at reference `r`.
fn burns(r: u32) -> bool {
    let near = world_read_v04::refs_near(r, FIRE_NEAR, &["LIGH".to_string(), "MSTT".to_string()], 64).unwrap_or_default();
    near.into_iter().any(|other| {
        let Ok(base) = refs::base(other) else { return false };
        match forms::form_type(base).as_deref() {
            Ok("LIGH") => true,
            Ok("MSTT") => forms::model_path(base).is_some_and(|m| m.to_ascii_lowercase().contains("fire")),
            _ => false,
        }
    })
}

/// The second action follows the crosshair: on a cold campfire, off anything else.
fn claim(target: Option<u32>) {
    let (on, category, ready, claimed) =
        STATE.with_borrow(|s| (s.on, s.category, s.fire.is_some() && s.light.is_some(), s.claimed));
    let cold = match (target, category) {
        (Some(r), Some(category)) if on && ready && is_campfire(r, category) && !burns(r) => Some(r),
        _ => None,
    };
    if cold == claimed {
        return;
    }
    match cold {
        Some(r) => {
            let (word, activate) = (lang_v04::translate(WORD), lang_v04::translate(ACTIVATE_WORD));
            if let Err(e) = second_action_v04::set_second_action(r, &word, Some(&activate)) {
                warn(&format!("lighting campfires: no second action: {}", e.message));
                return;
            }
        }
        None => second_action_v04::clear_second_action(),
    }
    STATE.with_borrow_mut(|s| s.claimed = cold);
}

/// The crosshair moved to another reference, or off one.
pub fn on_event_v02(event: &EventV02) {
    if let EventV02::CrosshairTarget(info) = event {
        claim(info.current);
    }
}

/// Ready Item on the claimed campfire: light it, if it is still cold.
pub fn on_second_action(target: u32) {
    let (claimed, fire, light) = STATE.with_borrow(|s| (s.claimed, s.fire, s.light));
    let (Some(fire), Some(light)) = (fire, light) else { return };
    if claimed != Some(target) || burns(target) {
        claim(Some(target));
        return;
    }
    // The light first: a fire with no light would count as burning for good, a light
    // with no fire is the lesser fault and is taken back.
    let lamp = match refs::place_at(light, target, 1) {
        Ok(lamp) => lamp,
        Err(e) => {
            warn(&format!("campfire {target:#010x}: the light was not placed: {}", e.message));
            return;
        }
    };
    match refs::place_at(fire, target, 1) {
        Ok(flames) => {
            log::write(log::Level::Info, &format!("campfire {target:#010x} lit (fire {flames:#010x}, light {lamp:#010x})"));
        }
        Err(e) => {
            warn(&format!("campfire {target:#010x}: the fire was not placed: {}", e.message));
            let _ = refs::disable(lamp, false);
        }
    }
    // Lit or not, see again what the crosshair is on: a lit campfire has no second action.
    claim(Some(target));
}
