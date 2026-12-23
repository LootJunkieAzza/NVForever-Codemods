// SPDX-License-Identifier: GPL-3.0-or-later
//! NVForever Extras: the content NVForever adds that the original game does not
//! have, in one code mod (NVForever #6538). The engine has none of it built in.
//!
//! # Lighting campfires
//!
//! See [`campfire`]: a second action on a cold campfire that places a fire and a light.
//!
//! # Split screen's premade characters
//!
//! See [`premades`]: four ready-made characters for player 2.
//!
//! # Co-op perks
//!
//! Healing Hands and Quack Surgeon, registered through the content registry
//! (`content-v04.define-perk-v04`): one rank, playable, from level 2, Medicine 30 and
//! Charisma 5, offered only in a co-op game. The names and descriptions are
//! NVForever's own words, shown in the player's language (`assets/lang/`).
//!
//! What they do rides on the engine's co-op revive through `coop-revive-v04`; the
//! revive itself is the engine's.
//!
//! - **Quack Surgeon** (the reviver's game): while a player is down, the mod claims
//!   the cheapest alcoholic drink carried as the revive's item
//!   (`set-revive-item`). With no drink, or without the perk, it takes its claim
//!   back and the engine uses a Stimpak. The engine checks every claim itself.
//! - **Healing Hands** (both games): when this player's revive took
//!   (`revive-given`) and it has the perk, the mod sends the revived player a
//!   message. That player's copy of the mod acts on it only when it comes from the
//!   player its own `revived` event named, within [`CURE_WINDOW_HOURS`] of it, and then
//!   takes the player's rads to 0. A message with no matching revive does nothing.
//!
//! What is alcohol: an ingestible of equipment type 13 that has the base effect
//! `ChemRedINAlcohol` (the poisons share the equipment type and lack the effect).

mod campfire;
mod drink;
mod premades;

use nvforever_codemod::export_codemod_v04;
use nvforever_codemod::v02::PerkDef;
use nvforever_codemod::v03::{coop_net, events_v03, EventKindV03, EventV03};
use nvforever_codemod::v04::{
    content_v04, coop_revive_v04, lang_v04, CodeModV04, CoopReviveEvent, CoopReviveEventKind,
    PerkExtras, PerkRequirement,
};
use nvforever_codemod::{actors, config, forms, game_time, inventory, log, script, Value};
use std::cell::RefCell;

/// The player's reference.
const PLAYER: u32 = 0x14;
/// Actor value codes: Charisma and Medicine.
const CHARISMA: u16 = 8;
const MEDICINE: u16 = 36;
/// Both perks' level and requirements.
const LEVEL: u8 = 2;
const NEED_MEDICINE: f32 = 30.0;
const NEED_CHARISMA: f32 = 5.0;
/// The game's own perk pictures, under `textures\`.
const HEALING_HANDS_ICON: &str = r"interface\icons\pipboyimages\perks\perk_better_healing.dds";
const QUACK_SURGEON_ICON: &str = r"interface\icons\pipboyimages\perks\perk_living_anatomy.dds";
/// The equipment type of a drink (and of a poison).
const EQUIP_ALCOHOL: f64 = 13.0;
/// The base effect every alcoholic drink has.
const ALCOHOL_EFFECT: &str = "ChemRedINAlcohol";
/// The channel of the "cure your rads" message between two copies of this mod.
const CURE_CHANNEL: &str = "healing-hands";
/// How long after a revive its reviver's cure is taken, in game hours (about six
/// seconds of play at the default timescale of 30).
const CURE_WINDOW_HOURS: f32 = 0.05;

