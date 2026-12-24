--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- Sprint: a key runs faster for Action Points. Ported from NVForever's
-- engine/nvf-play/src/sprint.rs. This decides when you sprint, what it costs and how out of
-- breath it leaves you; the engine eases the speed, spends the points and shows it.

export type SprintSettings = {
    -- A press starts and stops it, instead of holding the key.
    toggle: boolean,
}

-- A full sprint is this many times your run, for this many Action Points a second.
local SPEED, POINTS_PER_SECOND = 1.45, 10
-- Under this share ahead (1 straight ahead, 0.71 diagonally) there is no sprint.
local LEAST_AHEAD = 0.4
-- Stopping with Action Points under this share of the most leaves you out of breath, by at
-- least WINDED_LEAST and fully at none; it comes on and fades over these seconds.
local WINDED_BELOW, WINDED_LEAST = 0.2, 0.35
local WINDED_ONSET, WINDED_FADE = 0.6, 6
-- After a sprint the heartbeat sounds under these shares of the most.
local HEART_SLOW_BELOW, HEART_FAST_BELOW = 0.4, 0.2

-- A critically damped spring closes 95% of its way in x = SPRING_95.
local SPRING_95 = 4.7438646

-- The engine's settling curve (nvf-assets anim_blend.rs `settle`): brisk after a soft start,
-- slow to rest at the end.
local SHARPNESS = 6
local function settle(u: number): number
    local x = math.clamp(u, 0, 1)
    local tail = math.exp(-SHARPNESS)
    local norm = 1 - (1 + SHARPNESS) * tail
    local spring = (1 - (1 + SHARPNESS * x) * math.exp(-SHARPNESS * x)) / norm
    return spring - SHARPNESS * SHARPNESS * tail / norm * x * x * (x - 1)
end

local function direction_share(ahead: number, aside: number): number
    local len = math.sqrt(ahead * ahead + aside * aside)
    if ahead <= 0 or len < 1e-4 then
        return 0
    end
    return math.clamp((ahead / len - LEAST_AHEAD) / (1 - LEAST_AHEAD), 0, 1)
end

local sprinting, spent_out, was_held, latched = false, false, false, false
-- A sprint ran and the Action Points have not come back since.
local after_sprint = false
-- Out of breath: the strength at the last stop, the seconds since, and the shown value and
-- its rate of change.
local peak, since, breath, breath_rate = 0, 0, 0, 0

local function reset()
    sprinting, spent_out, was_held, latched, after_sprint = false, false, false, false, false
    peak, since, breath, breath_rate = 0, 0, 0, 0
end

local function breath_target(): number
    return peak * (1 - settle(since / WINDED_FADE))
end

local function step_breath(dt: number)
    since += dt
    local target = breath_target()
    -- One exact step of a critically damped spring.
    local omega = SPRING_95 / WINDED_ONSET
    local x = breath - target
    local pull = breath_rate + omega * x
    local fade = math.exp(-omega * dt)
    breath = target + (x + pull * dt) * fade
    breath_rate = (breath_rate - omega * pull * dt) * fade
    if target <= 0 and math.abs(breath) < 1e-4 and math.abs(breath_rate) < 1e-3 then
        peak, breath, breath_rate = 0, 0, 0
    end
end

-- Why there is no sprint, or nil. The first two are the player's own doing.
local function blocked(g: any, wanted: boolean, pressed_off: boolean): string?
    if pressed_off or not wanted then
        return "let go"
    elseif g.aiming or g.attacking or g.reloading or g.swapping_weapon then
        return "busy"
    elseif g.sneaking then
        return "sneaking"
    elseif g.overencumbered then
        return "overencumbered"
    elseif g.in_water or g.toddler then
        return "slowed"
    elseif direction_share(g.ahead, g.aside) <= 0 then
        return "not ahead"
    elseif spent_out or (not g.action_points_free and g.action_points <= 1e-4) then
        return "out of points"
    end
    return nil
end

-- One tick for the player as `g` (nvf.player_gait.state()) has them, the key held or not:
-- the sprint to set, and why a new press did not sprint.
local function step(s: SprintSettings, g: any, held: boolean, dt: number): (any, string?)
    local pressed = held and not was_held
    was_held = held
    local pressed_off = false
    local wanted = held
    if s.toggle then
        if pressed then
            pressed_off = latched
            latched = not latched
        end
        wanted = latched
    else
        latched = false
    end
    if not wanted then
        spent_out = false
    end
    local why = blocked(g, wanted, pressed_off)
    if why ~= nil then
        latched = false
    end
    if why == "out of points" and sprinting then
        -- Run out: the key has to be let go first.
        spent_out = true
    end
    local now = why == nil
    local left = if g.action_points_free or g.action_points_most <= 0
        then 1
        else math.clamp(g.action_points / g.action_points_most, 0, 1)
    if sprinting and not now and left < WINDED_BELOW then
        local strength = WINDED_LEAST + (1 - WINDED_LEAST) * (1 - left / WINDED_BELOW)
        peak = math.max(strength, breath_target())
        since = 0
    end
    sprinting = now
    step_breath(dt)

    after_sprint = (after_sprint or now) and (now or left < HEART_SLOW_BELOW)
    local heart = "off"
    if after_sprint and left < HEART_SLOW_BELOW then
        heart = if left < HEART_FAST_BELOW then "fast" else "slow"
    end
    return {
        share = if now then direction_share(g.ahead, g.aside) else 0,
        speed = SPEED,
        action_points_per_second = POINTS_PER_SECOND,
        winded = math.clamp(breath, 0, 1),
        heartbeat = heart,
    },
        if pressed then why else nil
end

Sprint = { step = step, reset = reset }
