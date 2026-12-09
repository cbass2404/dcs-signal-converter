--[=[
    dsc-haptics.lua

    Flight data for DCS Signal Converter's throttle grip haptics. DCS-BIOS
    exports a cockpit's switches and lamps, not how the aircraft is flying,
    and the grip effects (gear in transit, touchdown, cannon, weapon release,
    speedbrakes, AoA and the rest) need the second. This reads it from DCS's
    export functions and sends one short line of text to the converter on
    127.0.0.1:16541 every 20 ms of sim time. docs/HAPTICS.md has the format.

    Only for users with a haptic throttle grip. Add this line to
    Saved Games\DCS\Scripts\Export.lua:

        pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Haptics\dsc-haptics.lua]]); end,nil)

    To remove it, delete that line and this folder. Nothing else refers to it.

    Only LoIsOwnshipExportAllowed, LoGetSelfData, LoGetModelTime,
    LoGetTrueAirSpeed, LoGetAngleOfAttack, LoGetVerticalVelocity,
    LoGetAccelerationUnits, LoGetMechInfo and LoGetPayloadInfo are ever
    called. Nothing here presses a key or throws a switch. A server that
    does not allow ownship export gets nothing sent at all.
]=]

local log_path = lfs.writedir() .. "Logs\\dsc-haptics.log"
do
    local f = io.open(log_path, "w")
    if f then f:close() end
end

local function log(msg, level)
    local f = io.open(log_path, "a")
    if f then
        f:write(os.date("[%Y-%m-%d %H:%M:%S] ") .. (level or "INFO") .. ": " .. tostring(msg) .. "\n")
        f:close()
    end
end

package.path = package.path .. ";" .. lfs.currentdir() .. "/LuaSocket/?.lua"
package.cpath = package.cpath .. ";" .. lfs.currentdir() .. "/LuaSocket/?.dll"

local socket = require("socket")

-- ------------------------------------------------------------- the wire

local HOST, PORT = "127.0.0.1", 16541
-- The first word of every line, and the format's version after it. A
-- converter that does not know the version ignores the line.
local HEADER = "dsc-haptics 1"
-- SimAppPro evaluates its effects every 20 ms; sending more often would
-- only be thrown away.
local TICK = 0.02

local udp = nil
local next_tick = 0

-- ------------------------------------------------------------- reading

--- A finite number, or nil. DCS hands back NaN now and then mid-load.
local function num(v)
    if type(v) == "number" and v == v and v ~= math.huge and v ~= -math.huge then
        return v
    end
end

--- What f returns, or nil if it fails: an aircraft without a cannon or a
--- gear table must not stop the rest of the line.
local function read(f)
    if type(f) ~= "function" then return nil end
    local ok, v = pcall(f)
    if ok then return v end
end

--- t[k1][k2]..., or nil where any step is missing.
local function dig(t, ...)
    for _, k in ipairs({ ... }) do
        if type(t) ~= "table" then return nil end
        t = t[k]
    end
    return t
end

--- The line's fields, each "key=value". A value DCS does not give for this
--- aircraft is left out rather than sent as 0, so the converter can tell
--- "no cannon" from "out of rounds".
local function fields()
    local out = {}
    local function put(key, value, fmt)
        value = num(value)
        if value then out[#out + 1] = key .. "=" .. string.format(fmt, value) end
    end

    put("tas", read(LoGetTrueAirSpeed), "%.2f")
    put("aoa", read(LoGetAngleOfAttack), "%.4f")
    put("vy", read(LoGetVerticalVelocity), "%.2f")

    local acc = read(LoGetAccelerationUnits)
    put("ax", dig(acc, "x"), "%.3f")
    put("ay", dig(acc, "y"), "%.3f")
    put("az", dig(acc, "z"), "%.3f")

    local mech = read(LoGetMechInfo)
    local gear = dig(mech, "gear")
    put("gear", dig(gear, "value"), "%.3f")
    put("rodl", dig(gear, "main", "left", "rod"), "%.3f")
    put("rodr", dig(gear, "main", "right", "rod"), "%.3f")
    -- The export docs put the nose strut at gear.nose; SimAppPro reads
    -- gear.main.nose. Whichever this aircraft has.
    put("rodn", dig(gear, "nose", "rod") or dig(gear, "main", "nose", "rod"), "%.3f")
    put("sb", dig(mech, "speedbrakes", "value"), "%.3f")
    put("elev", dig(mech, "controlsurfaces", "elevator", "left"), "%.3f")
    put("elevon", dig(mech, "controlsurfaces", "eleron", "left"), "%.3f")
    put("rudder", dig(mech, "controlsurfaces", "rudder", "left"), "%.3f")

    local payload = read(LoGetPayloadInfo)
    put("shells", dig(payload, "Cannon", "shells"), "%d")
    -- Every store on every station, as one count: a release lowers it.
    local stations = dig(payload, "Stations")
    if type(stations) == "table" then
        local stores = 0
        for _, station in pairs(stations) do
            stores = stores + (num(dig(station, "count")) or 0)
        end
        put("stores", stores, "%d")
    end

    return out
end

-- ------------------------------------------------------------- sending

local function send(line)
    udp:sendto(line, HOST, PORT)
end

local function update()
    -- Sim time, so a paused mission sends nothing and the converter lets
    -- the motors stop.
    -- A microsecond's slack, so a frame that lands on the tick but reads a
    -- hair under it does not wait a frame.
    local t = num(read(LoGetModelTime))
    if not t or t < next_tick - 1e-6 then return end
    next_tick = t + TICK

    if not read(LoIsOwnshipExportAllowed) then return end
    -- Nothing to fly: dead, spectating, or between slots.
    if not read(LoGetSelfData) then return end

    local parts = { HEADER, string.format("t=%.3f", t) }
    for _, f in ipairs(fields()) do parts[#parts + 1] = f end
    send(table.concat(parts, " "))
end

local function start()
    udp = socket.udp()
    udp:settimeout(0)
    next_tick = 0
    log("started, sending to " .. HOST .. ":" .. PORT)
end

local function stop()
    if udp then
        -- So the converter stops the motors now, not when the lines stop.
        pcall(send, HEADER .. " stop")
        udp:close()
        udp = nil
    end
    log("stopped")
end

-- ------------------------------------------------------------- hooks
-- Chained, as DCS-BIOS chains its own, so the order of the lines in
-- Export.lua does not matter.

local prev_start = LuaExportStart
local prev_frame = LuaExportAfterNextFrame
local prev_stop = LuaExportStop

-- The same error every tick would fill the log, so each is said once.
local said = {}

local function guarded(f, name)
    local ok, err = pcall(f)
    if not ok then
        local line = name .. ": " .. tostring(err)
        if not said[line] then
            said[line] = true
            log(line, "ERROR")
        end
    end
end

function LuaExportStart()
    guarded(start, "start")
    if prev_start then prev_start() end
end

function LuaExportAfterNextFrame()
    if udp then guarded(update, "update") end
    if prev_frame then prev_frame() end
end

function LuaExportStop()
    guarded(stop, "stop")
    if prev_stop then prev_stop() end
end
