local mp = require "mp"
local path = os.getenv("STALKER_TUI_MPV_PROGRESS")
local position

mp.observe_property("time-pos", "number", function(_, value)
    if value ~= nil then
        position = value
    end
end)

mp.register_event("end-file", function(event)
    if not path or not position or event.reason == "eof" then
        return
    end
    local file = io.open(path, "w")
    if file then
        file:write(string.format("%d", math.floor(position)))
        file:close()
    end
end)
