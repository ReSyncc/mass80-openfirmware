// Wire types of the `home.*` IPC methods (docs/contracts/home/ipc.md, with the sound contract's R2 members).

/** One key a strip may show: `label` as the keyboard shows it, `hue` the hue index 0-8. */
export interface StatKey {
  key: string;
  label: string;
  hue: number;
}

/** One strip: its three values, left to right. */
export interface Widget {
  kind: "stats";
  keys: string[];
}

/** Result of `home.get` and `home.set`, and the params of a `home` notification. */
export interface Home {
  /** The media widget shows on Home and media is read on this computer at all. */
  media: boolean;
  widgets: Widget[];
  /** The sound controls on Home (the Sound panel's switch, not this panel's). */
  sound: boolean;
  /** The keyboard's level bar (the Sound panel's switch). */
  sound_level: boolean;
  /** Every key a strip may show, in the order the app offers them. */
  stat_keys: StatKey[];
}

/** Params of `home.set`: at least one member; the others keep their value. */
export interface HomeSet {
  media?: boolean;
  widgets?: Widget[];
  sound?: boolean;
  sound_level?: boolean;
}
