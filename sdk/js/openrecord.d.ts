/**
 * What Open Record offers to a plugin that is a JavaScript file, for editors
 * and for TypeScript. Host API 0.1.4.
 *
 * Put this file in your project. Nothing is installed: Open Record gives the
 * module "openrecord" when it runs the script.
 *
 * A script has the language alone: no timer, network, file, process or
 * browser object. `Date` is there.
 */
declare module "openrecord" {
  /** Return `plugin` as it is: only editors and TypeScript need it. */
  export function definePlugin(plugin: Plugin): Plugin;

  /**
   * A plugin: the default export of its entry. Every function is optional,
   * and called one at a time. One call lasts at most 1 second. A function may
   * be `async`, but there is nothing to wait for in a script.
   */
  export interface Plugin {
    /** What the user can set on each source that shows the plugin. Needs `video-source`. */
    settings?: Setting[];
    /** Called once, first. */
    start?(host: Host): void | Promise<void>;
    /** Called about once a second. */
    tick?(host: Host): void | Promise<void>;
    /** Draw a picture. Needs `video-source`. */
    draw?(host: Host, ask: DrawAsk): Drawn | Promise<Drawn>;
    /** No source shows this picture any more. */
    pictureEnd?(host: Host, picture: number): void | Promise<void>;
    /** Change the samples of `block` in place. Needs `audio-effect`. */
    audio?(host: Host, block: AudioBlock): void | Promise<void>;
    /** This place of the mixer is gone: forget what you kept of it. */
    audioEnd?(host: Host, instance: number): void | Promise<void>;
    /** Make the next sound; nothing is silence. Needs `audio-source`. */
    sound?(host: Host, ask: SoundAsk): Sound | undefined | null | void | Promise<Sound | undefined | null | void>;
    /** Change the pixels of `picture` in place. Needs `video-filter`. */
    filter?(host: Host, picture: FilterPicture): void | Promise<void>;
    /** This source is not filtered any more: forget what you kept of it. */
    filterEnd?(host: Host, instance: number): void | Promise<void>;
    /** How many people watch, when it changed. Needs `read-viewers`. */
    viewers?(host: Host, platforms: Audience[]): void | Promise<void>;
    /** What was heard of a sound asked for with `host.listen`. Not called while it is silent, but once as it falls silent. Needs `audio-analysis`. */
    spectrum?(host: Host, heard: Spectrum): void | Promise<void>;
    /** A stream starts. Needs `stream-output`. */
    streamStart?(host: Host, stream: Stream): void | Promise<void>;
    /** One encoded packet of the stream. */
    packet?(host: Host, packet: Packet): void | Promise<void>;
    /** The stream ended. */
    streamEnd?(host: Host): void | Promise<void>;
    /** What the computer plays, when it changed. Needs `media-session`. */
    nowPlaying?(host: Host, now: NowPlaying): void | Promise<void>;
    /** What the user did, of what was asked for with `host.watchInputs`. Needs `input-events`. */
    inputs?(host: Host, inputs: Inputs): void | Promise<void>;
    /** Nothing is told until it is called again with `false`: let go of every key shown. */
    inputsPaused?(host: Host, paused: boolean): void | Promise<void>;
    /** The user asked for an action offered with `host.offerActions`, by its `id`. Needs `hotkeys`. */
    action?(host: Host, id: string): void | Promise<void>;
    /** The scene on air, first and when it changes. Needs `read-scenes`. */
    scenes?(host: Host, scenes: Scenes): void | Promise<void>;
    /** The last call. `notify` and `store` throw here: Open Record no longer answers. */
    stop?(host: Host): void | Promise<void>;
  }

  /** What a script may ask of Open Record. */
  export interface Host {
    /** The plugin's identifier. */
    readonly pluginId: string;
    /** The plugin's version. */
    readonly version: string;
    /** Show a notification of at most 256 characters, on one line. `false` when it is refused; the log says why. Needs `notify`. */
    notify(text: string): boolean;
    /** Keep a text under a key of `a-z`, `0-9`, `-`, `_` and `.`, for the next runs too. `false` when it is refused. Needs `storage`. */
    store(key: string, value: string): boolean;
    /** What was stored under `key`, or `null`. */
    load(key: string): string | null;
    /** Listen to a sound of the mixer as number `listener`, 0 to 7, or change what is asked of it. `false` when it is refused; the log says why. Needs `audio-analysis`. */
    listen(listener: number, wanted?: Listen): boolean;
    /** Stop listening. */
    stopListening(listener: number): boolean;
    /** Write a log line, as `console.log` does. */
    log(...values: unknown[]): void;
    /** Whether the plugin holds a permission. */
    holds(capability: Capability): boolean;
    /** A text file of the plugin's own package. Throws when it is not there. */
    readText(path: string): string;
    /** A file of the plugin's own package. Throws when it is not there. */
    readBytes(path: string): Uint8Array;
    /** Replace each value of a picture by the one its channel's table gives, much faster than a loop. A table has 256 numbers. */
    recolor(picture: { rgba: Uint8Array }, tables: ColorTables): void;
    /** Mix the colors of a picture, much faster than a loop. 12 numbers: for each of red, green and blue, how much of red, green and blue it takes, and what is added, from 0 to 255. */
    colorMatrix(picture: { rgba: Uint8Array }, matrix: ArrayLike<number>): void;
    /** Be told of these kinds of inputs, and of no other. None stops it. Needs `input-events`. */
    watchInputs(wanted: { keyboard?: boolean; mouse?: boolean; gamepads?: boolean }): boolean;
    /** Let the user give each action a shortcut: at most 16. `false` when it is refused; the log says why. Needs `hotkeys`. */
    offerActions(actions: OfferedAction[]): boolean;
  }

