# Movement & Camera

NVForever's own optional movement and third-person camera features, as one code
mod with a switch for each ([plan](https://github.com/LootJunkieAzza/NVForever/issues/9744)).
None of them is in the original game, and every switch is off at first.

## In this version

- **Holstered camera spot**: in third person with your weapon away, the camera
  sits at a spot of its own and goes back over your shoulder as you draw. It is
  straight behind you unless you move it with the two sliders.
- **Closer camera while aiming**: in third person, aiming a gun brings the camera
  in close behind your right shoulder, never farther out than the mouse wheel has
  it. Letting go takes it back. Fists and melee weapons leave it where it is.

## Good to know

- It needs an NVForever with the code-mod interface `third-person-camera`
  ([NVForever#9752](https://github.com/LootJunkieAzza/NVForever/issues/9752)).
- NVForever still has these features as rows of its own (Settings, Gameplay,
  Camera). Where both ask for a spot, the mod's is used.

## Permissions

`game.read` tells the mod whether your weapon is out and whether you aim;
`input.bind` is the permission for camera changes. The mod adds no key and changes
nothing else in the game.
