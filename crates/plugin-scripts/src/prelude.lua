-- Shuts what the base library leaves open to files and to bytecode, which
-- Lua runs without checking it. `raw_load` stays out of reach.
local raw_load = load
local select, type, error, tostring = select, type, error, tostring
local sub, concat = string.sub, table.concat

dofile, loadfile = nil, nil
string.dump = nil

function load(chunk, name, mode, ...)
  if mode ~= nil and type(mode) ~= "string" then
    error("bad argument #3 to 'load' (string expected)", 2)
  end
  if mode == "b" then
    return nil, "compiled code is not allowed"
  end
  if select("#", ...) == 0 then
    return raw_load(chunk, name, "t")
  end
  return raw_load(chunk, name, "t", (...))
end

-- `print` over `raw_log`. The text is made here, where the memory is counted,
-- and is no longer than what is read of it.
local function printer(raw_log)
  return function(...)
    local words, left = {}, 65536
    for i = 1, select("#", ...) do
      if left <= 0 then break end
      local word = sub(tostring((select(i, ...))), 1, left)
      words[i] = word
      left = left - #word - 1
    end
    raw_log(concat(words, "\t"))
  end
end

os = { time = os.time, clock = os.clock, date = os.date, difftime = os.difftime }

return printer