  /** The tables of `recolor`: a channel without one stays. */
  export interface ColorTables {
    red?: ArrayLike<number>;
    green?: ArrayLike<number>;
    blue?: ArrayLike<number>;
    alpha?: ArrayLike<number>;
  }

  /** A permission, as in `plugin.json`. */
  export type Capability =
    | "notify"
    | "storage"
    | "video-source"
    | "audio-source"
    | "audio-effect"
    | "video-filter"
    | "stream-output"
    | "read-viewers"
    | "audio-analysis"
    | "media-session"
    | "input-events"
    | "hotkeys"
    | "read-scenes";

  /** A text, in English, or one for each language, English at least. */
  export type Label = string | { en: string; [language: string]: string };

  /**
   * Something the user can set. Its value reaches `draw` as a text. The kinds
   * after `picture` need `"host_api": "0.1.4"` in `plugin.json`: a source then
   * keeps its picture number while its settings change.
   */
  export type Setting =
    | { type: "choice"; key: string; label: Label; options: { value: string; label: Label }[]; default: string }
    | { type: "toggle"; key: string; label: Label; default: boolean }
    | { type: "picture"; key: string; label: Label }
    /** A slider. Its value is in decimal, such as `"12.5"`: `Number(...)` reads it. */
    | { type: "number"; key: string; label: Label; min: number; max: number; step: number; default: number; onlyWhen?: OnlyWhen }
    /** A color, `"#rrggbbaa"`. */
    | { type: "color"; key: string; label: Label; default: string; onlyWhen?: OnlyWhen }
    /** A text on one line, of at most `maxChars` characters, 1,024 at most. */
    | { type: "text"; key: string; label: Label; default: string; maxChars: number; onlyWhen?: OnlyWhen }
    /** A file whose name has one of these ends, in lower case, without the point. Its value is a path in the plugin's data folder, or empty. A script reads no file: this one is for programs. */
    | { type: "file"; key: string; label: Label; extensions: string[]; onlyWhen?: OnlyWhen }
    /** A sound of the mixer, for `host.listen`; empty for the whole mix. Needs `audio-analysis`. */
    | { type: "sound"; key: string; label: Label };

  /** Show a setting only while another one, before it in the list, has a value: `["key", "value"]`. */
  export type OnlyWhen = [key: string, value: string];

  /** Something the user can ask of the plugin, by a shortcut of their choice. */
  export interface OfferedAction {
    /** What `action` is given: `a-z`, `0-9`, `-` and `_`. */
    id: string;
    label: Label;
  }

  /** What the computer plays. */
  export interface NowPlaying {
    /** Left out when nothing plays. */
    playing?: Playing;
    /** The picture of the album, PNG or JPEG; empty without one, or when it is the one given last. Only there until `nowPlaying` returns. */
    art: Uint8Array;
  }

  /** A text is empty when it is not known. */
  export interface Playing {
    player: string;
    title: string;
    artist: string;
    album: string;
    /** Whether it plays, rather than being paused. */
    playing: boolean;
    /** Where it was at `atUs`, in milliseconds. */
    positionMs: number;
    /** 0 when it is not known. */
    durationMs: number;
    /** When `positionMs` was true, on the clock of `DrawAsk`. */
    atUs: number;
  }

  /** What the user did, in order. */
  export interface Inputs {
    /** When, on the clock of `DrawAsk`. */
    timeUs: number;
    events: Input[];
  }

  export type Input = KeyInput | ButtonInput | MoveInput | WheelInput | PadButtonInput | PadAxisInput;

  /** A key, by its place on the keyboard: `KeyA`, `Digit1`, `ShiftLeft`. */
  export interface KeyInput {
    what: "key";
    code: string;
    down: boolean;
  }

  /** A button of the mouse: 1 left, 2 right, 3 middle, 4 back, 5 forward. */
  export interface ButtonInput {
    what: "button";
    button: number;
    down: boolean;
  }

  /** How far the mouse moved, to the right and down. */
  export interface MoveInput {
    what: "move";
    dx: number;
    dy: number;
  }

  /** The wheel, down, 120 for a step. */
  export interface WheelInput {
    what: "wheel";
    dy: number;
  }

  /** `south`, `east`, `west`, `north`, `l1`, `r1`, `l3`, `r3`, `select`, `start`, `guide`, `up`, `down`, `left` or `right`. */
  export interface PadButtonInput {
    what: "pad-button";
    /** Which gamepad, from 0. */
    pad: number;
    button: string;
    down: boolean;
  }

