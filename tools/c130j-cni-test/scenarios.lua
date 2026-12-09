--[[
    scenarios.lua

    The C-130J CNI checks that need more than one captured page: radio power,
    the INAV corner digit, and the session map reading rotaries off the
    crew's turns. Each is a port of a test in WCtrlDcsBiosBridge (MIT),
    Tests/CniInvertTests.cs and Tests/CniSessionMapTests.cs at c81bf96, with
    the same inputs and the same expectations.

    Run by tools/c130j_cni_test.py with the tool folder and a Lua file that
    returns the fixtures as a table by name.
]]

local tool, fixtures_path = ...
local fixtures = dofile(fixtures_path)
local render = loadfile(tool .. "render.lua")(tool)
local schema = render.load_schema(tool .. "pages.lua")
local resolve = render.resolver(schema)

local failures, checks = 0, 0

local function check(ok, what)
    checks = checks + 1
    if not ok then
        failures = failures + 1
        io.write("FAIL\t", what, "\n")
    end
end

local function copy(t)
    if type(t) ~= "table" then return t end
    local out = {}
    for k, v in pairs(t) do out[k] = copy(v) end
    return out
end

--- A fixture's cni, fresh each time so a scenario can change it.
local function load(name)
    return copy(fixtures[name].cni)
end

