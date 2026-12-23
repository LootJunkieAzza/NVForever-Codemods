--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- NVForever's optional movement and third-person camera features as a code mod
-- (LootJunkieAzza/NVForever#9744): the detached camera (detached_camera.luau), the
-- holstered camera spot, the closer camera while aiming, the vanity camera on a key,
-- third-person body motion (body_motion.luau), sprint (sprint.luau), movement inertia, and the first-person feel:
-- camera motion, weapon handling (weapon_handling.luau) and animation smoothing.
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
local gait = nvf.player_gait
local feel = nvf.first_person_feel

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

-- Sprint's settings, nil while the feature is off or has no key; the key its action has;
-- and whether the engine has a sprint of this mod.
local SPRINT = "sprint"
local sprint: any = nil
local sprint_key: string? = nil
local sprint_set = false

-- What a refused press says, for the two reasons you cannot see.
local REFUSED = {
    ["overencumbered"] = "Carrying too much to sprint.",
    ["out of points"] = "Not enough Action Points to sprint.",
}

-- Movement inertia's weight, nil while it is off; and the one the engine has.
local ground: number? = nil
local ground_set: number? = nil

-- The first-person feel: whether each part is on, and what the engine has from this mod. The
-- movement weight also lightens weapon handling, as in NVForever's own rows.
local movement_weight = 1
local camera_motion, handling, smoothing = false, false, false
local camera_motion_set, smoothing_set = false, false
local pace_set: any = nil

-- The detached camera's settings, nil while it is off; and what the engine has of this mod.
local detached: any = nil
local free_set: any = nil

-- Seconds since the key's first tap; nil while no second tap is waited for.
local since_tap: number? = nil

local function number(key: string, default: number): number
    return config.get_float(key) or default
end

local function take_key(action: string, key: string): boolean
    local handle, err = input.register_action(action, key)
    if handle == nil then
        log.warn(`movement-camera: the key {key} cannot be used: {if err then err.message else "?"}`)
    end
    return handle ~= nil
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
    detached = if config.get_bool("detached-camera")
        then {
            sneak = config.get_text("detached-camera-sneak") or "Full",
            weapon_out = config.get_bool("detached-camera-weapon-out") == true,
            pause_for_idles = config.get_bool("detached-camera-idles") ~= false,
            lean = config.get_bool("detached-camera-lean") ~= false,
            travel_share = number("detached-camera-turn", 10) / 100,
            face_share = number("detached-camera-face-turn", 20) / 100,
        }
        else nil
    -- An action takes its key only once the feature is used; registered again it moves.
    local key = config.get_text("vanity-camera-key") or "Z"
    if vanity ~= nil and key ~= vanity_key and take_key(VANITY, key) then
        vanity_key = key
    end

    local run_key = config.get_text("sprint-key") or ""
    sprint = if config.get_bool("sprint") and run_key ~= ""
        then { toggle = config.get_text("sprint-mode") == "Toggle" }
        else nil
    if sprint ~= nil and run_key ~= sprint_key and take_key(SPRINT, run_key) then
        sprint_key = run_key
    end
    movement_weight = (tonumber((string.gsub(config.get_text("movement-weight") or "100%", "%%", ""))) or 100) / 100
    ground = if config.get_bool("movement-inertia") then movement_weight else nil
    camera_motion = config.get_bool("camera-motion") == true
    handling = config.get_bool("weapon-handling") == true
    smoothing = config.get_bool("animation-smoothing") == true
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

local function detached_tick(dt: number)
    if detached == nil then
        if free_set ~= nil and cam.set_free(nil) then
            free_set = nil
            DetachedCamera.reset()
        end
        return
    end
    local now = cam.posture()
    if now == nil then
        return
    end
    local does = DetachedCamera.step(detached, now, dt)
    if free_set ~= nil and free_set.from == detached and free_set.body == does then
        return
    end
    local order = { body = does, travel_share = detached.travel_share, face_share = detached.face_share, lean = detached.lean }
    if cam.set_free(order) then
        free_set = { from = detached, body = does }
    end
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

local function sprint_tick(dt: number)
    if sprint == nil then
        if sprint_set and gait.set_sprint(nil) then
            sprint_set = false
            Sprint.reset()
        end
        return
    end
    local now = gait.state()
    if now == nil then
        return
    end
    local order, refused = Sprint.step(sprint, now, input.is_pressed(SPRINT), dt)
    if gait.set_sprint(order) then
        sprint_set = true
    end
    local text = if refused ~= nil then REFUSED[refused] else nil
    if text ~= nil then
        ui.show_message(text)
    end
end

local function same_pace(a: any, b: any): boolean
    return a.draw == b.draw and a.aim_up == b.aim_up and a.aim_down == b.aim_down and a.hands == b.hands
end

local function feel_tick()
    if camera_motion ~= camera_motion_set and feel.set_camera_motion(camera_motion) then
        camera_motion_set = camera_motion
    end
    if smoothing ~= smoothing_set and feel.set_clip_smoothing(smoothing) then
        smoothing_set = smoothing
    end
    if not handling then
        if pace_set ~= nil and feel.set_weapon_pace(nil) then
            pace_set = nil
        end
        return
    end
    local now = feel.state()
    if now == nil then
        return
    end
    local pace = WeaponHandling.pace(now, movement_weight)
    if (pace_set == nil or not same_pace(pace, pace_set)) and feel.set_weapon_pace(pace) then
        pace_set = pace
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
    detached_tick(data.dt)
    vanity_tick(data.dt)
    body_tick(data.dt)
    sprint_tick(data.dt)
    feel_tick()
    if ground ~= ground_set and gait.set_ground_weight(ground) then
        ground_set = ground
    end
    local spot = wanted()
    if spot ~= current and cam.set_spot(spot) then
        current = spot
    end
end
