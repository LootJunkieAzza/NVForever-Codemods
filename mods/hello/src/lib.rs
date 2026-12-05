// SPDX-License-Identifier: MIT OR Apache-2.0
//! The smallest working NVForever code mod: one line in the log when it loads,
//! one when the game closes. It asks for no permissions, so it only uses the
//! interfaces every mod gets (log, game time, random, codemod).

wit_bindgen::generate!({
    path: "wit",
    world: "code-mod",
});

use nvforever::api::{codemod, game_time, log, random};

/// Greetings to pick from, so two loads do not always read the same.
const GREETINGS: [&str; 4] = [
    "Hello from the Mojave",
    "Hello, courier",
    "Patrolling the wasteland, hello",
    "Hello from a code mod",
];

struct Hello;

impl Guest for Hello {
    fn init() -> Result<(), String> {
        let id = codemod::self_id();
        let version = codemod::is_loaded(&id).unwrap_or_else(|| "?".into());
        let greeting = GREETINGS[random::next_u32() as usize % GREETINGS.len()];
        let hour = game_time::game_hour();
        log::write(
            log::Level::Info,
            &format!(
                "{greeting}! {id} {version} loaded on API {} at frame {}, game hour {:02}:{:02}.",
                codemod::api_version(),
                game_time::frame(),
                hour.floor() as u32,
                (hour.fract() * 60.0).floor() as u32,
            ),
        );
        Ok(())
    }

    fn on_visual_tick(_dt: f32) {}

    fn on_config_changed(_key: String) {}

    fn on_shutdown() {
        log::write(
            log::Level::Info,
            &format!("Goodbye after {} frames.", game_time::frame()),
        );
    }
}

export!(Hello);
