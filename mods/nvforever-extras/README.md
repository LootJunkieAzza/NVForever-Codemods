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

## What is not in it yet

The minigames and other extras (poker, arm wrestling, the drinking contest, lighting
campfires, darts, pool, Five Finger Fillet, grass fires) move here one by one as the
code-mod API each needs exists. NVForever #6538 has the list.

## Needs

NVForever with Code Mods API 0.4 including `content-v04` and `coop-revive-v04`
(NVForever #9738, #9741).

Names and descriptions are in English only for now: a code mod has no language
files yet.
