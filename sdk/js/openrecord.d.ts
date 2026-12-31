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
    /** What the user can ask for, by a shortcut of theirs or a button. Needs `hotkeys` and host API 0.1.4. */
    actions?: Action[];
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
    /** What the computer plays, when it changed. Needs `media-session` and host API 0.1.4. */
    nowPlaying?(host: Host, now: NowPlaying): void | Promise<void>;
    /** The user asked for one of `actions`, by its `id`. Needs `hotkeys`. */
    action?(host: Host, id: string): void | Promise<void>;
    /** The scenes, first and when they changed. Needs `read-scenes` and host API 0.1.4. */
    scenes?(host: Host, scenes: Scenes): void | Promise<void>;
    /** A stream starts. Needs `stream-output`. */
    streamStart?(host: Host, stream: Stream): void | Promise<void>;
    /** One encoded packet of the stream. */
    packet?(host: Host, packet: Packet): void | Promise<void>;
    /** The stream ended. */
    streamEnd?(host: Host): void | Promise<void>;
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
    | "read-scenes"
    | "media-session"
    | "hotkeys";

  /** A text, in English, or one for each language, English at least. */
  export type Label = string | { en: string; [language: string]: string };

  /** Something the user can set. Its value reaches `draw` as a text. */
  export type Setting =
    | { type: "choice"; key: string; label: Label; options: { value: string; label: Label }[]; default: string }
    | { type: "toggle"; key: string; label: Label; default: boolean }
    | { type: "picture"; key: string; label: Label };

  /** Something the user can ask for. No shortcut is given by default. */
  export type Action = { id: string; label: Label };

  /** What the computer plays. */
  export interface NowPlaying {
    /** Left out when nothing plays. */
    playing?: Playing;
    /** The picture of the album, PNG or JPEG, once for each piece: left out when it is the one given last, or when there is none. */
    art?: Uint8Array;
  }

  /** A piece of music, a video. A text that is not known is empty. */
  export interface Playing {
    player: string;
    title: string;
    artist: string;
    album: string;
    /** `false` while it is paused. */
    playing: boolean;
    /** Where it was at `atUs`: count on from there while it plays. */
    positionMs: number;
    /** 0 when it is not known. */
    durationMs: number;
    /** On the clock of `DrawAsk.timeUs`; 0 before the first `draw`. */
    atUs: number;
  }

  /** The scenes, by name. */
  export interface Scenes {
    /** The one on air, if there is one. */
    active?: string;
    /** All of them, in order. */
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
