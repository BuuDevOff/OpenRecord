(raw) => {
  "use strict";
  const show = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) return `${value.name}: ${value.message}`;
    try {
      return JSON.stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const log = (...values) => raw.log(values.map(show).join(" "));
  const text = (value) => (typeof value === "string" ? value : show(value));
  // Memory handed over is counted and freed by the host: it stays put.
  // Only what is known to leave it there is kept, so that a method a later
  // engine adds is not a way around the limit.
  const kept = ["constructor", "byteLength", "maxByteLength", "resizable", "resize", "detached", "immutable", "slice", Symbol.toStringTag];
  for (const key of Reflect.ownKeys(ArrayBuffer.prototype)) {
    if (!kept.includes(key)) delete ArrayBuffer.prototype[key];
  }
  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log, debug: log });
  const request = (name, asked) => raw.request(name, JSON.stringify(asked));
  return Object.freeze({
    pluginId: raw.pluginId,
    version: raw.version,
    notify: (value) => raw.notify(text(value)),
    store: (key, value) => raw.store(String(key), text(value)),
    load: (key) => raw.load(String(key)),
    log,
    holds: (capability) => raw.holds(String(capability)),
    readText: (path) => raw.readText(String(path)),
    readBytes: (path) => raw.readBytes(String(path)),
    recolor: (picture, { red, green, blue, alpha } = {}) =>
      raw.recolor(picture.rgba, [red, green, blue, alpha].map((table) => (table ? Array.from(table) : null))),
    listen: (listener, { sound = "", bands = 0, wave = 0, perSecond = 30 } = {}) =>
      request("listen", { listener, sound: String(sound), bands, wave, per_second: perSecond }),
    stopListening: (listener) => request("stop-listening", { listener }),
    watchInputs: ({ keyboard = false, mouse = false, gamepads = false } = {}) =>
      request("watch-inputs", { keyboard, mouse, gamepads }),
    offerActions: (actions) => request("offer-actions", { actions }),
    colorMatrix: (picture, matrix) => raw.colorMatrix(picture.rgba, Array.from(matrix)),
  });
}
