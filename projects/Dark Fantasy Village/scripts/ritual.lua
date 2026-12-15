-- ritual.lua -- attached to the "Tower Violet Motes" emitter entity.
--
-- A playable-slice seed written by tools/make_dark_fantasy.py. Scripts in
-- CUBES can only affect their own entity, so this script bobs the violet
-- emitter above the tower, logs every few seconds, and — once, when the
-- camera comes within 6 m — notes that the Presence has noticed the
-- player. It plays no sound (the project ships no audio assets).
--
-- Limits: the bob is absolute (set_transform from the captured base Y),
-- so it cannot drift away over a long session. Behaviour is untested in
-- the engine as of generation; log output goes to the engine log.

local base_y = nil
local base_x = nil
local base_z = nil
local last_log_at = -10.0
local noticed = false

function on_start()
    local position = vela.transform()
    base_y = position.y
    base_x = position.x
    base_z = position.z
    vela.log("The village wakes.")
end

function on_update(entity, delta)
    local t = vela.time or 0.0
    local position = vela.transform()
    if base_y == nil then
        base_y = position.y
        base_x = position.x
        base_z = position.z
    end
    local target_y = base_y + math.sin(t * 0.7) * 0.8
    vela.set_transform(position.x, target_y, position.z)
    if t - last_log_at >= 4.0 then
        last_log_at = t
        vela.log("The motes stir above the tower.")
    end
    -- The playable beat: walk the street to the tower and the Presence
    -- notices you, once.
    if not noticed then
        local cam = vela.camera_position()
        if cam ~= nil and base_x ~= nil then
            local dx = cam.x - base_x
            local dz = cam.z - base_z
            if dx * dx + dz * dz < 36.0 then
                noticed = true
                vela.log("The Presence notices you. Turn back, or climb.")
            end
        end
    end
end
