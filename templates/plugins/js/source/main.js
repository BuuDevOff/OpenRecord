// A source: a white bar that crosses a black picture. Open Record asks for the
// picture of a given time, so nothing is drawn while nobody looks at it.
import { definePlugin } from "openrecord";

const WIDTH = 64;
const HEIGHT = 36;
const BAR = 4;
const PIXELS_PER_SECOND = 60;

export default definePlugin({
  draw(host, ask) {
    const left = Math.floor((ask.timeUs * PIXELS_PER_SECOND) / 1_000_000) % WIDTH;
    // Red, green, blue and alpha for each pixel, rows from the top.
    const rgba = new Uint8Array(WIDTH * HEIGHT * 4);
    for (let y = 0; y < HEIGHT; y += 1) {
      for (let x = 0; x < WIDTH; x += 1) {
        const at = (y * WIDTH + x) * 4;
        const level = x >= left && x < left + BAR ? 255 : 0;
        rgba.fill(level, at, at + 3);
        rgba[at + 3] = 255;
      }
    }
    return { width: WIDTH, height: HEIGHT, rgba };
  },
});
