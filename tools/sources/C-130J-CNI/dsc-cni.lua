--[=[
    dsc-cni.lua

    The C-130J's three CNI-MU screens as DCS-BIOS strings, for DCS Signal
    Converter. DCS-BIOS exports the C-130J's switches and lamps but not what
    its CNI-MUs show; this reads the screens the way DCS-BIOS reads any other
    display, lays each page out on the unit's 25x14 grid with render.lua, and
    sends the lines in DCS-BIOS's own wire format to the converter on
    127.0.0.1:16540. The signals it sends are listed, DCS-BIOS-shaped, in
    doc/json/C-130J.json beside this file.

    Installed by DCS Signal Converter's installer, which also adds this line
    to Saved Games\DCS\Scripts\Export.lua (or shows it to copy):

        pcall(function() local lfs=require('lfs');dofile(lfs.writedir()..[[Scripts\DSC-Sources\C-130J-CNI\dsc-cni.lua]]); end,nil)

    To remove it, delete that line and this folder. Nothing else refers to it.

    The reading side is a port of WCtrlDcsBiosBridge's wctrl-export.lua (MIT,
    copyright landre-cerp; see LICENSE-WCtrlDcsBiosBridge.txt), at
    commit c81bf96: the indication tree, the radios and the ship solution are
    read as it reads them, for the reasons it gives.

    Only list_indication, LoGetSelfData and the radios' get_frequency and
    is_on are ever called. Nothing here presses a key or throws a switch.
]=]

-- The script's own folder, from the name its chunk was loaded under. Lua's
-- dofile names it "@path"; DCS's names it with the bare path, so the "@" is
-- optional.
local dir = debug.getinfo(1, "S").source:match("^@?(.*[\\/])")

local log_path = lfs.writedir() .. "Logs\\dsc-cni.log"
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

local loaded, render = pcall(function() return loadfile(dir .. "render.lua")(dir) end)
local schema, resolve
if loaded then
    loaded, schema = pcall(render.load_schema, dir .. "pages.lua")
end
if loaded then
    resolve = render.resolver(schema)
else
    -- A broken install must not take DCS-BIOS or anything else in Export.lua
    -- down with it: say why once and leave the hooks alone.
    log("not started: " .. tostring(render or schema), "ERROR")
    return
end

local socket = require("socket")

-- ------------------------------------------------------------- the wire

local HOST, PORT = "127.0.0.1", 16540

-- Past every DCS-BIOS module: the highest DCS-BIOS uses ends well below this,
-- and DCS-BIOS's own metadata sits at 0xFFFE. Each string starts on a word,
-- so a 25-character line takes 26 bytes, and each line is followed by its
-- format string: three units of 14 lines, 2184 bytes from BASE.
local BASE = 0xF000
local LINE_BYTES = 26

local COLUMNS, LINES = render.COLUMNS, render.LINES
local BLANK = string.rep(" ", COLUMNS)

local UNITS = { "PLT", "CPLT", "AUG" }

local function address(unit, line, format)
    return BASE + (((unit - 1) * LINES + (line - 1)) * 2 + (format and 1 or 0)) * LINE_BYTES
end

local function u16(n)
    return string.char(n % 256, math.floor(n / 256) % 256)
end

--- One write of a line and its format, which sit side by side.
local function write(unit, line, text, format)
    local pad = string.rep(" ", LINE_BYTES - COLUMNS)
    return u16(address(unit, line, false)) .. u16(2 * LINE_BYTES) .. text .. pad .. format .. pad
end

-- Deliberately no 0xFFFE end of update: that word is DCS-BIOS's counter, and
-- the converter reads it from the real stream. It needs only the writes.
local SYNC = string.rep("U", 4)

--- DCS-BIOS's format alphabet, from the F-16 DED: `i` inverse, `b` big. A
--- selected field on the CNI is both, and takes `i`, so on the converter it
--- draws inverse at the size the page gives it.
local function format_line(text, style, size)
    local out = {}
    for c = 1, COLUMNS do
        if style:sub(c, c) == "i" then
            out[c] = "i"
        elseif text:sub(c, c) ~= " " and size:sub(c, c) ~= "s" then
            out[c] = "b"
        else
            out[c] = " "
        end
    end
    return table.concat(out)
end

-- ------------------------------------------------------------- indication
-- wctrl-export.lua's parse_indication_tree, unchanged: the nesting is what
-- says which of a toggle's words is lit.

local INDICATION_SPLIT = "-----------------------------------------"
local CHILDREN_START = "children are {"
local CHILDREN_END = "}"

