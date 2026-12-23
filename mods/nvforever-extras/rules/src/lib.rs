// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of NVForever Extras' games.
//!
//! Plain Rust with no game calls: the mod (`../src`) draws them and settles the caps.
//! Kept in a crate of its own so that `cargo test` runs them on the machine that builds
//! the mod; the mod itself is a WebAssembly component and its game calls only exist
//! inside the game.

pub mod drink_bar;
pub mod drink_contest;
pub mod drink_session;
