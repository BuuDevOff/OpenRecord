-- A video filter: the picture of a source in shades of gray, changed in place.
-- Open Record does the work on every pixel: a loop over them is slow in a
-- script.

-- For each of red, green and blue: how much of the three makes it, and what is
-- added.
local MATRIX = {
  0.2126, 0.7152, 0.0722, 0,
  0.2126, 0.7152, 0.0722, 0,
  0.2126, 0.7152, 0.0722, 0,
}

---@type openrecord.Plugin
return {
  filter = function(host, picture)
    host.color_matrix(picture, MATRIX)
  end,
}