local function parse_indication_tree(indicator_id)
    local indication = list_indication(indicator_id)
    if not indication or indication == "" then return nil, 0 end

    local root = {}
    local stack = { root }
    local node, value_lines, total = nil, nil, 0

    local function flush()
        if not node then return nil end
        total = total + 1
        node.n = total
        node.v = value_lines and table.concat(value_lines, "\n") or ""
        value_lines = nil
        local list = stack[#stack]
        list[#list + 1] = node
        local done = node
        node = nil
        return done
    end

    if indication:sub(-1) ~= "\n" then indication = indication .. "\n" end

    for line in string.gmatch(indication, "([^\n]*)\n") do
        if line == INDICATION_SPLIT then
            flush()
            node = {}
        elseif line == CHILDREN_START then
            local parent = flush()
            if parent then
                parent.c = {}
                stack[#stack + 1] = parent.c
            end
        elseif line == CHILDREN_END then
            flush()
            if #stack > 1 then table.remove(stack) end
        elseif node then
            if node.k == nil then
                node.k = line
            else
                value_lines = value_lines or {}
                value_lines[#value_lines + 1] = line
            end
        end
    end

    flush()
    return root, total
end

--- Every element name and value, so a toggle that swaps one element for
--- another while every value stays the same still reads as a change.
local function signature(nodes)
    local parts = {}
    local function walk(list)
        for _, node in ipairs(list) do
            parts[#parts + 1] = node.k
            parts[#parts + 1] = node.v
            if node.c then walk(node.c) end
        end
    end
    walk(nodes or {})
    return table.concat(parts, "\1")
end

-- ------------------------------------------------------------- the units
-- The three CNI-MUs are registered one after another, pilot, copilot,
-- augmented crew, so finding the pilot's finds all three. A page is found by
-- its title element, "cni_title", and each unit's indicator is trusted only
-- once it has shown one: until then, whatever sits next door could be drawn
-- on a CNI. Staying on it does not need the title, because the BASIC page
-- names its title with a GUID like any other element.

local AIRCRAFT = "C-130J-30"
local ANCHOR = "cni_title"
local MIN_BLOCKS = 6
local SCAN_LIMIT = 60
local RESOLVE_EVERY = 5.0

local first_id = nil
local next_resolve = 0

local units = {}

local function reset_units()
    for u = 1, #UNITS do
        units[u] = { session = render.session(), dirty = true, confirmed = false }
    end
end
reset_units()

local function looks_like_cni(id)
    local ok, nodes, total = pcall(parse_indication_tree, id)
    return ok and nodes and (total or 0) >= MIN_BLOCKS and render.find_named(nodes, ANCHOR) ~= nil
end

--- The pilot's indicator, from the lowest lit CNI page. A pilot whose screen
--- is dark when this runs leaves the copilot's found first, so while any
--- unit is dark the two indicators below are looked at again, and a page
--- found there moves every unit down.
local function find_units(now)
    if first_id and now < next_resolve then return end
    next_resolve = now + RESOLVE_EVERY

    if first_id then
        for below = 2, 1, -1 do
            local id = first_id - below
            if id >= 0 and looks_like_cni(id) then
                log(string.format("CNI at indicator %d, below %d: moving every unit down", id, first_id))
                first_id = id
                reset_units()
                return
            end
        end
        return
    end

    for id = 0, SCAN_LIMIT do
        if looks_like_cni(id) then
            first_id = id
            log(string.format("CNI at indicator %d: units at %d, %d and %d", id, id, id + 1, id + 2))
            reset_units()
            return
        end
    end
end

-- ------------------------------------------------------------- radios
-- The CNI shows a radio's power as OFF/ON with one word lit, and nothing in
-- the indication says which; the radio itself does. The frequency goes with
-- it so render.lua can pair a radio with the page that tunes it.

local RADIO_SCAN_LIMIT = 100
local radio_ids = nil

local function read_radios()
    if not radio_ids then
        local found = {}
        for id = 0, RADIO_SCAN_LIMIT do
            local ok, dev = pcall(GetDevice, id)
            if ok and type(dev) == "table" and dev.get_frequency and dev.is_on then
                if pcall(function() return dev:get_frequency() end) then found[#found + 1] = id end
            end
        end
        if #found == 0 then return nil end
        radio_ids = found
        log("radios: " .. table.concat(found, " "))
    end

    local out = {}
    for _, id in ipairs(radio_ids) do
        local ok, dev = pcall(GetDevice, id)
        if ok and type(dev) == "table" then
            local got, freq = pcall(function() return dev:get_frequency() end)
            local got_on, on = pcall(function() return dev:is_on() end)
            if got and got_on and type(freq) == "number" then
                out[#out + 1] = { i = id, f = math.floor(freq / 1000 + 0.5), on = on and true or false }
            end
        end
    end
    return #out > 0 and out or nil
end

local function radio_signature(radios)
    if not radios then return "" end
    local parts = {}
    for _, r in ipairs(radios) do
        parts[#parts + 1] = string.format("%d:%d:%s", r.i, r.f, tostring(r.on))
    end
    return table.concat(parts, "\2")
end

-- ------------------------------------------------------------- ship solution
-- Which INAV the corner digit boxes. The PFDs name it as "INAV_1"; it is
-- read again on the tick a page changes, since switching it changes a page
-- and nothing else, and otherwise on a slow timer.

local PFD_IDS = { 0, 2 }
local SOLN_EVERY = 5.0
local soln_value, soln_next = nil, 0

local function read_solution(now, force)
    if not force and now < soln_next then return soln_value end
    soln_next = now + SOLN_EVERY
    for _, id in ipairs(PFD_IDS) do
        local ok, raw = pcall(list_indication, id)
        if ok and type(raw) == "string" then
            local digit = raw:match("INAV_(%d)")
            if digit then
                soln_value = tonumber(digit)
                return soln_value
            end
        end
    end
    soln_value = nil
    return nil
end

-- ------------------------------------------------------------- the tick

local TICK = 0.1
-- Everything goes again this often, so a converter started mid-mission has
-- every line within this long.
local RESEND_EVERY = 2.0

local udp = nil
local next_tick, next_resend = 0, 0
local next_render = 1
-- What the converter was last sent, per unit: lines and formats.
local sent = {}

local function blank_sent()
    for u = 1, #UNITS do
        sent[u] = { text = {}, format = {} }
    end
end
blank_sent()

--- Lay out one unit's page, the one with news that has waited longest. One a
--- tick: a page seen for the first time costs tens of milliseconds, and this
--- runs on the sim's own thread.
local function render_one(radios, soln)
    for step = 0, #UNITS - 1 do
        local u = (next_render + step - 1) % #UNITS + 1
        local unit = units[u]
        if unit.dirty then
            unit.dirty = false
            next_render = u % #UNITS + 1
            if unit.nodes then
                local title = render.find_named(unit.nodes, ANCHOR)
                local blocks = render.flatten(unit.nodes)
                local page = resolve(title and title.v or "", blocks)
                local text, styles, sizes = render.render(page, blocks, radios, soln, unit.session)
                unit.text, unit.format = text, {}
                for l = 1, LINES do unit.format[l] = format_line(text[l], styles[l], sizes[l]) end
            else
                unit.text, unit.format = nil, nil
            end
            return
        end
    end
end

--- The writes for every line that differs from what was sent, or every line.
local function changes(all)
    local out = {}
    for u = 1, #UNITS do
        local unit, was = units[u], sent[u]
        for l = 1, LINES do
            local text = unit.text and unit.text[l] or BLANK
            local format = unit.format and unit.format[l] or BLANK
            if all or text ~= was.text[l] or format ~= was.format[l] then
                out[#out + 1] = write(u, l, text, format)
                was.text[l], was.format[l] = text, format
            end
        end
    end
    return out
end

local function send(writes)
    -- Kept well under a datagram's limit: each write is 56 bytes, so a frame
    -- of a whole unit is under 800.
    for first = 1, #writes, 14 do
        local frame = { SYNC }
        for i = first, math.min(first + 13, #writes) do frame[#frame + 1] = writes[i] end
        udp:sendto(table.concat(frame), HOST, PORT)
    end
end

local function in_c130j()
    local ok, self = pcall(LoGetSelfData)
    return ok and type(self) == "table" and self.Name == AIRCRAFT
end

local was_flying = false

local function update()
    local now = socket.gettime()
    if now < next_tick then return end
    next_tick = now + TICK

    if not in_c130j() then
        if was_flying then
            -- Another aircraft, or the same one rejoined: indicators and
            -- radios are numbered afresh, so nothing found carries over.
            was_flying = false
            first_id, radio_ids = nil, nil
            reset_units()
            blank_sent()
        end
        return
    end
    was_flying = true

    find_units(now)
    if not first_id then return end

    local turned = false
    for u = 1, #UNITS do
        local unit = units[u]
        local nodes, total = parse_indication_tree(first_id + u - 1)
        if (total or 0) < MIN_BLOCKS then nodes = nil end
        if nodes and not unit.confirmed then
            if render.find_named(nodes, ANCHOR) then
                unit.confirmed = true
                log(string.format("%s CNI-MU at indicator %d", UNITS[u], first_id + u - 1))
            else
                nodes = nil
            end
        end
        local content = nodes and signature(nodes) or ""
        if content ~= unit.content then
            unit.content, unit.nodes = content, nodes
            unit.dirty, turned = true, true
        end
    end

    local radios = read_radios()
    local soln = read_solution(now, turned)
    -- A radio's power or the solution changes what a page shows without
    -- changing an element on it, so either marks every lit unit for layout.
    local tail = radio_signature(radios) .. "\3" .. tostring(soln)
    for u = 1, #UNITS do
        local unit = units[u]
        if tail ~= unit.tail then
            unit.tail = tail
            if unit.nodes then unit.dirty = true end
        end
    end

    render_one(radios, soln)

    local all = now >= next_resend
    if all then next_resend = now + RESEND_EVERY end
    local writes = changes(all)
    if #writes > 0 then send(writes) end
end

local function start()
    udp = socket.udp()
    udp:settimeout(0)
    log("started, sending to " .. HOST .. ":" .. PORT)
end

local function stop()
    if udp then
        -- Blank the screens on the way out, so the last page does not stay
        -- up after the mission ends.
        reset_units()
        pcall(send, changes(true))
        udp:close()
        udp = nil
    end
    first_id, radio_ids = nil, nil
    soln_value, soln_next = nil, 0
    next_tick, next_resend = 0, 0
    was_flying = false
    blank_sent()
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
