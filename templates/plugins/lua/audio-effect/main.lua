-- An audio effect: every sample at half its level (-6 dB). A block lasts 10 ms
-- and is changed in place.
local GAIN = 0.5

---@type openrecord.Plugin
return {
  audio = function(host, block)
    local samples = block.samples
    for at = 1, #samples do
      samples[at] = samples[at] * GAIN
    end
  end,
}
