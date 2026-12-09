--[[
    render.lua

    Lays a C-130J CNI-MU page out on its 25x14 grid, from what the sim's
    indication carries: element names and values in document order, and
    nothing about position, size or highlight.

    A port of WCtrlDcsBiosBridge's C# (MIT, copyright landre-cerp; see
    LICENSE-WCtrlDcsBiosBridge.txt): CniPageSchema, CniPageResolver,
    CniBlockMatcher, CniVariants, CniRadios, CniShipSolution, CniSessionMap and
    CniGrid, at commit c81bf96. The reasoning behind each rule is documented
    there at length and is not repeated here beyond what a reader of this file
    needs; the names follow theirs so the two can be read side by side.

    Pure: no DCS calls. dsc-cni.lua feeds it, and the offline test in
    tools/c130j_cni_test.py runs it under DCS's own luae.exe against the
    bridge's captured pages.

    Loaded with loadfile(dir .. "render.lua")(dir).
]]

local dir = ...
local regex = loadfile(dir .. "regex.lua")()

local M = {}

local COLUMNS, LINES = 25, 14
M.COLUMNS, M.LINES = COLUMNS, LINES

local ANCHOR_LEFT, ANCHOR_CENTER, ANCHOR_RIGHT = 0, 1, 2

-- ------------------------------------------------------------- helpers

local function compile_or_nil(pattern)
    local ok, re = pcall(regex.compile, pattern)
    if ok then return re end
    return nil
end

local function ends_with(s, suffix)
    return s ~= nil and #s >= #suffix and s:sub(-#suffix) == suffix
end

local function last_name(field)
    local cut = field:match(".*()_")
    if cut then return field:sub(cut + 1) end
    return field
end

