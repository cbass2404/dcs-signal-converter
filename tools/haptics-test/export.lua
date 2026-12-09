--[[
    export.lua

    Runs dsc-haptics.lua as DCS would, with DCS's side stood in for, and
    checks every line it sends. Prints "ok" and the number of checks, or
    stops at the first that fails. Run by tools/haptics_test.py under DCS's
    own Lua interpreter.

    Arguments: the tool folder, and a folder standing in for Saved Games\DCS
    with an empty Logs folder in it.
]]

local tool, writedir = ...

-- ------------------------------------------------------------- the sim

local sim = {}

local function reset_sim()
    sim.time = 0
    sim.allowed = true
    sim.self = { Name = "F-16C_50" }
    sim.tas = 142.3
    sim.aoa = 0.084
    sim.vy = -2.1
    sim.acc = { x = 0.01, y = 1.02, z = -0.003 }
    sim.mech = {
        gear = { value = 1, main = { left = { rod = 0.2 }, right = { rod = 0.25 } }, nose = { rod = 0.1 } },
        speedbrakes = { value = 0.5 },
        controlsurfaces = { elevator = { left = 0.1 }, eleron = { left = -0.05 }, rudder = { left = 0 } },
    }
    sim.payload = {
        Cannon = { shells = 510 },
        Stations = { { count = 2 }, { count = 0 }, { count = 1, container = true } },
    }
end

function LoGetModelTime() return sim.time end
function LoIsOwnshipExportAllowed() return sim.allowed end
function LoGetSelfData() return sim.self end
function LoGetTrueAirSpeed() return sim.tas end
function LoGetAngleOfAttack() return sim.aoa end
function LoGetVerticalVelocity() return sim.vy end
function LoGetAccelerationUnits() return sim.acc end
function LoGetMechInfo() return sim.mech end
function LoGetPayloadInfo() return sim.payload end

lfs = {
    writedir = function() return writedir end,
    currentdir = function() return "." end,
}

