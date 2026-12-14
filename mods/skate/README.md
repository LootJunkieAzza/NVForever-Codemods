# Skate (in progress)

A skateboarding code mod for NVForever: ride the Mojave on a board with the
right stick's flicks for tricks, a full-body rider pose (feet planted on the deck,
hips that drop into landings, a body that leans into carves) and bails on a physical
body. It is NVForever's own work: it runs no other mod's scripts, and it uses no other
skate mod's or game's code, data, animations, sounds or tuning. The plan is on
NVForever issue #7302.

## State

- `core/`: the riding model, trick input, tricks and the rider's pose as plain Rust,
  tested natively (`cargo test` in `core/`). It doesn't depend on the engine API.
  The pose (`pose.rs`) works on the engine's own pose each frame:
  - the hips turn sideways to the board, drop with the crouch and lean into carves;
  - the chest and head turn back to look ahead;
  - two-bone IK plants both feet on the deck with the soles flat;
  - the arms go out for balance.
  It also says where to draw the board.
- `assets/`: our own board model and sounds, made from numbers by
  `tools/make_assets.py` (run it to regenerate; `--check` tells you whether the
  committed files are current). The output is byte-for-byte reproducible.
- The mod itself (`codemod.toml`, `mod.wasm`) comes once NVForever's Code Mods API 0.4
  (the character motion tier) is merged. The mod takes the player's movement and pose
  there and feeds them from `core`.

## Controls (planned)

| Action | Controller | Keyboard |
| --- | --- | --- |
| Get on / off | L3 + R3 | a key of your choice |
| Push | A (hold to keep pushing) | W |
| Steer | left stick | A / D |
| Brake | B | S |
| Crouch, then pop | right stick down, then up | Space |
| Kickflip / heelflip | right stick down, then up and out to the toe / heel side | Space + Q / E |
| Shove-it | right stick down, out to a side and back | Space + Z / C |
| Varial | right stick down, out to a side, then up | |
| Nollie | any of the above started with the stick up | |

Trick input reads every stick reading between two frames (NVForever's `pad-input`), so
flicks register the same at any frame rate.
