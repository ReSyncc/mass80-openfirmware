import { useCallback, useEffect, useId, useRef, useState, type ComponentType } from "react";
import { Icon } from "../../components/Icon";
import { Panel, SettingRow } from "../../components/Panel";
import { Switch } from "../../components/Switch";
import { Tooltip } from "../../components/Tooltip";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import type { SoundSwitch } from "./client";
import type { PanelProps } from "../feature";
import { saveFailure } from "../home/logic";
import {
  DESCRIPTION,
  LEVEL_CAPTION,
  LOADING_MS,
  ONLY_TIP,
  SHOW_CAPTION,
  capabilityValue,
  homeSwitches,
  isSound,
} from "./logic";
import type { SoundState } from "./types";
import styles from "./Sound.module.css";

type Switches = { enabled: boolean; level_bar: boolean };

/**
 * The "Sound" panel on the Appearance page: the `appearance` slot, order 400 (docs/contracts/sound/README.md "The app
 * (sound-ui)", design/screens/desktop/appearance.md, which this follows where the contract differs). Two switches (the
 * Home settings `[home] sound` and `[home] sound_level`, through `home.set`) and the "This computer" row (`sound.get`
 * `capability`). `sound` and `home` notifications keep it current. The page's scope view does not matter: the panel is
 * always this computer's.
 */
export const SoundPanel: ComponentType<PanelProps> = ({ computer }) => {
  const { client, connection } = useService();
  const toast = useToast();
  const uid = useId();

  const [sound, setSound] = useState<SoundState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  const [name, setName] = useState<string | null>(null);
  /** What the switches show: the stored values, or the requested ones while a `home.set` is in flight. */
  const [shown, setShown] = useState<Switches | null>(null);

  const alive = useRef(true);
  const stored = useRef<Switches | null>(null);
  const inflight = useRef(0);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const pushed = useRef(false);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const adoptSwitches = useCallback((s: Switches) => {
    stored.current = s;
    if (inflight.current === 0) setShown(s);
  }, []);

  const adopt = useCallback(
    (s: SoundState) => {
      setSound(s);
      adoptSwitches({ enabled: s.enabled, level_bar: s.level_bar });
    },
    [adoptSwitches],
  );

  const load = useCallback(async () => {
    setLoadError(null);
    pushed.current = false;
    try {
      const s = await client.soundGet();
      // A notification that arrived first is newer than this answer.
      if (alive.current && !pushed.current) adopt(s);
    } catch (e) {
      if (alive.current) setLoadError(describeError(e));
    }
  }, [client, adopt]);

  useEffect(() => {
    if (connection === "up") void load();
  }, [load, connection]);

  // The computer's name when the page did not give it.
  useEffect(() => {
    if (computer !== null || connection !== "up") return;
    let live = true;
    client.soundComputerName().then((n) => live && setName(n));
    return () => {
      live = false;
    };
  }, [client, computer, connection]);

  useNotification<unknown>("sound", (p) => {
    if (!isSound(p)) return;
    pushed.current = true;
    adopt(p);
  });

  // The switches are Home settings: a `home` notification carries them too.
  useNotification<unknown>("home", (p) => {
    const sw = homeSwitches(p);
    if (!sw || !stored.current) return;
    adoptSwitches({ enabled: sw.sound ?? stored.current.enabled, level_bar: sw.sound_level ?? stored.current.level_bar });
  });

  // "Loading…" after 300 ms, while nothing is loaded yet or the source's level is still `unknown`.
  const waiting = !loadError && (sound === null || sound.capability.level === "unknown");
  useEffect(() => {
    if (!waiting) return setSlow(false);
    const t = setTimeout(() => setSlow(true), LOADING_MS);
    return () => clearTimeout(t);
  }, [waiting]);

  // home.set: each change sends what changed; a refusal puts the switches back to the stored values.
  const send = (params: SoundSwitch, next: Switches) => {
    setShown(next);
    inflight.current += 1;
    chain.current = chain.current.then(async () => {
      try {
        const h = await client.soundSetSwitch(params);
        const done = {
          enabled: typeof h.sound === "boolean" ? h.sound : next.enabled,
          level_bar: typeof h.sound_level === "boolean" ? h.sound_level : next.level_bar,
        };
        stored.current = done;
        if (alive.current && inflight.current === 1) setShown(done);
      } catch (e) {
        if (!alive.current) return;
        toast.error(saveFailure(e));
        if (inflight.current === 1 && stored.current) setShown(stored.current);
      } finally {
        inflight.current -= 1;
      }
    });
  };

  const who = computer ?? name;
  const head = (
    <Tooltip text={ONLY_TIP}>
      <span className={styles.fixed} tabIndex={0}>
        <Icon name="monitor" size={16} />
        <span>{`${who ?? "This computer"} only`}</span>
      </span>
    </Tooltip>
  );

  let body;
  if (loadError) {
    body = (
      <div className={styles.retry} role="alert">
        <p>Could not load: {loadError}</p>
        <button type="button" className="btn small" onClick={() => void load()}>
          Retry
        </button>
      </div>
    );
  } else if (sound === null || shown === null) {
    body = slow ? <p className={styles.loading}>Loading…</p> : null;
  } else {
    const value = capabilityValue(sound.capability);
    const off = value?.off === true;
    const levelOff = off || !shown.enabled;
    body = (
      <>
        <SettingRow
          label="Show sound controls on Home"
          labelId={`${uid}-show`}
          caption={SHOW_CAPTION}
          captionId={`${uid}-show-cap`}
          disabled={off}
          as="label"
        >
          <Switch
            checked={shown.enabled}
            disabled={off}
            onChange={(enabled) => send({ sound: enabled }, { ...shown, enabled })}
            aria-labelledby={`${uid}-show`}
            aria-describedby={`${uid}-show-cap`}
          />
        </SettingRow>
        <SettingRow
          label="Show the level when volume changes"
          labelId={`${uid}-level`}
          caption={LEVEL_CAPTION}
          captionId={`${uid}-level-cap`}
          disabled={levelOff}
          as="label"
        >
          <Switch
            checked={shown.level_bar}
            disabled={levelOff}
            onChange={(level_bar) => send({ sound_level: level_bar }, { ...shown, level_bar })}
            aria-labelledby={`${uid}-level`}
            aria-describedby={`${uid}-level-cap`}
          />
        </SettingRow>
        <SettingRow
          label="This computer"
          labelId={`${uid}-computer`}
          caption={value?.caption ?? undefined}
          captionId={`${uid}-computer-cap`}
        >
          {value ? (
            <span className={styles.capability}>
              <span className={styles.glyphs} aria-hidden="true">
                {value.glyphs.map((g) => (
                  <span key={g} data-glyph={g}>
                    <Icon name={g} size={16} />
                  </span>
                ))}
              </span>
              <span className={styles.words}>{value.text}</span>
            </span>
          ) : slow ? (
            <span className={styles.loading}>Loading…</span>
          ) : null}
        </SettingRow>
      </>
    );
  }

  return (
    <Panel title="Sound" id="appearance-sound" right={head} description={DESCRIPTION}>
      {body}
    </Panel>
  );
};