local sent = {}
package.preload["socket"] = function()
    return {
        udp = function()
            return {
                settimeout = function() end,
                sendto = function(_, data, host, port)
                    assert(host == "127.0.0.1" and port == 16541, "sent to " .. host .. ":" .. port)
                    sent[#sent + 1] = data
                end,
                close = function() end,
            }
        end,
    }
end

-- Another tool's hooks, already in Export.lua: they must still run.
local theirs = { start = 0, frame = 0, stop = 0 }
function LuaExportStart() theirs.start = theirs.start + 1 end
function LuaExportAfterNextFrame() theirs.frame = theirs.frame + 1 end
function LuaExportStop() theirs.stop = theirs.stop + 1 end

-- The last mission's log, which loading must keep as the backup.
local log_path = writedir .. "Logs\\dsc-haptics.log"
do
    local old = assert(io.open(log_path, "wb"))
    old:write("last mission\n")
    old:close()
end

-- Loaded as DCS's dofile loads it: the chunk named with the bare path.
local path = tool .. "dsc-haptics.lua"
local f = assert(io.open(path, "rb"))
local source = f:read("*a")
f:close()
assert(loadstring(source, path))()

-- ------------------------------------------------------------- checks

local checks = 0
local function check(cond, what)
    checks = checks + 1
    if not cond then error("FAILED: " .. what, 2) end
end

--- The fields of one line, by key.
local function parse(line)
    local header, version, rest = line:match("^(%S+) (%S+) ?(.*)$")
    local out = { header = header, version = version, words = {} }
    for word in rest:gmatch("%S+") do
        local k, v = word:match("^([%w]+)=(.+)$")
        if k then out[k] = v else out.words[#out.words + 1] = word end
    end
    return out
end

--- Frames at a step of sim time, as DCS calls the hook every frame: time
--- moves on, then the frame.
local function fly(seconds, step)
    local frames = math.floor(seconds / step + 0.5)
    for _ = 1, frames do
        sim.time = sim.time + step
        LuaExportAfterNextFrame()
    end
end

local function slurp(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local text = f:read("*a")
    f:close()
    return text
end

reset_sim()
LuaExportStart()
check(slurp(log_path .. ".bak") == "last mission\n", "the last mission's log kept as .bak")
check((slurp(log_path) or ""):find("started", 1, true) ~= nil, "this mission's log starts fresh")
check(theirs.start == 1, "the other tool's LuaExportStart still runs")

-- 100 frames a second for 0.1 s: one line every 20 ms, not every frame.
fly(0.1, 0.01)
check(#sent == 5, "5 lines in 0.1 s at 100 fps, got " .. #sent)
check(theirs.frame == 10, "the other tool's LuaExportAfterNextFrame runs every frame")

local l = parse(sent[1])
check(l.header == "dsc-haptics" and l.version == "1", "header and version: " .. sent[1])
check(l.t == "0.010", "sim time")
check(l.tas == "142.30", "tas")
check(l.aoa == "0.0840", "aoa sent as DCS gives it")
check(l.vy == "-2.10", "vy")
check(l.ax == "0.010" and l.ay == "1.020" and l.az == "-0.003", "acceleration")
check(l.gear == "1.000", "gear")
check(l.rodl == "0.200" and l.rodr == "0.250" and l.rodn == "0.100", "struts")
check(l.sb == "0.500", "speedbrakes")
check(l.elev == "0.100" and l.elevon == "-0.050" and l.rudder == "0.000", "control surfaces")
check(l.shells == "510", "cannon rounds")
check(l.stores == "3", "every store on every station")
check(#l.words == 0, "nothing but key=value after the header")

-- Paused: sim time stands still, so after the tick already due, nothing
-- more is sent.
LuaExportAfterNextFrame()
local before = #sent
for _ = 1, 20 do LuaExportAfterNextFrame() end
check(#sent == before, "nothing sent while paused")

-- No cannon, no stations, the nose strut where SimAppPro reads it, and a
-- NaN airspeed: each left out or found, the rest still sent.
sim.payload = {}
sim.mech.gear.nose = nil
sim.mech.gear.main.nose = { rod = 0.3 }
sim.tas = 0 / 0
fly(0.02, 0.02)
l = parse(sent[#sent])
check(l.shells == nil and l.stores == nil, "no cannon or stations: left out, not 0")
check(l.rodn == "0.300", "nose strut under gear.main")
check(l.tas == nil, "NaN airspeed left out")
check(l.aoa ~= nil, "the rest still sent")

-- A failing export function costs only its own field.
LoGetMechInfo = function() error("no mech here") end
fly(0.02, 0.02)
l = parse(sent[#sent])
check(l.gear == nil and l.sb == nil, "mech fields left out when LoGetMechInfo fails")
check(l.aoa ~= nil, "and the line still goes out")
LoGetMechInfo = function() return sim.mech end

-- Nothing to fly, then a server that blocks export: nothing sent.
before = #sent
sim.self = nil
fly(0.1, 0.02)
check(#sent == before, "nothing sent without an aircraft")
sim.self = { Name = "F-16C_50" }
sim.allowed = false
fly(0.1, 0.02)
check(#sent == before, "nothing sent when ownship export is not allowed")
sim.allowed = true
fly(0.02, 0.02)
check(#sent == before + 1, "sending again once allowed")

-- Mission end: a stop line, and the other tool's stop still runs.
LuaExportStop()
check(sent[#sent] == "dsc-haptics 1 stop", "stop line on mission end")
check(theirs.stop == 1, "the other tool's LuaExportStop still runs")
before = #sent
LuaExportAfterNextFrame()
check(#sent == before, "nothing sent after stop")

-- The next mission starts from its own time 0.
reset_sim()
LuaExportStart()
fly(0.02, 0.02)
check(#sent == before + 1 and parse(sent[#sent]).t == "0.020", "a new mission sends from its start")

-- Debug mode off so far: nothing but start, stop and errors.
check(not (slurp(log_path) or ""):find("TRACE", 1, true), "no field changes logged without debug mode")

-- An empty "debug" file beside the script, then the next mission: field
-- changes logged, each at most once a second, saying how many it covers.
do
    local f = assert(io.open(tool .. "debug", "wb"))
    f:close()
end
LuaExportStop()
reset_sim()
LuaExportStart()
for i = 1, 110 do
    sim.time = sim.time + 0.02
    sim.tas = 100 + i
    LuaExportAfterNextFrame()
end
local text = slurp(log_path) or ""
check(text:find("debug mode", 1, true) ~= nil, "debug mode says it is on")
local tas_lines = {}
for line in text:gmatch("[^\n]+") do
    if line:find("TRACE: t=[%d.]+ tas = ") then tas_lines[#tas_lines + 1] = line end
end
check(#tas_lines == 3, "tas logged once on arrival and once a second after, got " .. #tas_lines)
check(tas_lines[2]:find("(50 changes)", 1, true) ~= nil, "the throttled line counts the changes: " .. tostring(tas_lines[2]))
check(not text:find("TRACE: t=[%d.]+ shells = 510 %("), "an unchanged field logged only on arrival")

print("ok " .. checks)
