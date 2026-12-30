-- A widget: a text that Open Record draws, changed about once a second.
local ticks = 0

return {
  tick = function()
    ticks = ticks + 1
  end,

  draw = function()
    return "Ticks: " .. ticks
  end,
}