#[derive(Default)]
struct State {
    /// Whether the co-op perks are on (`coop_perks` in the mod's settings).
    perks_on: bool,
    healing_hands: Option<u32>,
    quack_surgeon: Option<u32>,
    alcohol_effect: Option<u32>,
    /// Who revived this player last, and at what game hour (days and hours as one
    /// number of hours).
    revived: Option<(u32, f64)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn info(text: &str) {
    log::write(log::Level::Info, text);
}

fn warn(text: &str) {
    log::write(log::Level::Warn, text);
}

/// The game's clock as one number of hours.
fn now_hours() -> f64 {
    f64::from(game_time::game_days_passed()) * 24.0
}

fn number(v: Result<Value, nvforever_codemod::types::Error>) -> f64 {
    match v {
        Ok(Value::Int(n)) => f64::from(n),
        Ok(Value::Number(n)) => n,
        _ => 0.0,
    }
}

/// Whether the player has `perk`.
fn has_perk(perk: Option<u32>) -> bool {
    perk.is_some_and(|p| number(script::call("HasPerk", Some(PLAYER), &[Value::Form(p)])) > 0.0)
}

/// Whether `item` is an alcoholic drink.
fn is_alcohol(item: u32, alcohol_effect: u32) -> bool {
    if number(script::call("GetEquipType", None, &[Value::Form(item)])) != EQUIP_ALCOHOL {
        return false;
    }
    let effects = number(script::call("GetNumEffects", None, &[Value::Form(item)])) as i32;
    (0..effects.clamp(0, 32)).any(|i| {
        matches!(script::call("GetNthEffectBase", None, &[Value::Form(item), Value::Int(i)]), Ok(Value::Form(f)) if f == alcohol_effect)
    })
}

/// The cheapest alcoholic drink the player carries (ties: the lower form id).
fn cheapest_drink(alcohol_effect: u32) -> Option<u32> {
    inventory::items(PLAYER)
        .into_iter()
        .filter(|s| s.count > 0 && is_alcohol(s.item, alcohol_effect))
        .map(|s| (forms::value(s.item).unwrap_or(0), s.item))
        .min()
        .map(|(_, item)| item)
}

/// Quack Surgeon: claim the drink a revive would use, or take the claim back.
fn refresh_revive_item() {
    let (on, quack, effect) = STATE.with_borrow(|s| (s.perks_on, s.quack_surgeon, s.alcohol_effect));
    let someone_down = !coop_revive_v04::downed_peers().is_empty();
    let item = match effect {
        Some(effect) if on && someone_down && has_perk(quack) => cheapest_drink(effect),
        _ => None,
    };
    if let Err(e) = coop_revive_v04::set_revive_item(item) {
        warn(&format!("the revive item could not be set: {}", e.message));
    }
}

fn define_perk(key: &str, name: &str, description: &str, icon: &str) -> Option<u32> {
    // In the player's language where this mod has the line (`assets/lang/`).
    let spec = PerkDef {
        key: key.into(),
        clone_from: None,
        name: lang_v04::translate(name),
        description: lang_v04::translate(description),
        min_level: LEVEL,
        ranks: 1,
        playable: true,
    };
    let extras = PerkExtras {
        icon: Some(icon.into()),
        requirements: vec![
            PerkRequirement { actor_value: MEDICINE, at_least: NEED_MEDICINE },
            PerkRequirement { actor_value: CHARISMA, at_least: NEED_CHARISMA },
        ],
        coop_only: true,
    };
    match content_v04::define_perk_v04(&spec, &extras) {
        Ok(form) => Some(form.form_id),
        Err(e) => {
            warn(&format!("perk {key} was not registered: {}", e.message));
            None
        }
    }
}

struct Extras;

impl CodeModV04 for Extras {
    fn init() -> Result<(), String> {
        campfire::init();
        premades::init();
        drink::init();
        let perks_on = config::get_bool("coop_perks").unwrap_or(true);
        if !perks_on {
            info("co-op perks are off in the settings");
            return Ok(());
        }
        let healing_hands = define_perk(
            "coop-healing-hands",
            "Healing Hands",
            "Co-op only. Your touch does more than patch a friend up: anyone you revive gets back on their feet with every rad flushed out of their system.",
            HEALING_HANDS_ICON,
        );
        let quack_surgeon = define_perk(
            "coop-quack-surgeon",
            "Quack Surgeon",
            "Co-op only. Who needs a Stimpak? You can revive a downed friend with a bottle of liquor instead. A Stimpak is used only when you have nothing to drink.",
            QUACK_SURGEON_ICON,
        );
        let alcohol_effect = forms::by_editor_id(ALCOHOL_EFFECT);
        if alcohol_effect.is_none() {
            warn("no ChemRedINAlcohol effect in this load order: Quack Surgeon finds no drink");
        }
        STATE.with_borrow_mut(|s| {
            *s = State { perks_on, healing_hands, quack_surgeon, alcohol_effect, revived: None };
        });
        for kind in [
            CoopReviveEventKind::PlayerDowned,
            CoopReviveEventKind::PlayerUp,
            CoopReviveEventKind::ReviveGiven,
            CoopReviveEventKind::Revived,
        ] {
            coop_revive_v04::subscribe(kind);
        }
        events_v03::subscribe_v03(EventKindV03::NetMessage);
        info("co-op perks registered: Healing Hands, Quack Surgeon");
        Ok(())
    }

    fn on_coop_revive_event(event: CoopReviveEvent) {
        if !STATE.with_borrow(|s| s.perks_on) {
            return;
        }
        match event {
            CoopReviveEvent::PlayerDowned(_) | CoopReviveEvent::PlayerUp(_) => refresh_revive_item(),
            CoopReviveEvent::ReviveGiven(e) => {
                // Healing Hands: tell the revived player's copy of this mod.
                if has_perk(STATE.with_borrow(|s| s.healing_hands)) {
                    if let Err(err) = coop_net::send_to_peer(e.target_peer, CURE_CHANNEL, &[1], true) {
                        warn(&format!("Healing Hands could not reach player {}: {}", e.target_peer, err.message));
                    }
                }
                // The drink just used may have been the last of its kind.
                refresh_revive_item();
            }
            CoopReviveEvent::Revived(e) => {
                STATE.with_borrow_mut(|s| s.revived = Some((e.by_peer, now_hours())));
            }
        }
    }

    fn on_event(event: nvforever_codemod::Event) {
        drink::on_event(&event);
    }

    fn on_event_v02(event: nvforever_codemod::v02::EventV02) {
        campfire::on_event_v02(&event);
        drink::on_event_v02(&event);
    }

    fn on_second_action(target: u32) {
        campfire::on_second_action(target);
    }

    fn on_event_v03(event: EventV03) {
        let EventV03::NetMessage(m) = event else { return };
        if m.channel != CURE_CHANNEL {
            return;
        }
        // Only from the player who has just revived this one.
        let revived = STATE.with_borrow_mut(|s| s.revived.take_if(|(by, _)| *by == m.sender_peer));
        let Some((_, at)) = revived else { return };
        if now_hours() - at > f64::from(CURE_WINDOW_HOURS) {
            return;
        }
        let rads = actors::get_av(PLAYER, "RadiationRads").unwrap_or(0.0);
        if rads > 0.0 && actors::restore_av(PLAYER, "RadiationRads", rads).is_ok() {
            info(&format!("Healing Hands: {rads:.0} rads cured by player {}", m.sender_peer));
        }
    }
}

export_codemod_v04!(Extras);
