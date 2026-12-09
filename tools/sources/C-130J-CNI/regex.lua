--[[
    regex.lua

    A small backtracking matcher for the regular expressions in the C-130J
    CNI page schema (pages.lua). Lua patterns cannot express alternation, and
    the schema's formats are .NET regular expressions built from the module's
    printf formats, so they need something of their own.

    Only what the schema uses is understood: literals and backslash escapes,
    `.`, `\s`, `\d`, character classes with ranges and negation, `*`, `+` and
    `?`, non-capturing groups `(?:...)` with `|`, and the anchors `^` and `$`.
    Anything else is refused when the pattern is compiled, so a schema that
    grows a feature fails loudly in the offline test rather than matching
    wrongly in flight.

    .NET semantics where they differ from the obvious: `.` does not match a
    newline, and `$` also matches before a final newline.

    Ported for this tool; the patterns themselves come from WCtrlDcsBiosBridge
    (MIT), see pages.lua.
]]

local M = {}

local SPACE = { [" "] = true, ["\t"] = true, ["\n"] = true, ["\r"] = true, ["\f"] = true, ["\v"] = true }

local function is_digit(c)
    return c >= "0" and c <= "9"
end

-- ------------------------------------------------------------------ parse

local parse_alternation

--- One escape after a backslash, as a node.
local function escape_node(c)
    if c == "s" then return { t = "space" } end
    if c == "d" then return { t = "digit" } end
    if c:match("[%w]") then
        error("regex: unsupported escape \\" .. c)
    end
    return { t = "lit", c = c }
end

--- A character class starting after its `[`. Returns the node and the index
--- after its `]`.
local function parse_class(p, i)
    local node = { t = "class", items = {}, neg = false }
    if p:sub(i, i) == "^" then
        node.neg = true
        i = i + 1
    end
    local first = true
    while true do
        local c = p:sub(i, i)
        if c == "" then error("regex: unterminated class in " .. p) end
        if c == "]" and not first then return node, i + 1 end
        first = false
        local lo
        if c == "\\" then
            local e = p:sub(i + 1, i + 1)
            if e == "s" then
                node.items[#node.items + 1] = { space = true }
                i = i + 2
            elseif e == "d" then
                node.items[#node.items + 1] = { lo = "0", hi = "9" }
                i = i + 2
            else
                lo = e
                i = i + 2
            end
        else
            lo = c
            i = i + 1
        end
        if lo then
            -- A range, unless the dash is the last thing in the class.
            if p:sub(i, i) == "-" and p:sub(i + 1, i + 1) ~= "]" and p:sub(i + 1, i + 1) ~= "" then
                local hi = p:sub(i + 1, i + 1)
                if hi == "\\" then
                    hi = p:sub(i + 2, i + 2)
                    i = i + 3
                else
                    i = i + 2
                end
                node.items[#node.items + 1] = { lo = lo, hi = hi }
            else
                node.items[#node.items + 1] = { lo = lo, hi = lo }
            end
        end
    end
end

--- One atom and any quantifier after it.
local function parse_atom(p, i)
    local c = p:sub(i, i)
    local node
    if c == "(" then
        if p:sub(i + 1, i + 2) ~= "?:" then
            error("regex: only (?: groups are supported in " .. p)
        end
        local alts
        alts, i = parse_alternation(p, i + 3)
        if p:sub(i, i) ~= ")" then error("regex: unbalanced ( in " .. p) end
        node = { t = "group", alts = alts }
        i = i + 1
    elseif c == "[" then
        node, i = parse_class(p, i + 1)
    elseif c == "\\" then
        node = escape_node(p:sub(i + 1, i + 1))
        i = i + 2
    elseif c == "." then
        node = { t = "any" }
        i = i + 1
    elseif c == "^" then
        node = { t = "bol" }
        i = i + 1
    elseif c == "$" then
        node = { t = "eol" }
        i = i + 1
    elseif c == "{" then
        error("regex: counted repeats are not supported in " .. p)
    else
        node = { t = "lit", c = c }
        i = i + 1
    end

    local q = p:sub(i, i)
    if q == "*" or q == "+" or q == "?" then
        if p:sub(i + 1, i + 1) == "?" then error("regex: lazy quantifiers are not supported in " .. p) end
        node = { t = "rep", node = node, min = (q == "+") and 1 or 0, max = (q == "?") and 1 or math.huge }
        i = i + 1
    end
    return node, i
end

local function parse_sequence(p, i)
    local seq = {}
    while i <= #p do
        local c = p:sub(i, i)
        if c == "|" or c == ")" then break end
        local node
        node, i = parse_atom(p, i)
        seq[#seq + 1] = node
    end
    return seq, i
end

parse_alternation = function(p, i)
    local alts = {}
    local seq
    seq, i = parse_sequence(p, i)
    alts[1] = seq
    while p:sub(i, i) == "|" do
        seq, i = parse_sequence(p, i + 1)
        alts[#alts + 1] = seq
    end
    return alts, i
end

-- ------------------------------------------------------------------ match

local match_seq

local function class_has(node, c)
    local hit = false
    for _, item in ipairs(node.items) do
        if item.space then
            if SPACE[c] then hit = true break end
        elseif c >= item.lo and c <= item.hi then
            hit = true
            break
        end
    end
    if node.neg then return not hit end
    return hit
end

--- Whether the single-character node takes the character at i.
local function one(node, s, i)
    if i > #s then return false end
    local c = s:sub(i, i)
    local t = node.t
    if t == "lit" then return c == node.c end
    if t == "any" then return c ~= "\n" end
    if t == "space" then return SPACE[c] == true end
    if t == "digit" then return is_digit(c) end
    if t == "class" then return class_has(node, c) end
    return false
end

--- Match `node` at i, then call k with the index after it. Backtracks by
--- trying the alternatives k rejects.
local function match_node(node, s, i, k)
    local t = node.t
    if t == "bol" then
        return i == 1 and k(i)
    elseif t == "eol" then
        if i == #s + 1 then return k(i) end
        if i == #s and s:sub(i, i) == "\n" then return k(i) end
        return false
    elseif t == "group" then
        for _, alt in ipairs(node.alts) do
            if match_seq(alt, 1, s, i, k) then return true end
        end
        return false
    elseif t == "rep" then
        local inner = node.node
        -- Greedy: as many as will go, then give them back one at a time.
        local function try(count, at)
            if count < node.max then
                local went = match_node(inner, s, at, function(after)
                    -- An empty match would loop for ever.
                    if after == at then return false end
                    return try(count + 1, after)
                end)
                if went then return true end
            end
            return count >= node.min and k(at)
        end
        return try(0, i)
    else
        return one(node, s, i) and k(i + 1)
    end
end

match_seq = function(seq, n, s, i, k)
    if n > #seq then return k(i) end
    return match_node(seq[n], s, i, function(after)
        return match_seq(seq, n + 1, s, after, k)
    end)
end

-- ------------------------------------------------------------------ api

--- Compile a pattern. Errors on anything outside the supported subset.
function M.compile(pattern)
    local alts, i = parse_alternation(pattern, 1)
    if i <= #pattern then error("regex: unbalanced ) in " .. pattern) end
    return { t = "group", alts = alts, source = pattern }
end

--- Whether the compiled pattern matches anywhere in s, as .NET's IsMatch.
function M.test(re, s)
    local done = function() return true end
    for start = 1, #s + 1 do
        if match_node(re, s, start, done) then return true end
    end
    return false
end

return M
