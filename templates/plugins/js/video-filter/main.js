// A video filter: the picture of a source in shades of gray, changed in place.
// Open Record does the work on every pixel: a loop over them is slow in a
// script.
import { definePlugin } from "openrecord";

// How much of red, green and blue makes each of the three, and what is added.
const GRAY = [0.2126, 0.7152, 0.0722, 0];
const MATRIX = [...GRAY, ...GRAY, ...GRAY];

export default definePlugin({
  filter(host, picture) {
    host.colorMatrix(picture, MATRIX);
  },
});
