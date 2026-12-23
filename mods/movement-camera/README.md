# Movement & Camera

NVForever's own optional movement and third-person camera features, as one code
mod with a switch for each ([plan](https://github.com/LootJunkieAzza/NVForever/issues/9744)).
None of them is in the original game, and every switch is off at first.

## In this version

- **Holstered camera spot**: in third person with your weapon away, the camera
  sits at a spot of its own and goes back over your shoulder as you draw. It is
  straight behind you unless you move it with the two sliders.

## Good to know

- NVForever still has this feature as rows of its own (Settings, Gameplay,
  Camera). Leave those off while you use the mod: with both on, the camera moves
  twice.
- While you circle the camera around yourself, it sits off to one side instead of
  centring on you. The game does not tell code mods that the camera circles.

## Permissions

`game.write` is what any call of a script function needs. The mod only asks
questions with it (first or third person, weapon out, in a conversation, the
shoulder settings) and changes nothing in the game. `input.bind` is the
permission for camera layers; the mod adds no key.
