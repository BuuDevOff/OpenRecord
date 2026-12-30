-- Shuts what the base library leaves open to files and to bytecode, which
-- Lua runs without checking it. `raw_load` stays out of reach.
local raw_load = load
local select, type, error = select, type, error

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

os = { time = os.time, clock = os.clock, date = os.date, difftime = os.difftime }
