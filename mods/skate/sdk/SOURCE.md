# Where this SDK copy comes from

A copy of NVForever's Rust guest SDK (`crates/nvforever-codemod`, MIT OR Apache-2.0)
from the branch that adds the two 0.3 interfaces this mod needs:

- `pad-input` (LootJunkieAzza/NVForever#8005), the right stick's every reading of a frame;
- `player-facing` (LootJunkieAzza/NVForever#8074), the player's heading held by the mod;
- `visual-share` (LootJunkieAzza/NVForever#8088), the pose's inputs handed from gameplay to the
  visual tick (the two instances share no memory).
- `player-facing.put-weapon-away` (on the same branch), the weapon holstered on getting on.

Replace it with the published SDK (or a git dependency on NVForever) once all are on
NVForever's main. Nothing here is changed from the source.
