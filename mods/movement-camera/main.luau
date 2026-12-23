--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- NVForever's optional movement and third-person camera features as a code mod
-- (LootJunkieAzza/NVForever#9744). In this version: the holstered camera spot and the
-- closer camera while aiming.
--
-- This decides which spot the camera should have; the engine moves it there and back, and
-- leaves first person and conversations alone.

type Spot = { right: number, up: number, max_distance: number? }

local cam = nvf.third_person_camera

-- The two features' spots; nil while the feature is off.
local holstered: Spot? = nil
local aiming: Spot? = nil

-- The spot the engine has from this mod.
local current: Spot? = nil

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

function on_init()
    read_config()
    events.subscribe("tick")
    log.info("movement-camera: ready")
end

function on_config_changed(_key: string)
    -- New tables, so the next tick sends the changed spot.
    read_config()
end

function on_event(kind: EventKind, _data: any)
    if kind ~= "tick" then
        return
    end
    local spot = wanted()
    if spot ~= current and cam.set_spot(spot) then
        current = spot
    end
end
