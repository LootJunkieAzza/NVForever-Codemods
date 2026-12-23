# NVForever Extras

The content NVForever adds that the original game does not have, in one code mod
(NVForever #6538). The engine has none of it built in: with this mod off, or not
installed, the game and co-op play as they do without it. Each part has its own
switch in the mod's settings.

## What is in it

### Co-op perks (`coop_perks`, on by default)

Two perks, offered at a level-up only in a co-op game, from level 2, each needing
Medicine 30 and Charisma 5:

- **Healing Hands**: a player you revive is also cured of all radiation.
- **Quack Surgeon**: you revive with an alcoholic drink in place of a Stimpak, the
  cheapest one you carry; a Stimpak is used only when you carry no drink.

Reviving itself is the engine's and needs no mod. For Healing Hands, both players
need this mod: the reviver's copy tells the revived player's copy, which acts only
on a message from the player who has just revived it.

The perks' pictures are the game's own perk pictures (nothing is shipped): the ones
the PERK records BetterHealing and LivingAnatomy name.

### Lighting campfires (`light_campfires`, off by default)

Many of the game's campfires stand cold, and the game has no way to light one. With
the switch on, a campfire under the crosshair with no fire at it shows a second action,
"Light fire", on Ready Item; Activate still opens crafting. Lighting places a small fire
and an orange light at it. They are saved with the game, so a lit campfire stays lit,
and nothing puts it out. A campfire another plugin makes from the game's campfire
scripts counts too. The switch is read when a game starts.

### Split screen's premade characters (`split_premades`, on by default)

In a split-screen game player 2 picks a ready-made character instead of making one:
Ranger, Bruiser, Talker or Scout, each at level 1 with its own S.P.E.C.I.A.L., three
tagged skills and one trait. The engine gives each what a new character leaves Doc
Mitchell's house with, and starts it outside that house. With this part off, player 2
has only a copy of player 1's current character.

### The drinking contest (in progress, not playable)

The contest's rules are in `rules/` (the circles, the drinks, the pushes, Endurance, the
NPC drinkers; the same on every machine from one seed), with their tests. The rest is
not written: the bottle on the Prospector Saloon's bar, the stake page, the screen, the
marks, passing out, the win shot, and co-op.

## What is not in it yet

The minigames and other extras (poker, arm wrestling, the rest of the drinking contest,
darts, pool, Five Finger Fillet, grass fires) move here one by one as the
code-mod API each needs exists. NVForever #6538 has the list.

## Needs

NVForever with Code Mods API 0.4 including `content-v04`, `coop-revive-v04`,
`second-action-v04`, `world-read-v04`, `lang-v04` and `split-premades-v04`
(NVForever #9738, #9741, #9751, #9754, #9755).

## Building and testing

`cargo build --release --target wasm32-wasip2` builds the mod. `cargo test` in `rules/`
runs the games' rules on your machine; the mod itself only runs inside the game.

## Languages

The mod's words are in `assets/lang/<id>.toml`, one file per language NVForever has
(German, Spanish, French, Italian, Korean, Brazilian Portuguese, Russian, Chinese);
English is in the code. They are the lines NVForever's own `lang/` files had for these
features.

## Licence

GPL-3.0-or-later, as NVForever: the rules, the words and their translations came out of
NVForever's engine.
