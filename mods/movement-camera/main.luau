--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- NVForever's optional movement and third-person camera features as a code mod
-- (LootJunkieAzza/NVForever#9744). In this version: the holstered camera spot.
--
-- The engine keeps the camera over the right shoulder. This mod adds one camera layer that
-- moves it sideways and up from there; with the feature off it sets none.

local PLAYER = 0x14
local DIALOGUE_MENU = 1009
local SPOT = "movement-camera-spot"

-- The most the camera moves on its way to another spot, game units a second (25 each 60th).
local SPEED = 1500.0

local holstered_on, holstered_x, holstered_z = false, 0.0, -10.0

-- Where the camera is, sideways and up from the drawn shoulder.
local x, z = 0.0, 0.0
local placed = false
-- What the layer holds now; nil while there is none.
local set_x: number?, set_z: number? = nil, nil

local function read_config()
    holstered_on = config.get_bool("holstered-camera") == true
    holstered_x = config.get_float("holstered-camera-x") or 0.0
    holstered_z = config.get_float("holstered-camera-z") or -10.0
end

-- A script function's number; nil when it cannot be asked (no game loaded).
local function ask(name: string, on: number?, args: { any }?): number?
    local ok, value = pcall(script.call, name, on, args)
    return if ok and type(value) == "number" then value else nil
end

local function clear()
    if set_x ~= nil then
        camera.clear_layer(SPOT)
        set_x, set_z = nil, nil
    end
end

-- The offset from the drawn shoulder the camera should have.
local function wanted(): (number, number)
    if not holstered_on or ask("IsWeaponOut", PLAYER) ~= 0 then
        return 0.0, 0.0
    end
    -- The drawn shoulder is the load order's own setting.
    local shoulder_x = ask("GetGameSetting", nil, { "fOverShoulderPosX" }) or 40.0
    local shoulder_z = ask("GetGameSetting", nil, { "fOverShoulderPosZ" }) or -10.0
    return holstered_x - shoulder_x, holstered_z - shoulder_z
end

-- Move towards the wanted spot in a straight line, no faster than SPEED.
local function ease(dt: number)
    local to_x, to_z = wanted()
    local dx, dz = to_x - x, to_z - z
    local length = math.sqrt(dx * dx + dz * dz)
    local step = SPEED * dt
    if not placed or length <= step then
        x, z = to_x, to_z
    else
        x += dx * step / length
        z += dz * step / length
    end
    placed = true
end

local function tick(dt: number)
    if not holstered_on and x == 0.0 and z == 0.0 then
        clear()
        return
    end
    -- Eased in every view, so a change of view finds the camera in place.
    ease(dt)
    -- A layer moves the first-person eye and a conversation's close-up too: none there.
    local outside = ask("IsPC1stPerson") == 0 and ask("MenuMode", nil, { DIALOGUE_MENU }) == 0
    if not outside or (x == 0.0 and z == 0.0) then
        clear()
    elseif x ~= set_x or z ~= set_z then
        local ok = camera.set_layer({ name = SPOT, mode = "add" }, { local_offset = { x = x, y = 0.0, z = z } })
        if ok then
            set_x, set_z = x, z
        end
    end
end

function on_init()
    read_config()
    events.subscribe("tick")
    events.subscribe("game-loaded")
    log.info("movement-camera: ready")
end

function on_config_changed(_key: string)
    read_config()
end

function on_event(kind: EventKind, data: any)
    if kind == "tick" then
        tick(data.dt)
    elseif kind == "game-loaded" then
        -- Straight to the spot in the loaded game.
        placed = false
    end
end
