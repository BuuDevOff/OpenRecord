// A widget: a text that Open Record draws, changed about once a second.
import { definePlugin } from "openrecord";

let ticks = 0;

export default definePlugin({
  tick() {
    ticks += 1;
  },

  draw() {
    return `Ticks: ${ticks}`;
  },
});
