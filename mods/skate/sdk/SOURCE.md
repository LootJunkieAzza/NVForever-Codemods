# Where this SDK copy comes from

A copy of NVForever's Rust guest SDK (`crates/nvforever-codemod`, MIT OR Apache-2.0)
from the branch that adds the two 0.3 interfaces this mod needs:

- `pad-input` (LootJunkieAzza/NVForever#8005), the right stick's every reading of a frame;
- `player-facing` (LootJunkieAzza/NVForever#8074), the player's heading held by the mod.

Replace it with the published SDK (or a git dependency on NVForever) once both are on
NVForever's main. Nothing here is changed from the source.
