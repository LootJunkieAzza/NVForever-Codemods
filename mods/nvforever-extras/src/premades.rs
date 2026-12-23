// SPDX-License-Identifier: GPL-3.0-or-later
//! Split screen's premade characters (NVForever's own, not in the original game).
//!
//! In a split-screen game player 2 picks a ready-made character instead of making one.
//! The four here are offered through `split-premades-v04`; the engine builds each one's
//! save (level 1, the kit a new character leaves Doc Mitchell's house with for its tagged
//! skills, outside that house with the opening done). The engine has no premade of its
//! own: with this part off, player 2 has only player 1's current character.
//!
//! The names and builds are NVForever's design, as they were in its engine
//! (NVForever #9735). Each S.P.E.C.I.A.L. adds up to 40, as the character creator's does.

use nvforever_codemod::v04::{split_premades_v04, PremadeDef};
use nvforever_codemod::{config, log};

/// Skill codes (the game's actor values).
const ENERGY_WEAPONS: u16 = 34;
const EXPLOSIVES: u16 = 35;
const LOCKPICK: u16 = 36;
const MELEE_WEAPONS: u16 = 38;
const REPAIR: u16 = 39;
const SCIENCE: u16 = 40;
const GUNS: u16 = 41;
const SNEAK: u16 = 42;
const SPEECH: u16 = 43;
const SURVIVAL: u16 = 44;
const UNARMED: u16 = 45;

/// Name, Strength to Luck, the three tagged skills, the trait's perk by Editor ID.
const PREMADES: [(&str, [u8; 7], [u16; 3], &str); 4] = [
    ("Ranger", [5, 7, 5, 4, 5, 8, 6], [GUNS, SNEAK, SURVIVAL], "TriggerDiscipline"),
    ("Bruiser", [8, 5, 8, 3, 4, 6, 6], [MELEE_WEAPONS, UNARMED, REPAIR], "HeavyHanded"),
    ("Talker", [4, 5, 5, 8, 8, 5, 5], [SPEECH, SCIENCE, ENERGY_WEAPONS], "GoodNatured"),
    ("Scout", [4, 6, 5, 4, 6, 7, 8], [SNEAK, EXPLOSIVES, LOCKPICK], "SmallFrame"),
];

/// Register the four, unless the switch is off.
pub fn init() {
    if !config::get_bool("split_premades").unwrap_or(true) {
        return;
    }
    let mut taken = 0;
    for (name, special, tags, trait_edid) in PREMADES {
        let spec = PremadeDef {
            name: name.to_string(),
            special: special.to_vec(),
            tags: tags.to_vec(),
            trait_editor_id: Some(trait_edid.to_string()),
        };
        match split_premades_v04::register_premade(&spec) {
            Ok(()) => taken += 1,
            Err(e) => log::write(log::Level::Warn, &format!("premade {name} was not taken: {}", e.message)),
        }
    }
    log::write(log::Level::Info, &format!("split screen: {taken} premade characters registered"));
}
