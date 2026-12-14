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
  Getting on, the weapon goes away (`player-facing.put-weapon-away`) and the front foot
  steps up onto the deck from the standing pose; getting off, the body steps down while
  the board rolls on (`loose.rs`). A bail throws the board, tumbling, and the rider sits
  down hard, gets up and steps back on. The rider is built only on a calm pose read
  with the hands down, so a weapon held out never ends up in the rider's arms.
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
| Grind (50-50) | land a pop on a rail, a log or a ledge's edge, lined up with it | same |
| Nosegrind / 5-0 | hold the left stick forward / back as you land on it | hold W / S |
| Boardslide | come in across the line, or hold the left stick sideways as you land | hold A or D |
| Keep the balance on a line | steer away from the lean | A / D |
| Pop off a line | any trick input, flips too | Space (+ Q/E/Z/C) |

Grinds find their line with rays straight down (`spatial-query.raycast`): a row of
rays across the board's path finds a top with a sudden drop beside it (a ledge) or on
both sides (a rail or log), and a second row ahead gives its direction, so curved and
sloped lines are followed. A short gap (between two logs) is grinded across; the grind
ends at the line's end, when too slow, when the player is held back, or when the
balance goes (a fall).

Trick input reads every stick reading between two frames (NVForever's `pad-input`), so
flicks register the same at any frame rate.
