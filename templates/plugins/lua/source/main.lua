-- A source: a white bar that crosses a black picture. Open Record asks for the
-- picture of a given time, so nothing is drawn while nobody looks at it.
local WIDTH, HEIGHT = 64, 36
local BAR = 4
local PIXELS_PER_SECOND = 60

-- Red, green, blue and alpha of a pixel.
local BLACK = string.char(0, 0, 0, 255)
local WHITE = string.char(255, 255, 255, 255)

---@type openrecord.Plugin
return {
  draw = function(host, ask)
    local left = ask.time_us * PIXELS_PER_SECOND // 1000000 % WIDTH
    local right = math.min(left + BAR, WIDTH)
    local row = BLACK:rep(left) .. WHITE:rep(right - left) .. BLACK:rep(WIDTH - right)
    return { width = WIDTH, height = HEIGHT, rgba = row:rep(HEIGHT) }
  end,
}
