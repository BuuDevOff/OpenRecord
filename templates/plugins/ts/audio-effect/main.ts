// An audio effect: every sample at half its level (-6 dB). A block lasts 10 ms
// and is changed in place.
import { definePlugin } from "openrecord";

const GAIN = 0.5;

export default definePlugin({
  audio(host, block) {
    const { samples } = block;
    for (let at = 0; at < samples.length; at += 1) {
      samples[at] *= GAIN;
    }
  },
});