--- Everything before the last underscore, or "" when there is none at a
--- position past the first character (C#: LastIndexOf('_') > 0).
local function stem(field)
    local cut = field:match(".*()_")
    if cut and cut > 1 then return field:sub(1, cut - 1) end
    return ""
end

local function sorted_keys(t)
    local keys = {}
    for k in pairs(t) do keys[#keys + 1] = k end
    table.sort(keys)
    return keys
end

-- ------------------------------------------------------------- schema
-- CniPageSchema: a slot's derived fields, worked out once per page.

local function is_static(s) return s.v ~= nil end
local function is_small(s) return (s.s or 0) ~= 0 end
local function is_invert(s) return (s.i or 0) ~= 0 end
local function is_container(s) return (s.k or 0) ~= 0 end
local function is_selected(s) return (s.st or 0) ~= 0 end
local function is_placeable(s) return (s.off or 0) == 0 and s.l ~= nil and s.l >= 0 and s.c ~= nil end
local function anchor(s) return s.a or ANCHOR_LEFT end

local function format_accepts(slot, text)
    if not slot.f or #slot.f == 0 then return false end
    if not slot.compiled then
        slot.compiled = {}
        for _, f in ipairs(slot.f) do
            local re = compile_or_nil(f)
            if re then slot.compiled[#slot.compiled + 1] = re end
        end
    end
    -- Remembered per slot: alignment asks every block of a page against every
    -- slot, and a page asks again each time it changes, mostly with the same
    -- values. Cleared when it grows, so a ticking clock cannot fill it.
    local seen = slot.accepted
    if not seen or slot.accepted_count > 256 then
        seen = {}
        slot.accepted, slot.accepted_count = seen, 0
    end
    local known = seen[text]
    if known ~= nil then return known end
    local ok = false
    for _, re in ipairs(slot.compiled) do
        if regex.test(re, text) then ok = true break end
    end
    seen[text] = ok
    slot.accepted_count = slot.accepted_count + 1
    return ok
end

local function pair_with(a, b)
    a.counterpart = b
    b.counterpart = a
end

--- Pairs opposite states within each bucket, in schema order.
local function pair_within(slots, key, opposed)
    opposed = opposed or function(a, b) return is_selected(a) ~= is_selected(b) end
    local buckets, order = {}, {}
    for _, slot in ipairs(slots) do
        local k = key(slot)
        if not buckets[k] then
            buckets[k] = {}
            order[#order + 1] = k
        end
        local b = buckets[k]
        b[#b + 1] = slot
    end
    for _, k in ipairs(order) do
        local pending = nil
        for _, slot in ipairs(buckets[k]) do
            if pending and opposed(pending, slot) then
                pair_with(pending, slot)
                pending = nil
            else
                pending = slot
            end
        end
    end
end

local function nz(v) return v == nil and "\0" or tostring(v) end

local function resolve_variants(page)
    local named = {}
    for _, s in ipairs(page.slots) do
        if s.ct then named[#named + 1] = s end
    end
    pair_within(named, function(s) return s.ct .. "|" .. nz(s.l) .. "|" .. nz(s.c) .. "|" .. anchor(s) end)

    local unpaired = {}
    for _, s in ipairs(named) do
        if not s.counterpart then unpaired[#unpaired + 1] = s end
    end
    pair_within(unpaired, function(s) return s.ct .. "|" .. nz(s.l) end)

    -- PairLeftovers: position and text only, opposed on the highlight.
    local loose = {}
    for _, s in ipairs(page.slots) do
        if not s.counterpart and s.l ~= nil then loose[#loose + 1] = s end
    end
    pair_within(loose, function(s)
        return nz(s.l) .. "|" .. nz(s.c) .. "|" .. anchor(s) .. "|" .. nz(s.v) .. "|"
            .. (s.f and table.concat(s.f, "|") or "")
    end, function(a, b) return is_invert(a) ~= is_invert(b) end)

    -- MarkTwoStateFields
    local states = {}
    for _, s in ipairs(page.slots) do
        if s.ct then
            local seen = states[s.ct] or {}
            seen[is_selected(s)] = true
            states[s.ct] = seen
        end
    end
    for _, s in ipairs(page.slots) do
        if s.ct and states[s.ct][true] and states[s.ct][false] then
            s.two_state = true
        end
    end

    -- FindSelectors: rotaries of three members or more, drawn within two lines.
    local fields, field_order = {}, {}
    for _, s in ipairs(page.slots) do
        if s.ct and s.two_state then
            if not fields[s.ct] then
                fields[s.ct] = {}
                field_order[#field_order + 1] = s.ct
            end
            local f = fields[s.ct]
            f[#f + 1] = s
        end
    end
    local stems, stem_order = {}, {}
    for _, ct in ipairs(field_order) do
        local any_invert = false
        for _, s in ipairs(fields[ct]) do
            if is_invert(s) then any_invert = true end
        end
        if any_invert then
            local st = stem(ct)
            if not stems[st] then
                stems[st] = {}
                stem_order[#stem_order + 1] = st
            end
            local list = stems[st]
            list[#list + 1] = ct
        end
    end
    page.selectors = {}
    for _, st in ipairs(stem_order) do
        if #st > 0 then
            local members = stems[st]
            table.sort(members)
            if #members >= 3 then
                local lo, hi
                for _, m in ipairs(members) do
                    for _, s in ipairs(fields[m]) do
                        if s.l ~= nil then
                            lo = (lo == nil or s.l < lo) and s.l or lo
                            hi = (hi == nil or s.l > hi) and s.l or hi
                        end
                    end
                end
                if lo ~= nil and hi - lo <= 2 then
                    page.selectors[#page.selectors + 1] = { key = st, members = members }
                end
            end
        end
    end

    -- FindColumns: one table column across several rows.
    local groups, group_order = {}, {}
    for _, s in ipairs(page.slots) do
        if s.two_state and s.ct and s.c ~= nil and s.counterpart then
            local key = last_name(s.ct) .. "|" .. s.c .. "|" .. anchor(s)
            if not groups[key] then
                groups[key] = {}
                group_order[#group_order + 1] = key
            end
            local g = groups[key]
            g[#g + 1] = s
        end
    end
    for _, key in ipairs(group_order) do
        local members = groups[key]
        local lines, ctrls, nl, nc = {}, {}, 0, 0
        for _, s in ipairs(members) do
            local lk = nz(s.l)
            if not lines[lk] then lines[lk] = true; nl = nl + 1 end
            if not ctrls[s.ct] then ctrls[s.ct] = true; nc = nc + 1 end
        end
        if nl >= 2 and nc >= 2 then
            for _, s in ipairs(members) do s.column = key end
        end
    end
end

--- Load the schema from pages.lua and prepare every page.
function M.load_schema(path)
    local schema = dofile(path)
    for _, page in ipairs(schema.pages) do
        resolve_variants(page)
    end
    return schema
end

-- ------------------------------------------------------------- blocks

--- Blocks in document order, children straight after their container.
function M.flatten(blocks)
    local flat = {}
    local function walk(nodes)
        if not nodes then return end
        for _, node in ipairs(nodes) do
            flat[#flat + 1] = node
            walk(node.c)
        end
    end
    walk(blocks)
    return flat
end

local function find_named(nodes, name)
    for _, node in ipairs(nodes or {}) do
        if node.k == name then return node end
    end
    return nil
end
M.find_named = find_named

-- ------------------------------------------------------------- resolver

local COUNTER_PATTERN = regex.compile([[^\s*\d+\s*/\s*\d+\s*$]])
local COUNTER_FORMAT = regex.compile([[^\^(?:\(\?:)?\d+/]])

local function normalise(counter)
    return (counter:gsub("[ \t]", ""))
end

--- A resolver over one schema, as CniPageResolver.
function M.resolver(schema)
    local by_title, by_pattern, untitled = {}, {}, {}
    for _, page in ipairs(schema.pages) do
        if page.title and #page.title > 0 then
            by_title[page.title] = by_title[page.title] or {}
            local list = by_title[page.title]
            list[#list + 1] = page
        elseif page.rx and #page.rx > 0 then
            for _, rx in ipairs(page.rx) do
                local re = compile_or_nil(rx)
                if re then
                    by_pattern[#by_pattern + 1] = { re = re, page = page }
                else
                    untitled[#untitled + 1] = page
                end
            end
        else
            untitled[#untitled + 1] = page
        end
    end

    local function landmark_score(page, blocks)
        local drawn = {}
        for _, b in ipairs(blocks) do
            if b.v and #b.v > 0 then drawn[b.v] = true end
        end
        local seen, score = {}, 0
        for _, s in ipairs(page.slots) do
            if s.v and #s.v > 0 and not seen[s.v] then
                seen[s.v] = true
                if drawn[s.v] then score = score + 1 end
            end
        end
        return score
    end

    local function resolve_untitled(blocks)
        local best, best_score, best_delta = nil, -1, math.huge
        for _, page in ipairs(untitled) do
            local score = landmark_score(page, blocks)
            local delta = math.abs(#page.slots - #blocks)
            if score > best_score or (score == best_score and delta < best_delta) then
                best, best_score, best_delta = page, score, delta
            end
        end
        if best_score > 0 or best_delta <= 4 then return best end
        return nil
    end

    -- Titles a pattern matched, remembered: a crew moves among a handful of
    -- pages, and each change would otherwise test every pattern again.
    local matched_titles, matched_count = {}, 0

    local function candidates(title)
        if by_title[title] then return by_title[title] end
        if matched_titles[title] then return matched_titles[title] end
        local out, seen = {}, {}
        for _, e in ipairs(by_pattern) do
            if not seen[e.page] and regex.test(e.re, title) then
                seen[e.page] = true
                out[#out + 1] = e.page
            end
        end
        if matched_count > 256 then matched_titles, matched_count = {}, 0 end
        matched_titles[title] = out
        matched_count = matched_count + 1
        return out
    end

    local function counter_format_fits(page, counter)
        local n = normalise(counter)
        if not page.counter_formats then
            page.counter_formats, page.counter_fits = {}, {}
            for _, s in ipairs(page.slots) do
                for _, f in ipairs(s.f or {}) do
                    if regex.test(COUNTER_FORMAT, f) then
                        local re = compile_or_nil(f)
                        if re then page.counter_formats[#page.counter_formats + 1] = re end
                    end
                end
            end
        end
        local known = page.counter_fits[n]
        if known ~= nil then return known end
        local fits = false
        for _, re in ipairs(page.counter_formats) do
            if regex.test(re, n) then fits = true break end
        end
        page.counter_fits[n] = fits
        return fits
    end

    return function(title, blocks)
        title = title or ""
        if #title == 0 then return resolve_untitled(blocks) end

        local list = candidates(title)
        if #list == 0 then return nil end
        if #list == 1 then return list[1] end

        local counter
        for _, b in ipairs(blocks) do
            if b.v and #b.v > 0 and regex.test(COUNTER_PATTERN, b.v) then
                counter = b.v
                break
            end
        end

        if counter then
            local n = normalise(counter)
            local on_counter = {}
            for _, p in ipairs(list) do
                if p.counter and normalise(p.counter) == n then on_counter[#on_counter + 1] = p end
            end
            if #on_counter == 1 then return on_counter[1] end
            if #on_counter > 1 then list = on_counter end
            if #on_counter == 0 then
                local on_format = {}
                for _, p in ipairs(list) do
                    if counter_format_fits(p, counter) then on_format[#on_format + 1] = p end
                end
                if #on_format == 1 then return on_format[1] end
                if #on_format > 1 then list = on_format end
            end
        end

        local best, best_key
        for _, p in ipairs(list) do
            local key = { -landmark_score(p, blocks), math.abs(#p.slots - #blocks), p.id }
            local better = best == nil
                or key[1] < best_key[1]
                or (key[1] == best_key[1] and (key[2] < best_key[2]
                    or (key[2] == best_key[2] and key[3] < best_key[3])))
            if better then best, best_key = p, key end
        end
        return best
    end
end

-- ------------------------------------------------------------- matcher

local SCORE_LITERAL_HIT = 4
local SCORE_CONTAINER = 3
local SCORE_DYNAMIC = 1
local SCORE_UNINFORMATIVE = -2
local SCORE_FORMAT_MISS = -2
local SCORE_UNSET_MISMATCH = -3
local GAP_SLOT = -1
local GAP_BLOCK = -8
local GAP_EMPTY_BLOCK = -4
local SCORE_BANNER = 14
local FORBIDDEN = -1000000
local PENALTY_HIGHLIGHTED = -1

local function gap(block)
    if block.v == nil or #block.v == 0 then return GAP_EMPTY_BLOCK end
    return GAP_BLOCK
end

local function is_marker(slot)
    return slot ~= nil and slot.l ~= nil and slot.cs ~= nil and ends_with(slot.cs, "_disc")
end

local function is_leg_name(slot)
    return slot.cs ~= nil and ends_with(slot.cs, "_name")
end

local function unset(text)
    if #text == 0 then return false end
    return text:match("^[%- %]]+$") ~= nil
end

local SIZE_SUFFIXES = { "_ord", "_sf" }

local function same_cell(a, b)
    if a.l == nil or a.l ~= b.l or a.c ~= b.c or anchor(a) ~= anchor(b) then return false end
    if a.v ~= nil or b.v ~= nil or a.cs == nil then return false end
    for _, suffix in ipairs(SIZE_SUFFIXES) do
        if b.cs == a.cs .. suffix then return true end
    end
    return false
end

local function one_per_cell(slots)
    local kept = {}
    for i, slot in ipairs(slots) do
        if not (i > 1 and same_cell(slots[i - 1], slot)) then kept[#kept + 1] = slot end
    end
    return kept
end

local function pair_score(block, slot)
    local value = block.v or ""
    local has_children = block.c ~= nil and #block.c > 0

    local role = 0
    if block.k == "cni_title" then role = 1 elseif block.k == "cni_scratchpad" then role = 2 end
    local named = slot.nm or 0
    if role ~= 0 or named ~= 0 then
        return role == named and SCORE_LITERAL_HIT or FORBIDDEN
    end

    if is_container(slot) then
        if has_children then return SCORE_CONTAINER end
        return #value == 0 and SCORE_DYNAMIC or FORBIDDEN
    end
    if has_children then return FORBIDDEN end

    if is_static(slot) then
        return value == slot.v and SCORE_LITERAL_HIT or FORBIDDEN
    end

    local banner = value:find("DISCONTINUIT", 1, true) ~= nil
    local marker = slot.cs ~= nil and ends_with(slot.cs, "_disc")
    if banner or marker then
        return (banner and marker) and SCORE_BANNER or FORBIDDEN
    end

    if slot.f and #slot.f > 0 and not format_accepts(slot, value) then
        return SCORE_FORMAT_MISS
    end

    local weight = slot.w or 0
    if weight > 0 then
        return unset(value) and SCORE_UNSET_MISMATCH or (SCORE_DYNAMIC + weight)
    end
    return SCORE_UNINFORMATIVE
end

local function score(block, slot, selected, banners)
    local fit = pair_score(block, slot)
    if fit == FORBIDDEN then return fit end

    if banners and slot.l ~= nil and not is_static(slot)
        and (banners[slot.l] or banners[slot.l - 1])
        and not is_marker(slot) and not is_leg_name(slot) then
        return FORBIDDEN
    end

    local other = slot.counterpart
    if not other then return fit end

    local in_selected = slot.column ~= nil and selected ~= nil and selected[slot.column]
    if in_selected then
        if is_invert(slot) or not is_invert(other) then return fit end
        return FORBIDDEN
    end
    if is_invert(slot) then return fit + PENALTY_HIGHLIGHTED end
    return fit
end

local function align_once(blocks, all_slots, selected, banners)
    local result = {}
    local n = #blocks
    if n == 0 or #all_slots == 0 then return result end

    local slots = one_per_cell(all_slots)
    local m = #slots

    local sc, used, from = {}, {}, {}
    for i = 0, n do
        sc[i], used[i], from[i] = {}, {}, {}
    end
    sc[0][0], used[0][0] = 0, 0
    for j = 1, m do
        sc[0][j] = sc[0][j - 1] + GAP_SLOT
        used[0][j] = 0
        from[0][j] = 1
    end
    for i = 1, n do
        sc[i][0] = sc[i - 1][0] + gap(blocks[i])
        used[i][0] = 0
        from[i][0] = 2
    end

    for i = 1, n do
        local block = blocks[i]
        local block_gap = gap(block)
        local row, prev = sc[i], sc[i - 1]
        local urow, uprev = used[i], used[i - 1]
        for j = 1, m do
            local pair = score(block, slots[j], selected, banners)
            local diagonal = (pair == FORBIDDEN) and FORBIDDEN or (prev[j - 1] + pair)
            local skip_slot = row[j - 1] + GAP_SLOT
            local skip_block = prev[j] + block_gap
            local best = math.max(diagonal, skip_slot, skip_block)

            local diagonal_used = uprev[j - 1] + j
            local skip_slot_used = urow[j - 1]
            local skip_block_used = uprev[j]

            if diagonal == best
                and (skip_slot ~= best or diagonal_used <= skip_slot_used)
                and (skip_block ~= best or diagonal_used <= skip_block_used) then
                row[j], urow[j], from[i][j] = diagonal, diagonal_used, 0
            elseif skip_slot == best and (skip_block ~= best or skip_slot_used <= skip_block_used) then
                row[j], urow[j], from[i][j] = skip_slot, skip_slot_used, 1
            else
                row[j], urow[j], from[i][j] = skip_block, skip_block_used, 2
            end
        end
    end

    local x, y = n, m
    while x > 0 and y > 0 do
        local f = from[x][y]
        if f == 0 then
            result[x] = slots[y]
            x, y = x - 1, y - 1
        elseif f == 1 then
            y = y - 1
        else
            x = x - 1
        end
    end
    return result
end

--- For each block, the slot it was matched to (nil where none), as
--- CniBlockMatcher.Align. Indexed like `blocks`; holes are unmatched.
function M.align(blocks, slots)
    local first = align_once(blocks, slots, nil, nil)
    local selected, any_selected = {}, false
    local banners, any_banner = {}, false
    for i = 1, #blocks do
        local s = first[i]
        if s and is_invert(s) and s.column ~= nil then
            selected[s.column] = true
            any_selected = true
        end
        if is_marker(s) then
            banners[s.l] = true
            any_banner = true
        end
    end
    if not any_selected and not any_banner then return first end
    return align_once(blocks, slots, selected, banners)
end

-- ------------------------------------------------------------- radios

local function radio_prefix(controller)
    local cut = controller:find("_", 1, true)
    if cut and cut > 1 then return controller:sub(1, cut - 1) end
    return nil
end

local function parse_kilohertz(text)
    if text == nil or #text == 0 then return nil end
    local mhz, frac = text:match("(%d+)%.(%d%d?%d?)")
    if not mhz then return nil end
    frac = frac .. string.rep("0", 3 - #frac)
    return tonumber(mhz) * 1000 + tonumber(frac)
end

local function record_state(states, field, selected)
    local seen = states[field]
    if seen ~= nil and seen ~= selected then
        states[field] = "conflict"
        return
    end
    if seen == "conflict" then return end
    states[field] = selected
end

local function observe_radios(states, matched, blocks, radios)
    if not radios or #radios == 0 then return end
    local powered, found_any = {}, false
    for i = 1, #blocks do
        local slot = matched[i]
        local named = slot and (slot.cs or slot.ct)
        if named then
            local prefix = radio_prefix(named)
            if prefix and powered[prefix] == nil then
                local tuned = parse_kilohertz(blocks[i].v)
                if tuned then
                    for _, r in ipairs(radios) do
                        if r.f and math.abs(r.f - tuned) <= 1 then
                            if r.on ~= nil then
                                powered[prefix] = r.on
                                found_any = true
                            end
                            break
                        end
                    end
                end
            end
        end
    end
    if not found_any then return end

    for i = 1, #blocks do
        local slot = matched[i]
        local field = slot and slot.ct
        if field then
            local radio, word = field:match("^(.+)_power_(on)$")
            if not radio then radio, word = field:match("^(.+)_power_(off)$") end
            if radio and powered[radio] ~= nil then
                local on = powered[radio]
                local selected
                if word == "on" then selected = on else selected = not on end
                record_state(states, field, selected)
            end
        end
    end
end

-- ------------------------------------------------------------- session
-- CniSessionMap: which element of a field is the lit one, for as long as
-- the sim keeps issuing it. One per CNI-MU.

function M.session()
    local S = { known = {}, seen = {}, current = {}, landmarks = {} }

    local function known(field, identity)
        local elements = S.known[field]
        if not elements then return nil end
        if elements[identity] ~= nil then return elements[identity] end
        for _, lit in pairs(elements) do
            if lit == true then return false end
        end
        for _, lit in pairs(elements) do
            if lit == false then return true end
        end
        return nil
    end

    local function mark(field, element, lit)
        local elements = S.known[field]
        if not elements then
            elements = {}
            S.known[field] = elements
        end
        if elements[element] ~= nil and elements[element] ~= lit then
            for k in pairs(elements) do elements[k] = nil end
        end
        elements[element] = lit
        if not lit then return end
        for k in pairs(elements) do
            if k ~= element then elements[k] = false end
        end
    end

    local function drawn_fields(blocks, matched)
        local parts = {}
        for i = 1, #blocks do
            local slot = matched[i]
            local element = blocks[i].k
            if slot and slot.two_state and slot.ct and element and #element > 0 then
                parts[slot.ct] = parts[slot.ct] or {}
                local p = parts[slot.ct]
                p[#p + 1] = element
            end
        end
        local drawn = {}
        for field, elements in pairs(parts) do
            table.sort(elements)
            drawn[field] = table.concat(elements, "|")
        end
        return drawn
    end

    local function rebuilt(page, blocks, matched)
        local now, any = {}, false
        for i = 1, #blocks do
            local slot = matched[i]
            local element = blocks[i].k
            if slot and is_static(slot) and slot.ct == nil and (slot.nm or 0) == 0
                and slot.counterpart == nil and element and #element > 0 then
                now[slot.n] = element
                any = true
            end
        end
        local before = S.landmarks[page.id]
        if not before then
            if any then S.landmarks[page.id] = now end
            return false
        end
        local shared, agreed = 0, 0
        for n, element in pairs(now) do
            if before[n] ~= nil then
                shared = shared + 1
                if before[n] == element then agreed = agreed + 1 end
            end
        end
        for n, element in pairs(now) do before[n] = element end
        return shared > 0 and agreed == 0
    end

    local function forget(page)
        for _, slot in ipairs(page.slots) do
            if slot.ct then S.known[slot.ct] = nil end
        end
        for _, sel in ipairs(page.selectors) do S.seen[sel.key] = nil end
    end

    local function close(selector, drawn)
        local lit = {}
        for _, m in ipairs(selector.members) do
            if known(m, drawn[m]) == true then lit[m] = true end
        end
        if next(lit) then
            for _, m in ipairs(selector.members) do
                if not lit[m] then mark(m, drawn[m], false) end
            end
            return
        end
        local open
        local count = 0
        for _, m in ipairs(selector.members) do
            if known(m, drawn[m]) == nil then
                open = m
                count = count + 1
            end
        end
        if count == 1 then mark(open, drawn[open], true) end
    end

    local function compare(selector, before, now)
        local held = {}
        for _, m in ipairs(selector.members) do
            if before[m] ~= nil and before[m] == now[m] then held[#held + 1] = m end
        end
        if #held == #selector.members then return end
        if #held == 0 then
            for _, m in ipairs(selector.members) do S.known[m] = nil end
            return
        end
        for _, m in ipairs(held) do mark(m, now[m], false) end
    end

    function S.lit(field)
        local drawn = S.current[field]
        if drawn == nil then return nil end
        return known(field, drawn)
    end

    function S.observe(page, blocks, matched, states)
        if rebuilt(page, blocks, matched) then forget(page) end
        local drawn = drawn_fields(blocks, matched)
        S.current = {}
        for field, identity in pairs(drawn) do S.current[field] = identity end

        if states then
            for _, field in ipairs(sorted_keys(states)) do
                local state = states[field]
                if (state == true or state == false) and drawn[field] then
                    mark(field, drawn[field], state)
                end
            end
        end

        for _, sel in ipairs(page.selectors) do
            local members, count = {}, 0
            for _, m in ipairs(sel.members) do
                if drawn[m] then
                    members[m] = drawn[m]
                    count = count + 1
                end
            end
            if count == #sel.members then
                local before = S.seen[sel.key]
                if before then
                    compare(sel, before, members)
                    close(sel, before)
                end
                S.seen[sel.key] = members
                close(sel, members)
            end
        end
    end

    return S
end

-- ------------------------------------------------------------- variants

local function emphasis(slot)
    return (is_invert(slot) and 2 or 0) + (is_small(slot) and 0 or 1)
end

local function neutral(slot, other)
    if not is_invert(slot) and not is_invert(other) and is_selected(slot) ~= is_selected(other) then
        return is_selected(slot) and other or slot
    end
    return emphasis(slot) <= emphasis(other) and slot or other
end

local function decisive(slot)
    if not slot.two_state then return false end
    local other = slot.counterpart
    if not other then return true end
    if slot.column ~= nil and is_invert(slot) and not is_invert(other) then return true end
    if not is_static(slot) or not is_static(other) then return false end
    return slot.v ~= other.v
end

local function observe(matched, count)
    local states = {}
    for i = 1, count do
        local slot = matched[i]
        if slot and slot.ct and decisive(slot) then
            local seen = states[slot.ct]
            if seen ~= nil then
                if seen ~= is_selected(slot) then states[slot.ct] = "conflict" end
            else
                states[slot.ct] = is_selected(slot)
            end
        end
    end
    return states
end

local function observe_absences(states, matched, count, page)
    local drawn = {}
    for i = 1, count do
        if matched[i] then drawn[matched[i]] = true end
    end
    for _, slot in ipairs(page.slots) do
        local field = slot.ct
        if field and slot.two_state and slot.counterpart == nil and is_static(slot)
            and is_placeable(slot) and not drawn[slot] and states[field] == nil then
            states[field] = not is_selected(slot)
        end
    end
end

local function choose_corner(slot, other, text, solution)
    if solution == nil then return nil end
    if slot.cs ~= "cni_sp" and other.cs ~= "cni_sp" then return nil end
    local digit = text and text:match("^%s*(.-)%s*$")
    if not digit or #digit ~= 1 or not digit:match("%d") then return nil end
    local boxed = tonumber(digit) == solution
    if is_invert(slot) == boxed then return slot end
    return other
end

--- Rewrites `matched` to the variant of each field the evidence supports, as
--- CniVariants.Apply. States are true, false or "conflict" (C#'s null).
local function apply_variants(matched, page, blocks, radios, solution, session)
    local count = #blocks
    local states = observe(matched, count)
    observe_absences(states, matched, count, page)
    observe_radios(states, matched, blocks, radios)

    if session then
        local settled = {}
        for k, v in pairs(states) do
            if v ~= "conflict" then settled[k] = v end
        end
        session.observe(page, blocks, matched, settled)
        for i = 1, count do
            local slot = matched[i]
            if slot and slot.ct and states[slot.ct] == nil then
                local lit = session.lit(slot.ct)
                if lit ~= nil then states[slot.ct] = lit end
            end
        end
    end

    for i = 1, count do
        local slot = matched[i]
        local other = slot and slot.counterpart
        if other then
            local state = slot.ct and states[slot.ct]
            if state == true or state == false then
                matched[i] = (state == is_selected(slot)) and slot or other
            else
                local corner = choose_corner(slot, other, blocks[i].v, solution)
                matched[i] = corner or neutral(slot, other)
            end
        end
    end
end

-- ------------------------------------------------------------- grid

--- The module's characters as single bytes, one per cell: UTF-8 decoded,
--- the em dash its rules are drawn with made a hyphen, anything up to 255
--- its Latin-1 byte as DCS-BIOS sends it, and anything beyond a `?`.
local function to_bytes(s)
    if not s:find("[\128-\255]") then return s end
    local out = {}
    local i = 1
    while i <= #s do
        local b = s:byte(i)
        local cp, len
        if b < 0x80 then cp, len = b, 1
        elseif b >= 0xF0 then cp, len = nil, 4
        elseif b >= 0xE0 then
            cp, len = (b % 0x10) * 4096 + ((s:byte(i + 1) or 0) % 0x40) * 64 + ((s:byte(i + 2) or 0) % 0x40), 3
        elseif b >= 0xC0 then
            cp, len = (b % 0x20) * 64 + ((s:byte(i + 1) or 0) % 0x40), 2
        else cp, len = nil, 1
        end
        if cp == 0x2014 then out[#out + 1] = "-"
        elseif cp and cp <= 255 then out[#out + 1] = string.char(cp)
        else out[#out + 1] = "?"
        end
        i = i + len
    end
    return table.concat(out)
end
M.to_bytes = to_bytes

local function start_column(a, origin, length)
    if a == ANCHOR_RIGHT then return origin - length end
    if a == ANCHOR_CENTER then return origin - math.floor(length / 2) end
    return origin
end

local function free(grid, origins, line, start, length, origin)
    for i = 0, length - 1 do
        local col = start + i
        if col >= 0 and col < COLUMNS then
            if grid[line][col] ~= " " and origins[line][col] ~= origin then return false end
        end
    end
    return true
end

local function reflow(grid, origins, line, start, length, a, origin)
    if free(grid, origins, line, start, length, origin) then return start end
    local step = (a == ANCHOR_RIGHT) and -1 or 1
    for shift = 1, COLUMNS - 1 do
        local candidate = start + shift * step
        if candidate < 0 or candidate + length > COLUMNS then break end
        if free(grid, origins, line, candidate, length, origin) then return candidate end
    end
    return start
end

--- Render one page. Returns `lines`, `styles` and `sizes`, LINES strings of
--- COLUMNS characters each: the text as the module wrote it (see to_bytes);
--- per cell `i` for inverse, `s` for small, `.` for a large or empty cell,
--- where a blank only counts as styled if it is inverse, as the bridge's runs;
--- and per cell `s` where it is small whatever else it is.
function M.render(page, blocks, radios, solution, session)
    local grid, small, invert, origins = {}, {}, {}, {}
    for l = 0, LINES - 1 do
        grid[l], small[l], invert[l], origins[l] = {}, {}, {}, {}
        for c = 0, COLUMNS - 1 do
            grid[l][c], small[l][c], invert[l][c] = " ", false, false
        end
    end

    if page and blocks then
        local matched = M.align(blocks, page.slots)
        apply_variants(matched, page, blocks, radios, solution, session)
        for i = 1, #blocks do
            local slot = matched[i]
            if slot and is_placeable(slot) then
                local text = to_bytes(blocks[i].v or "")
                local line = slot.l
                if #text > 0 and line >= 0 and line < LINES then
                    local origin = slot.c
                    local a = anchor(slot)
                    local start = start_column(a, origin, #text)
                    start = reflow(grid, origins, line, start, #text, a, origin)
                    for k = 1, #text do
                        local col = start + k - 1
                        if col >= 0 and col < COLUMNS then
                            local ch = text:sub(k, k)
                            if not (ch == " " and grid[line][col] ~= " ") then
                                grid[line][col] = ch
                                small[line][col] = is_small(slot)
                                invert[line][col] = is_invert(slot)
                                origins[line][col] = origin
                            end
                        end
                    end
                end
            end
        end
    end

    local lines, styles, sizes = {}, {}, {}
    for l = 0, LINES - 1 do
        local t, s, z = {}, {}, {}
        for c = 0, COLUMNS - 1 do
            t[#t + 1] = grid[l][c]
            if invert[l][c] then s[#s + 1] = "i"
            elseif grid[l][c] ~= " " and small[l][c] then s[#s + 1] = "s"
            else s[#s + 1] = "." end
            z[#z + 1] = small[l][c] and "s" or "."
        end
        lines[l + 1] = table.concat(t)
        styles[l + 1] = table.concat(s)
        sizes[l + 1] = table.concat(z)
    end
    return lines, styles, sizes
end

return M
