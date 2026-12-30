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
  delete ArrayBuffer.prototype.transfer;
  delete ArrayBuffer.prototype.transferToFixedLength;
  globalThis.console = Object.freeze({ log, info: log, warn: log, error: log, debug: log });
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
    colorMatrix: (picture, matrix) => raw.colorMatrix(picture.rgba, Array.from(matrix)),
  });
}
