-- ritual.lua -- attached to the "Tower Violet Motes" emitter entity.
--
-- A playable-slice seed written by tools/make_dark_fantasy.py. Scripts in
-- CUBES can only affect their own entity, so this script bobs the violet
-- emitter above the tower and logs every few seconds. It plays no sound
-- (the project ships no audio assets) and touches nothing else.
--
-- Limits: the bob is absolute (set_transform from the captured base Y),
-- so it cannot drift away over a long session. Behaviour is untested in
-- the engine as of generation; log output goes to the engine log.

local base_y = nil
local last_log_at = -10.0

function on_start()
    local position = vela.transform()
    base_y = position.y
    vela.log("The village wakes.")
end

function on_update(entity, delta)
    local t = vela.time or 0.0
    local position = vela.transform()
    if base_y == nil then
        base_y = position.y
    end
    local target_y = base_y + math.sin(t * 0.7) * 0.8
    vela.set_transform(position.x, target_y, position.z)
    if t - last_log_at >= 4.0 then
        last_log_at = t
        vela.log("The motes stir above the tower.")
    end
end
