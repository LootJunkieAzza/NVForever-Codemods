--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- Weapon handling: how fast a weapon is drawn, put away and aimed by its weight and your
-- Agility and Strength. Ported from NVForever's engine/nvf-play/src/inertia.rs.

export type Feel = {
    weapon_weight: number?,
    agility: number,
    strength: number,
    draw: number,
    aim_up: number,
    aim_down: number,
}

-- Seconds a pistol takes to come up to the eye and to go down.
local AIM_IN, AIM_OUT = 0.6, 0.55
-- How much Agility and Strength count for a light, medium and heavy weapon.
local AGILITY_SHARE, STRENGTH_SHARE = { 1, 0.6, 0.3 }, { 0.3, 0.6, 1 }
-- Two low attributes together cost no more than Agility 1 does in the game.
local LEAST_RATE = 0.6
-- The share of the attributes' gain or loss that aiming takes.
local AIM_SHARE = 0.4

local function smoothstep(from: number, to: number, x: number): number
    local t = math.clamp((x - from) / (to - from), 0, 1)
    return t * t * (3 - 2 * t)
end

local function attribute_rate(weight: number, agility: number, strength: number): number
    local light = 1 - smoothstep(3, 8, weight)
    local heavy = smoothstep(10, 18, weight)
    local class = { light, math.max(1 - light - heavy, 0), heavy }
    local a, s = math.clamp(agility, 1, 10) - 5, math.clamp(strength, 1, 10) - 5
    local rate = 1
    for i, part in class do
        rate += 0.1 * part * (a * AGILITY_SHARE[i] + s * STRENGTH_SHARE[i])
    end
    return math.max(rate, LEAST_RATE)
end

-- The pace for what `feel` says is in hand. Only the time over the game's own goes by the
-- movement weight (0.25 to 1), so nothing is ever quicker than in the game.
local function pace(feel: Feel, movement_weight: number)
    -- A fist counts as a light weapon.
    local w = feel.weapon_weight or 1
    local rate = attribute_rate(w, feel.agility, feel.strength)
    local function over(own: number, handled: number): number
        return own + math.max(handled - own, 0) * movement_weight
    end

    local draw = (1.5 + 0.3 * smoothstep(2, 8, w) + 0.6 * smoothstep(8, 20, w)) / rate
    local aim = (0.9 + 0.1 * smoothstep(0.5, 3, w) + 0.35 * smoothstep(3, 20, w)) / (1 + AIM_SHARE * (rate - 1))
    local hands = 1
    if feel.weapon_weight ~= nil then
        hands = 0.85 + 0.15 * smoothstep(0.5, 3, w) + 0.5 * smoothstep(3, 20, w)
    end
    return {
        draw = 1 / over(1 / feel.draw, draw),
        aim_up = over(feel.aim_up, AIM_IN * aim),
        aim_down = over(feel.aim_down, AIM_OUT * aim),
        hands = if hands > 1 then over(1, hands) else hands,
    }
end

WeaponHandling = { pace = pace }
