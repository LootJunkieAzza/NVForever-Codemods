--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- NVForever's optional movement and third-person camera features as a code mod
-- (LootJunkieAzza/NVForever#9744). In this version: the holstered camera spot, the
-- closer camera while aiming, the vanity camera on a key, and third-person body motion
-- (body_motion.luau).
--
-- This decides which spot the camera should have and when it circles the player; the engine
-- moves it, and leaves first person and conversations alone.

type Spot = { right: number, up: number, max_distance: number? }
type Orbit = { turn_across: number, turn_up_down: number, max_distance: number? }

-- The second tap of the vanity camera's key comes within this many seconds, as the engine's
-- own double taps.
local DOUBLE_TAP = 0.3
local VANITY = "vanity-camera"

local cam = nvf.third_person_camera
local body = nvf.third_person_body

-- The two features' spots; nil while the feature is off.
local holstered: Spot? = nil
local aiming: Spot? = nil

-- The spot the engine has from this mod.
local current: Spot? = nil

-- The vanity camera's turn and distance; nil while the feature is off.
local vanity: Orbit? = nil

-- The key the vanity camera's action has.
local vanity_key: string? = nil

-- Third-person body motion's settings; nil while the feature is off.
local motion: any = nil

-- Whether the engine has a body offset of this mod.
local moving_body = false

-- Seconds since the key's first tap; nil while no second tap is waited for.
local since_tap: number? = nil

local function number(key: string, default: number): number
    return config.get_float(key) or default
end

local function read_config()
    holstered = if config.get_bool("holstered-camera")
        then { right = number("holstered-camera-x", 0), up = number("holstered-camera-z", -10) }
        else nil
    aiming = if config.get_bool("aim-shoulder-camera")
        then {
            right = number("aim-shoulder-camera-x", 35),
            up = number("aim-shoulder-camera-z", 5),
            max_distance = number("aim-shoulder-camera-distance", 70),
        }
        else nil
    vanity = if config.get_bool("vanity-camera")
        then {
            turn_across = number("vanity-camera-turn", 5),
            turn_up_down = number("vanity-camera-tilt", 3),
            max_distance = number("vanity-camera-distance", 300),
        }
        else nil
    motion = if config.get_bool("body-motion")
        then {
            head_look = config.get_text("body-head-look") or "Always",
            diagonal = config.get_bool("body-diagonal") ~= false,
            lean = number("body-lean", 100) / 100,
            lag = number("body-lag", 100) / 100,
            turn_sway = number("body-turn-sway", 100) / 100,
            head_bob = number("body-head-bob", 100) / 100,
            interior_drop = number("body-interior-drop", 8),
        }
        else nil
    -- The action takes the key only once the feature is used; registered again it moves.
    local key = config.get_text("vanity-camera-key") or "Z"
    if vanity ~= nil and key ~= vanity_key then
        local handle, err = input.register_action(VANITY, key)
        if handle ~= nil then
            vanity_key = key
        else
            log.warn(`movement-camera: the key {key} cannot be used: {if err then err.message else "?"}`)
        end
    end
end

local function orbiting(): boolean
    local now = cam.state()
    return now ~= nil and now.orbiting
end

-- Whether this frame brings the second tap of the vanity camera's key.
local function double_tapped(dt: number): boolean
    local waited = if since_tap ~= nil then since_tap + dt else nil
    since_tap = if waited ~= nil and waited <= DOUBLE_TAP then waited else nil
    if not input.just_pressed(VANITY) then
        return false
    elseif since_tap ~= nil then
        since_tap = nil
        return true
    end
    since_tap = 0
    return false
end

local function vanity_tick(dt: number)
    if vanity == nil or not double_tapped(dt) then
        return
    end
    if orbiting() then
        cam.stop_orbit()
    else
        cam.start_orbit(vanity)
    end
end

local function wanted(): Spot?
    if holstered == nil and aiming == nil then
        return nil
    end
    local now = cam.state()
    if now == nil then
        return nil
    elseif aiming ~= nil and now.aiming then
        return aiming
    elseif not now.weapon_out then
        return holstered
    end
    return nil
end

-- The engine fades the offset out when it is let go.
local function body_tick(dt: number)
    if motion == nil then
        if moving_body and body.set_offset(nil) then
            moving_body = false
        end
        return
    end
    local now = body.state()
    if now ~= nil and dt > 0 and body.set_offset(BodyMotion.step(motion, now, dt)) then
        moving_body = true
    end
end

function on_init()
    read_config()
    events.subscribe("tick")
    log.info("movement-camera: ready")
end

function on_config_changed(_key: string)
    -- New tables, so the next tick sends the changed spot.
    read_config()
    if orbiting() then
        if vanity ~= nil then
            cam.start_orbit(vanity)
        else
            cam.stop_orbit()
        end
    end
end

function on_event(kind: EventKind, data: any)
    if kind ~= "tick" then
        return
    end
    vanity_tick(data.dt)
    body_tick(data.dt)
    local spot = wanted()
    if spot ~= current and cam.set_spot(spot) then
        current = spot
    end
end