  /** `lx`, `ly`, `rx`, `ry`, from -32767 to 32767, right and down are more; `l2` and `r2` from 0. */
  export interface PadAxisInput {
    what: "pad-axis";
    /** Which gamepad, from 0. */
    pad: number;
    axis: string;
    value: number;
  }

  /** The scenes of the user, by name. */
  export interface Scenes {
    /** The one on air, when there is one. */
    active?: string;
    names: string[];
  }

  /** The picture to draw. */
  export interface DrawAsk {
    /** Which picture: each set of settings has its own number. 0 has none. */
    picture: number;
    /** The time the picture is for, in microseconds. It only goes forward. */
    timeUs: number;
    /** What the user set, by key: `"true"` or `"false"` for a toggle. */
    settings: Record<string, string>;
  }

  /**
   * A text, drawn by Open Record (at most 1,024 characters); a picture; or
   * nothing, when it did not change. The text is the same in every source.
   * While one is shown, `draw` is called about once a second.
   */
  export type Drawn = string | Picture | undefined | null | void;

  /** A picture of at most 3,840 by 2,160 pixels. */
  export interface Picture {
    width: number;
    height: number;
    /** 4 bytes a pixel: red, green, blue and straight alpha, row after row from the top. */
    rgba: Uint8Array;
  }

  /** A block of sound. Its samples are only there until `audio` returns. */
  export interface AudioBlock {
    /** The place of the mixer: keep what you remember of each apart. */
    instance: number;
    /** Samples per second. */
    sampleRate: number;
    /** Channels, interleaved in `samples`. */
    channels: number;
    /** From -1 to 1 at full scale. Change them in place. */
    samples: Float32Array;
  }

  /** The sound to make. */
  export interface SoundAsk {
    /** Milliseconds of it. */
    ms: number;
  }

  /** Exactly the milliseconds asked for. */
  export interface Sound {
    /** 48,000, or another rate from 8,000 to 192,000. */
    sampleRate: number;
    /** 1 to 8, interleaved in `samples`. */
    channels: number;
    samples: Float32Array;
  }

  /** A picture to filter. Its pixels are only there until `filter` returns. */
  export interface FilterPicture {
    /** The source: keep what you remember of each apart. */
    instance: number;
    /** When it was taken, in microseconds. It only goes forward. */
    timeUs: number;
    width: number;
    height: number;
    /** Laid out as in `Picture`. Change them in place, or put as many in their place. */
    rgba: Uint8Array;
  }

  /** The viewers of one platform. */
  export interface Audience {
    /** `twitch`, `youtube`, `kick` and so on. */
    platform: string;
    state: "live" | "offline" | "unknown";
    /** Only when it is `live`. */
    viewers?: number;
  }

  /** What to listen to. */
  export interface Listen {
    /** The value of a setting of the type `sound`; the whole mix without one. */
    sound?: string;
    /** Bands for each side, 0 to 128, from 20 Hz to 20 kHz; 0 without it. */
    bands?: number;
    /** Points of the wave, 0 to 512; 0 without it. */
    wave?: number;
    /** Times a second at most, 1 to 60; 30 without it. */
    perSecond?: number;
  }

  /** What was heard: numbers from 0 to 65535, never the sound itself. */
  export interface Spectrum {
    /** The number given to `host.listen`. */
    listener: number;
    /** When it was heard, on the clock of `draw`. */
    timeUs: number;
    /** The highest sample of the left and of the right, 65535 for full scale. */
    peak: number[];
    /** The level (RMS) of the left and of the right. */
    rms: number[];
    /** The bands of the left, low to high, then of the right: 0 for -90 dBFS, 65535 for full scale. */
    bands: number[];
    /** The wave, both sides mixed: 32768 is silence. */
    wave: number[];
  }

  /** The tracks of a stream. */
  export interface Stream {
    video: VideoTrack;
    audio: AudioTrack[];
  }

  export interface VideoTrack {
    /** `h264`, `hevc` or `av1`. */
    codec: string;
    width: number;
    height: number;
    /** Pictures a second: `fpsNum / fpsDen`. */
    fpsNum: number;
    fpsDen: number;
    /** `annex-b`, `length-prefixed-4` or `obu`. */
    framing: string;
    /** The codec's configuration record, in hexadecimal. */
    config: string;
  }

  export interface AudioTrack {
    codec: string;
    sampleRate: number;
    channels: number;
    /** The codec's configuration, in hexadecimal. */
    config: string;
  }

  /** One encoded packet. Its data is only there until `packet` returns. */
  export interface Packet {
    /** The audio track it belongs to; left out for the video. */
    audioTrack?: number;
    /** When it is shown, in microseconds of the stream. */
    ptsUs: number;
    /** When it is decoded. */
    dtsUs: number;
    keyframe: boolean;
    data: Uint8Array;
  }
}

/** Writes to the plugin's log. */
declare const console: {
  log(...values: unknown[]): void;
  info(...values: unknown[]): void;
  warn(...values: unknown[]): void;
  error(...values: unknown[]): void;
  debug(...values: unknown[]): void;
};
