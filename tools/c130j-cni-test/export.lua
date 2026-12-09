--[[
    export.lua

    Runs dsc-cni.lua as DCS would, with DCS's side stood in for: three
    captured pages on indicators 8, 9 and 10, a non-CNI indicator at 11, a
    PFD naming the ship solution, and a socket that keeps what it is sent.
    Prints each datagram as hex, one per line, for tools/c130j_cni_test.py to
    decode and check against the expected pages.

    Arguments: the tool folder, the fixtures file (a table by name), and the
    names of the three pages to put up, pilot first.
]]

local tool, fixtures_path, plt, cplt, aug = ...
local fixtures = dofile(fixtures_path)

-- ------------------------------------------------------------- the sim

--- A page's tree written back out as list_indication text.
local function indication(nodes)
    local out = {}
    local function walk(list)
        for _, node in ipairs(list) do
            out[#out + 1] = "-----------------------------------------"
            out[#out + 1] = node.k
            if node.v and #node.v > 0 then out[#out + 1] = node.v end
            if node.c then
                out[#out + 1] = "children are {"
                walk(node.c)
                out[#out + 1] = "}"
            end
        end
    end
    walk(nodes)
    return table.concat(out, "\n") .. "\n"
end

local screens = {
    [0] = "-----------------------------------------\nsoln\nINAV_1\n",
    [11] = indication({
        { k = "a", v = "1" }, { k = "b", v = "2" }, { k = "c", v = "3" },
        { k = "d", v = "4" }, { k = "e", v = "5" }, { k = "f", v = "6" },
        { k = "g", v = "7" },
    }),
}
local pages = { plt, cplt, aug }
for u = 1, 3 do
    if pages[u] then screens[7 + u] = indication(fixtures[pages[u]].cni.blocks) end
end

function list_indication(id) return screens[id] or "" end
function LoGetSelfData() return { Name = "C-130J-30" } end
function GetDevice() return nil end

lfs = {
    writedir = function() return os.getenv("TEMP") .. "\\" end,
    currentdir = function() return "." end,
}

local clock = 0
local datagrams = {}
package.preload["socket"] = function()
    return {
        gettime = function() return clock end,
        udp = function()
            return {
                settimeout = function() end,
                sendto = function(_, data, host, port)
                    assert(host == "127.0.0.1" and port == 16540)
                    datagrams[#datagrams + 1] = data
                end,
                close = function() end,
            }
        end,
    }
end

-- Loaded as DCS's dofile loads it: the chunk named with the bare path, not
-- Lua's "@path". The script finds its own folder from that name, and a match
-- that wanted the "@" left it nil in DCS while this test passed.
do
    local f = assert(io.open(tool .. "dsc-cni.lua", "rb"))
    local text = f:read("*a")
    f:close()
    assert(loadstring(text, tool .. "dsc-cni.lua"))()
end

-- ------------------------------------------------------------- a mission

local function hex(s)
    return (s:gsub(".", function(c) return string.format("%02x", c:byte()) end))
end

local function flush(label)
    for _, d in ipairs(datagrams) do io.write(label, "\t", hex(d), "\n") end
    datagrams = {}
end

-- What each unit should show: the same pages laid out directly, with what
-- the stand-in sim gives the script (no radios, INAV 1).
local render = loadfile(tool .. "render.lua")(tool)
local resolve = render.resolver(render.load_schema(tool .. "pages.lua"))
for u = 1, 3 do
    if pages[u] then
        local cni = fixtures[pages[u]].cni
        local blocks = render.flatten(cni.blocks)
        local text, styles, sizes = render.render(resolve(cni.title, blocks), blocks, nil, 1, render.session())
        for l = 1, #text do io.write("REF\t", u, "\t", l, "\t", text[l], "\t", styles[l], "\t", sizes[l], "\n") end
    end
end

LuaExportStart()
-- Three units, rendered one a tick.
for _ = 1, 6 do
    clock = clock + 0.1
    LuaExportAfterNextFrame()
end
flush("RUN")

-- Nothing changes: nothing is sent until the resend comes round.
clock = clock + 0.1
LuaExportAfterNextFrame()
flush("QUIET")
clock = clock + 2.0
LuaExportAfterNextFrame()
flush("RESEND")

LuaExportStop()
flush("STOP")