--- Runs, as CniGrid.ToRuns: maximal stretches of occupied cells (ink, or a
--- blank inside the highlight) sharing size and highlight.
local function runs_of(lines, sizes, styles)
    local runs = {}
    for l = 1, #lines do
        local text, size, style = lines[l], sizes[l], styles[l]
        local col = 1
        while col <= #text do
            local inv = style:sub(col, col) == "i"
            local occupied = text:sub(col, col) ~= " " or inv
            if not occupied then
                col = col + 1
            else
                local start, small = col, size:sub(col, col) == "s"
                local buf = {}
                while col <= #text do
                    local i2 = style:sub(col, col) == "i"
                    local occ = text:sub(col, col) ~= " " or i2
                    if not occ or i2 ~= inv or (size:sub(col, col) == "s") ~= small then break end
                    buf[#buf + 1] = text:sub(col, col)
                    col = col + 1
                end
                runs[#runs + 1] = {
                    line = l - 1, column = start - 1, text = table.concat(buf),
                    small = small, invert = inv,
                }
            end
        end
    end
    return runs
end

local function trim(s) return (s:gsub("^%s+", ""):gsub("%s+$", "")) end

local function draw(cni, session)
    local blocks = render.flatten(cni.blocks)
    local page = resolve(cni.title, blocks)
    local lines, styles, sizes = render.render(page, blocks, cni.radios, cni.soln, session)
    return runs_of(lines, sizes, styles)
end

--- Rewrite the top-level blocks, as the C# tests' `Blocks.Select(...)`.
local function with_blocks(cni, f)
    for i, b in ipairs(cni.blocks) do cni.blocks[i] = f(b) or b end
    return cni
end

-- ------------------------------------------------------- CniInvertTests

-- RadioPowerLightsTheWordItBelongsTo
for _, case in ipairs({ { true, "ON" }, { false, "OFF" } }) do
    local cni = load("232316-006")
    cni.radios = { { i = 7, f = 243000, on = case[1] } }
    local pwr
    for _, r in ipairs(draw(cni)) do
        if r.invert and r.line == 2 and r.column > 16 then
            check(pwr == nil, "radio power: one PWR run lit")
            pwr = r
        end
    end
    check(pwr and trim(pwr.text) == case[2], "radio power " .. tostring(case[1]) .. " lights " .. case[2])
    check(pwr and not pwr.small, "radio power: the lit word is large")
end

-- RadioOnAnotherFrequencyDoesNotLightThePage
do
    local cni = load("232316-016")
    cni.radios = { { i = 9, f = 264000, on = true } }
    local lit = false
    for _, r in ipairs(draw(cni)) do
        if r.invert and r.line == 2 and r.column > 16 then lit = true end
    end
    check(not lit, "a radio on another frequency lights nothing")
end

-- CornerDigitFollowsTheShipSolution
for _, case in ipairs({ { 1, true }, { 2, false }, { nil, false } }) do
    local cni = load("dump-001")
    cni.soln = case[1]
    local corner
    for _, r in ipairs(draw(cni)) do
        if r.line == 0 and r.column == 0 then corner = r end
    end
    check(corner and corner.text == "1", "corner digit is 1")
    check(corner and corner.invert == case[2],
        "corner digit boxed " .. tostring(case[2]) .. " on solution " .. tostring(case[1]))
end

-- ----------------------------------------------------- CniSessionMapTests

local GPS_PLAIN = "{19753290-0000-0000-0000-000000000001}"
local GPS_LIT = "{757F2030-0000-0000-0000-000000000002}"
local LAST_LIT = "{C4C1EA9A-0000-0000-0000-000000000003}"
local LAST_PLAIN = "{56E6A019-0000-0000-0000-000000000004}"
local REF_PLAIN = "{EDFA916F-0000-0000-0000-000000000005}"
local REF_LIT = "{D00E7CF6-0000-0000-0000-000000000006}"

local function power_up_with(gps, last, ref)
    return with_blocks(load("dump-001"), function(b)
        if b.v == "GPS" then b.k = gps
        elseif b.v == "LAST" then b.k = last
        elseif b.v == "REF" then b.k = ref end
    end)
end

local function alignment_lit(session, cni, word)
    for _, r in ipairs(draw(cni, session)) do
        if r.invert and trim(r.text) == word then return true end
    end
    return false
end

-- TwoTurnsSettleTheWholeRotary
do
    local s = render.session()
    local on_last = power_up_with(GPS_PLAIN, LAST_LIT, REF_PLAIN)
    local on_ref = power_up_with(GPS_PLAIN, LAST_PLAIN, REF_LIT)
    local on_gps = power_up_with(GPS_LIT, LAST_PLAIN, REF_PLAIN)
    check(not alignment_lit(s, copy(on_last), "LAST"), "rotary: nothing known before it moves")
    check(not alignment_lit(s, copy(on_ref), "REF"), "rotary: one turn is not enough")
    check(alignment_lit(s, copy(on_gps), "GPS"), "rotary: two turns settle GPS")
    check(alignment_lit(s, copy(on_ref), "REF"), "rotary: REF holds turning back")
    check(alignment_lit(s, copy(on_last), "LAST"), "rotary: LAST holds turning back")
end

-- NeverLightsTwoPositionsAtOnce
do
    local s = render.session()
    local states = {
        power_up_with(GPS_PLAIN, LAST_LIT, REF_PLAIN),
        power_up_with(GPS_PLAIN, LAST_PLAIN, REF_LIT),
        power_up_with(GPS_LIT, LAST_PLAIN, REF_PLAIN),
        power_up_with(GPS_PLAIN, LAST_LIT, REF_PLAIN),
    }
    for n, state in ipairs(states) do
        local words = 0
        for _, r in ipairs(draw(state, s)) do
            local t = trim(r.text)
            if r.invert and (t == "GPS" or t == "LAST" or t == "REF") then words = words + 1 end
        end
        check(words <= 1, "rotary: at most one position lit, turn " .. n)
    end
end

-- ForgetsWhenEveryElementIsReplaced
do
    local s = render.session()
    alignment_lit(s, power_up_with(GPS_PLAIN, LAST_LIT, REF_PLAIN), "LAST")
    alignment_lit(s, power_up_with(GPS_PLAIN, LAST_PLAIN, REF_LIT), "REF")
    alignment_lit(s, power_up_with(GPS_LIT, LAST_PLAIN, REF_PLAIN), "GPS")
    local rebuilt = power_up_with("{AAAA0001-0000-0000-0000-00000000000A}",
        "{AAAA0002-0000-0000-0000-00000000000B}",
        "{AAAA0003-0000-0000-0000-00000000000C}")
    local lit = false
    for _, r in ipairs(draw(rebuilt, s)) do
        local t = trim(r.text)
        if r.invert and (t == "GPS" or t == "LAST" or t == "REF") then lit = true end
    end
    check(not lit, "rotary: fresh elements forget what was learned")
end

-- AlignmentRotaryIsRecognisedAsASelector
do
    local found
    for _, page in ipairs(schema.pages) do
        if page.name == "POWER_UP" then
            for _, sel in ipairs(page.selectors) do
                if sel.key == "power_up_align" then found = sel end
            end
        end
    end
    check(found and table.concat(found.members, ",") ==
        "power_up_align_gps,power_up_align_last,power_up_align_ref",
        "POWER UP's alignment rotary is a selector of GPS, LAST, REF")
end

local function uhf1_radio_mode(adf_lit, bth, mn, sep)
    return with_blocks(load("232316-006"), function(b)
        if b.v == "ADF" then
            b.k = adf_lit and "{ADF-LIT}" or "{ADF-PLAIN}"
            b.v = adf_lit and "ADF" or "ADF/ "
        elseif b.v == "BTH" then b.k = bth
        elseif b.v == "MN" then b.k = mn
        elseif b.v == "/" then b.k = sep end
    end)
end

local function radio_mode(s, cni)
    for _, r in ipairs(draw(cni, s)) do
        local t = trim(r.text)
        if r.invert and (t == "ADF" or t == "ADF/" or t == "BTH" or t == "MN") then return t end
    end
    return nil
end

local function power(s, cni)
    for _, r in ipairs(draw(cni, s)) do
        if r.invert and r.line == 2 and r.column > 16 then return trim(r.text) end
    end
    return nil
end

-- EveryPositionOfTheRadioModeRotaryLightsInTurn
do
    local s = render.session()
    local on_adf = uhf1_radio_mode(true, "{BTH-OFF}", "{MN-OFF}", "{SEP-A}")
    local on_bth = uhf1_radio_mode(false, "{BTH-LIT}", "{MN-OFF}", "{SEP-B}")
    local on_mn = uhf1_radio_mode(false, "{BTH-OFF}", "{MN-LIT}", "{SEP-A}")
    radio_mode(s, copy(on_adf)); radio_mode(s, copy(on_bth)); radio_mode(s, copy(on_mn))
    check(radio_mode(s, copy(on_bth)) == "BTH", "radio mode: BTH lights in turn")
    check(radio_mode(s, copy(on_mn)) == "MN", "radio mode: MN lights in turn")
end

-- TextEvidenceOnOneMemberSettlesTheOnesBesideIt
do
    local s = render.session()
    local on_adf = uhf1_radio_mode(true, "{BTH-A}", "{MN-A}", "{SEP-A}")
    local on_bth = uhf1_radio_mode(false, "{BTH-B}", "{MN-A}", "{SEP-B}")
    check(radio_mode(s, on_adf) == "ADF", "radio mode: ADF settled by its own text")
    check(radio_mode(s, on_bth) == "BTH", "radio mode: one turn away from ADF settles BTH")
end

-- RadioPowerOutlivesTheFrameThatProvedIt
do
    local s = render.session()
    local tuned = load("232316-006")
    tuned.radios = { { i = 7, f = 243000, on = true } }
    check(power(s, tuned) == "ON", "radio power read from the device")
    check(power(s, load("232316-016")) == "ON", "radio power outlives the frame that proved it")
    check(power(s, load("232316-015")) == "OFF", "the other element behind PWR is the other word")
end

local function rebuilt(cni)
    local issued = 0
    local function reissue(blocks)
        for _, b in ipairs(blocks) do
            if b.k ~= "cni_title" and b.k ~= "cni_scratchpad" then
                issued = issued + 1
                b.k = string.format("{REBUILT-%04d}", issued)
            end
            if b.c then reissue(b.c) end
        end
    end
    reissue(cni.blocks)
    return cni
end

-- RebuiltPageIsNotReadThroughTheElementsItReplaced
do
    local s = render.session()
    local tuned = load("232316-006")
    tuned.radios = { { i = 7, f = 243000, on = true } }
    check(power(s, tuned) == "ON", "rebuild: radio power read first")
    check(power(s, rebuilt(load("232316-006"))) == nil, "rebuild: fresh elements light nothing")
end

io.write("SCENARIOS\t", checks, "\t", failures, "\n")
