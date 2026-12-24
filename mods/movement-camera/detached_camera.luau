--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The detached camera: 360-degree movement in third person. Ported from NVForever's
-- engine/nvf-play/src/control.rs. This decides what your body does; the engine turns it, the
-- camera and the movement keys.

export type DetachedSettings = {
    -- "Full", "Not with the weapon out" or "Off".
    sneak: string,
    weapon_out: boolean,
    pause_for_idles: boolean,
}

export type Posture = {
    sneaking: boolean,
    weapon_out: boolean,
    aiming: boolean,
    firing: boolean,
    idling: boolean,
}

-- Your body keeps facing the camera's way for this many seconds after your last shot.
local FIRE_HOLD = 2

local fired = 0

local function reset()
    fired = 0
end

-- What your body does this frame: "travel", "face" or "hold".
local function step(s: DetachedSettings, now: Posture, dt: number): string
    fired = if not now.weapon_out then 0 elseif now.firing then FIRE_HOLD else math.max(fired - dt, 0)
    if now.idling and s.pause_for_idles then
        return "hold"
    end
    local travels: boolean
    if now.sneaking then
        travels = s.sneak == "Full" or (s.sneak == "Not with the weapon out" and not now.weapon_out)
    else
        travels = s.weapon_out or not now.weapon_out
    end
    if travels and not (now.weapon_out and (now.aiming or fired > 0)) then
        return "travel"
    end
    return "face"
end

DetachedCamera = { step = step, reset = reset }
