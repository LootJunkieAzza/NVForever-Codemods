--!strict
-- SPDX-License-Identifier: MIT OR Apache-2.0
-- Third-person body motion: the body leans into a run, trails its movement, turns its legs
-- into a diagonal run and sways on quick turns; the camera trails climbs, bobs with the
-- steps and comes down indoors; the head follows the view. Ported from NVForever's
-- engine/nvforever/src/third_motion.rs. The engine fades the result in and out.
--
-- Every smoothed value follows its target by 1 - exp(-dt / tau), so the motion is the same
-- at any frame rate. Lengths are game units; angles are degrees here, radians in the offset.

export type BodySettings = {
    head_look: string,
    diagonal: boolean,
    -- Strengths: 1 is the usual amount.
    lean: number,
    lag: number,
    turn_sway: number,
    head_bob: number,
    -- Units the camera comes down indoors.
    interior_drop: number,
}

-- Units a second in one motion unit: a full run is 20 of them.
local MOTION_UNIT = 344 / 20
local GAIN_FLOOR = 1e-3
local LEAN_FORWARD, LEAN_SIDE, VELOCITY_SECONDS, MAX_LEAN = 0.3, 0.2, 0.12, 12
local LAG_FORWARD, LAG_SIDE, MAX_LAG = 0.6, 0.4, 12
local LAG_VERTICAL, VERTICAL_SECONDS, MAX_VERTICAL_LAG = 0.2, 0.18, 10
local DIAGONAL_STEP, DIAGONAL_RATIO, DIAGONAL_FROM, DIAGONAL_SECONDS = 20, 2, 1, 0.2
local SWAY_PER_RATE, RATE_SECONDS, MAX_SWAY = 0.04, 0.125, 15
local AIMING_SWAY, AIM_SECONDS = 0.7, 0.2
-- A turn faster than this (degrees a second) is a jump of the view, not a turn.
local SNAP_RATE = 2160
local BOB_RISE_AFTER, BOB_SECONDS, BOB_PER_SPEED, MAX_BOB = 0.2, 0.4, 0.1, 4
local INTERIOR_SECONDS = 0.5
local HEAD_SECONDS, MAX_HEAD_PITCH = 0.33, 45
local LEAD_PER_RATE, MAX_CHEST_LEAD = 0.05, 10
-- The head turns with the camera up to the first, holds it to the second and is ahead again
-- by the third, so a camera at the face does not wring the neck round.
local MAX_HEAD_YAW, HEAD_YAW_BACK_FROM, HEAD_YAW_GONE = 60, 100, 140

local function follow(dt: number, tau: number): number
    return 1 - math.exp(-dt / tau)
end

-- A share from 0 to 1 one step toward its end, landing on it.
local function ease_share(x: number, up: boolean, k: number): number
    local to = if up then 1 else 0
    x += (to - x) * k
    return if math.abs(to - x) < GAIN_FLOOR then to else x
end

-- x as it is up to half of max, then bending toward max and never past it.
local function soft_clamp(x: number, max: number): number
    local knee = 0.5 * max
    local a = math.abs(x)
    if a <= knee then
        return x
    end
    local held = knee + (max - knee) * math.tanh((a - knee) / (max - knee))
    return if x < 0 then -held else held
end

-- a - b the shorter way round, in degrees, from radians.
local function turn_between(a: number, b: number): number
    return math.deg((a - b + math.pi) % (2 * math.pi) - math.pi)
end

local function head_yaw_toward(off: number): number
    local a = math.abs(off)
    local turn = if a <= HEAD_YAW_BACK_FROM
        then math.min(a, MAX_HEAD_YAW)
        else MAX_HEAD_YAW * math.clamp((HEAD_YAW_GONE - a) / (HEAD_YAW_GONE - HEAD_YAW_BACK_FROM), 0, 1)
    return if off < 0 then -turn else turn
end

-- The motion's state. Values marked "kept" carry on through a placement.
local vx, vy, vertical = 0, 0, 0
local diagonal, lag_share = 0, 0
local yaw_rate, pitch_rate = 0, 0
local aim_share = 0
local bob, bob_target = 0, 0
local rise_in: number? = nil
local drop = 0
local head_weight, chest_weight, head_yaw = 0, 0, 0 -- kept
local last_heading: number? = nil
local last_pitch = 0
local footsteps: number? = nil
local placements: number? = nil

local function reset()
    vx, vy, vertical = 0, 0, 0
    diagonal, lag_share = 0, 0
    yaw_rate, pitch_rate = 0, 0
    aim_share = 0
    bob, bob_target, rise_in = 0, 0, nil
    drop = 0
    last_heading = nil
end

