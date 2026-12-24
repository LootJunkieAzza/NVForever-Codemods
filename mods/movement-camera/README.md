# Movement & Camera

NVForever's own optional movement and third-person camera features, as one code
mod with a switch for each ([plan](https://github.com/LootJunkieAzza/NVForever/issues/9744)).
None of them is in the original game, and every switch is off at first.

## In this version

- **Detached camera**: in third person the mouse turns the camera around you, not you,
  and you turn to run whichever way you push. Drawing your weapon, aiming or firing
  turns you to face where the camera looks. Options for sneaking, moving with the
  weapon out, special idles, the lean and how quickly you turn.
- **Holstered camera spot**: in third person with your weapon away, the camera
  sits at a spot of its own and goes back over your shoulder as you draw. It is
  straight behind you unless you move it with the two sliders.
- **Closer camera while aiming**: in third person, aiming a gun brings the camera
  in close behind your right shoulder, never farther out than the mouse wheel has
  it. Letting go takes it back. Fists and melee weapons leave it where it is.
- **Vanity camera on a key**: in third person, double-tap a key (Z at first) to
  swing the camera around you with the mouse. Double-tap again to end it; moving,
  a menu or leaving third person ends it too. The key, how fast the camera swings
  and how far out it goes are yours to set.
- **Third-person body motion**: in third person your body leans into a run, trails
  its movement, turns its legs into a diagonal run and sways on quick turns; your
  head follows the view, and the camera bobs softly and comes down indoors. Each
  part has its own slider or switch.
- **Sprint**: a key of your choice runs faster for Action Points, held or as a
  toggle. Stopping low on points leaves you out of breath, with a heartbeat.
- **Movement inertia**: you speed up, glide to a stop and brake before turning,
  crouching eases, and hard landings slow you. **Movement weight** makes it lighter.
- **Camera motion**: in first person the view bobs with your steps, breathes, gets
  out of breath after running and jolts when you are hit.
- **Weapon handling**: drawing, putting away and aiming take longer, longer still for
  heavy weapons, and less with high Agility and Strength. Movement weight lightens it.
- **Animation smoothing**: first-person drawing, aiming, attacks and reloads ease in
  and settle softly.

## Good to know

- Z is also the game's Grab key. NVForever's own row waits to see whether you tap or
  hold; this mod cannot, so tapping Z at something you can lift may pick it up and
  drop it. Set another key to avoid that.
- Use either this mod's vanity camera or NVForever's own row, not both on one key.
- It needs an NVForever with the code-mod interface `third-person-camera`
  ([NVForever#9752](https://github.com/LootJunkieAzza/NVForever/issues/9752),
  [NVForever#9756](https://github.com/LootJunkieAzza/NVForever/issues/9756),
  [NVForever#9799](https://github.com/LootJunkieAzza/NVForever/issues/9799)),
  `third-person-body`
  ([NVForever#9757](https://github.com/LootJunkieAzza/NVForever/issues/9757)),
  `player-gait`
  ([NVForever#9761](https://github.com/LootJunkieAzza/NVForever/issues/9761)) and
  `first-person-feel`
  ([NVForever#9797](https://github.com/LootJunkieAzza/NVForever/issues/9797)).
- NVForever still has these features as rows of its own (Settings, Gameplay,
  Camera). Where both are on, the mod's is used.

## Permissions

`game.read` tells the mod what you do and what you hold;
`input.bind` is the permission for camera changes and for the mod's keys;
`physics.write` is for sprint, inertia and weapon handling; `ui` is for the message when you cannot
sprint.
The mod changes nothing else in the game.