-- One tick: the offset for the body as `b` (nvf.third_person_body.state()) has it.
local function step(s: BodySettings, b: any, dt: number): any
    if placements ~= b.placements then
        placements = b.placements
        reset()
    end
    local stepped = footsteps ~= nil and footsteps ~= b.footsteps
    footsteps = b.footsteps

    -- The view's turn and tilt; a jump of either is no turn.
    local fresh = last_heading == nil
    local turned, tilted = 0, 0
    if last_heading ~= nil then
        local turn = turn_between(b.heading, last_heading) / dt
        local tilt = math.deg(b.pitch - last_pitch) / dt
        turned = if math.abs(turn) <= SNAP_RATE then turn else 0
        tilted = if math.abs(tilt) <= SNAP_RATE then tilt else 0
    end
    last_heading, last_pitch = b.heading, b.pitch
    yaw_rate += (turned - yaw_rate) * follow(dt, RATE_SECONDS)
    pitch_rate += (tilted - pitch_rate) * follow(dt, RATE_SECONDS)

    -- Lean and lag, from the smoothed velocity; after a placement from the speed as it is.
    local k = if fresh then 1 else follow(dt, VELOCITY_SECONDS)
    vx += (b.speed_right / MOTION_UNIT - vx) * k
    vy += (b.speed_ahead / MOTION_UNIT - vy) * k
    vertical += (b.speed_up / MOTION_UNIT - vertical) * follow(dt, VERTICAL_SECONDS)
    lag_share = ease_share(lag_share, not b.turns_to_travel, follow(dt, DIAGONAL_SECONDS))
    local vertical_lag = soft_clamp(-LAG_VERTICAL * vertical * s.lag, MAX_VERTICAL_LAG)

    -- Diagonal turn: ahead at an angle, on the ground, in the forward clip.
    local target = 0
    if s.diagonal and b.clip_ahead and not b.airborne and not b.turns_to_travel and vy > DIAGONAL_FROM then
        target = math.clamp(vx / (vy * 0.5), -DIAGONAL_RATIO, DIAGONAL_RATIO) * DIAGONAL_STEP
    end
    diagonal += (target - diagonal) * follow(dt, DIAGONAL_SECONDS)

    -- Turn sway: the body swings back against the turn, the neck brings the head round.
    local aim = if b.aiming then AIMING_SWAY else 1
    aim_share = if fresh then aim else aim_share + (aim - aim_share) * follow(dt, AIM_SECONDS)
    local sway = soft_clamp(yaw_rate * SWAY_PER_RATE * s.turn_sway * aim_share, MAX_SWAY)

    -- Head bob: a footfall dips the camera, the rise follows; standing still it settles.
    if b.moving then
        if rise_in ~= nil then
            local left = rise_in - dt
            rise_in = if left > 0 then left else nil
            if left <= 0 then
                bob_target = 1
            end
        end
        if stepped then
            bob_target, rise_in = -1, BOB_RISE_AFTER
        end
    else
        bob_target, rise_in = 0, nil
    end
    bob += (bob_target - bob) * follow(dt, BOB_SECONDS)
    local bobbed = soft_clamp(bob * s.head_bob * BOB_PER_SPEED * (math.abs(vx) + math.abs(vy)), MAX_BOB)

    -- Lower camera indoors; after a placement at once.
    local low = if b.interior then s.interior_drop else 0
    drop = if fresh then low else drop + (low - drop) * follow(dt, INTERIOR_SECONDS)

    -- Head follows the view: the neck with the weapon away, the chest leads with it out.
    local looks = s.head_look == "Always" or (s.head_look == "While moving" and b.moving)
    head_weight = ease_share(head_weight, looks and not b.weapon_out, follow(dt, HEAD_SECONDS))
    chest_weight = ease_share(chest_weight, looks and b.weapon_out, follow(dt, HEAD_SECONDS))
    local lead = pitch_rate * LEAD_PER_RATE
    local tilt = math.clamp(math.deg(b.pitch), -MAX_HEAD_PITCH, MAX_HEAD_PITCH) + lead
    head_yaw += (head_yaw_toward(turn_between(b.look_yaw, 0)) - head_yaw) * follow(dt, HEAD_SECONDS)

    return {
        lean_ahead = math.rad(soft_clamp(LEAN_FORWARD * vy * s.lean, MAX_LEAN)),
        lean_right = math.rad(soft_clamp(LEAN_SIDE * vx * s.lean, MAX_LEAN)),
        turn = math.rad(diagonal - sway),
        shift_right = soft_clamp(-LAG_SIDE * vx * s.lag, MAX_LAG) * lag_share,
        shift_ahead = soft_clamp(-LAG_FORWARD * vy * s.lag, MAX_LAG) * lag_share,
        waist_turn = math.rad(-diagonal),
        chest_tilt = math.rad(chest_weight * soft_clamp(lead, MAX_CHEST_LEAD)),
        head_turn = math.rad(sway),
        head_look = math.rad(head_weight * head_yaw),
        head_tilt = math.rad(head_weight * tilt),
        camera_up = vertical_lag + bobbed - drop,
    }
end

BodyMotion = { step = step }
