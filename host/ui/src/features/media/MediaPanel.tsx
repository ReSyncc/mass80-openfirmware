import { useCallback, useEffect, useRef, useState, type ComponentType } from "react";
import { Icon } from "../../components/Icon";
import { Panel } from "../../components/Panel";
import { Tooltip } from "../../components/Tooltip";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import type { PanelProps } from "../feature";
import { capabilityLine, commandFailure, commandOn, coverHash, labelOf, rowText, showsRow } from "./logic";
import type { Media, MediaCmd } from "./types";
import styles from "./Media.module.css";

/** "Loading…" shows only after this long (appearance.md "States"). */
export const LOADING_MS = 300;
/** The cover is asked at 84 and shown at 42 (2x). */
export const COVER_SIZE = 84;

const COMMANDS: { cmd: MediaCmd; glyph: (playing: boolean | null) => string }[] = [
  { cmd: "previous", glyph: () => "prev" },
  { cmd: "play_pause", glyph: (playing) => (playing === true ? "pause" : "play") },
  { cmd: "next", glyph: () => "next" },
];

const isMedia = (v: unknown): v is Media =>
  !!v && typeof v === "object" && typeof (v as Media).enabled === "boolean" && !!(v as Media).capability && typeof (v as Media).capability === "object";

/**
 * The "Media" panel on the Appearance page: the `appearance` slot, order 300 (docs/contracts/media/README.md "The app
 * (media-ui)", design/screens/desktop/appearance.md). The capability line, the now-playing row with Previous, Play or
 * Pause and Next (a test of the controls without the keyboard) and the privacy note. `media` notifications keep it
 * current. The page's scope view does not matter: the panel is always this computer's.
 */
export const MediaPanel: ComponentType<PanelProps> = ({ computer }) => {
  const { client, connection } = useService();
  const toast = useToast();
  const [media, setMedia] = useState<Media | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  /** The cover's data URL, with the hash it was made for. */
  const [cover, setCover] = useState<{ hash: string; url: string } | null>(null);
  const alive = useRef(true);
  const pushed = useRef(false);

  const load = useCallback(async () => {
    setLoadError(null);
    pushed.current = false;
    try {
      const m = await client.mediaGet();
      if (!alive.current) return;
      // A notification that arrived first is newer than this answer.
      if (!pushed.current) setMedia(m);
    } catch (e) {
      if (alive.current) setLoadError(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    alive.current = true;
    if (connection === "up") void load();
    return () => {
      alive.current = false;
    };
  }, [load, connection]);

  // "Loading…" after 300 ms, while nothing is loaded yet or the source's level is still `unknown`.
  const waiting = !loadError && (media === null || (media.enabled && media.capability.level === "unknown"));
  useEffect(() => {
    if (!waiting) return setSlow(false);
    const t = setTimeout(() => setSlow(true), LOADING_MS);
    return () => clearTimeout(t);
  }, [waiting]);

  useNotification<unknown>("media", (p) => {
    if (!isMedia(p)) return;
    pushed.current = true;
    setMedia(p);
  });

  // The cover follows the hash of the processed file: one request per track, none without artwork.
  const hash = media ? coverHash(media) : null;
  useEffect(() => {
    if (!hash) return;
    let live = true;
    client
      .mediaArtwork("cover", COVER_SIZE)
      .then((r) => {
        if (live) setCover({ hash, url: `data:image/png;base64,${r.png_base64}` });
      })
      .catch(() => {
        if (live) setCover(null);
      });
    return () => {
      live = false;
    };
  }, [client, hash]);

  const press = async (cmd: MediaCmd) => {
    const label = labelOf(cmd, media?.now?.playing ?? null);
    try {
      await client.mediaCommand(cmd);
    } catch (e) {
      if (alive.current) toast.error(commandFailure(label, e));
    }
  };

  const head = (
    <Tooltip text="Home screen settings are always per computer.">
      <span className={styles.fixed} tabIndex={0}>
        <Icon name="monitor" size={16} />
        <span>{`${computer ?? "This computer"} only`}</span>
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
  } else if (media === null) {
    body = slow ? <p className={styles.loading}>Loading…</p> : null;
  } else {
    const line = capabilityLine(media);
    const text = rowText(media);
    const playing = media.now?.playing ?? null;
    body = (
      <>
        <p className={styles.capability}>
          {line.pill ? <span className={`badge ${line.pill.tone}`}>{line.pill.label}</span> : null}
          {line.pill || slow ? <span className={styles.sentence}>{line.sentence}</span> : null}
        </p>
        {showsRow(media) ? (
          <div className={styles.nowBlock}>
            <div className={styles.row}>
              {cover && cover.hash === hash && hash ? (
                <img className={styles.cover} src={cover.url} alt="" draggable={false} />
              ) : (
                <span className={styles.placeholder} aria-hidden="true">
                  <Icon name="note" size={20} />
                </span>
              )}
              <span className={styles.lines}>
                {text.title === null ? (
                  <span className={`${styles.title} ${styles.none}`}>Nothing is playing</span>
                ) : (
                  <span className={styles.title}>{text.title}</span>
                )}
                {text.artist ? <span className={styles.artist}>{text.artist}</span> : null}
              </span>
              <span className={styles.transport} role="group" aria-label="Playback">
                {COMMANDS.map(({ cmd, glyph }) => {
                  const label = labelOf(cmd, playing);
                  const on = commandOn(media, cmd);
                  const button = (
                    <button type="button" className="btn" aria-label={label} disabled={!on} onClick={() => void press(cmd)}>
                      <Icon name={glyph(playing)} size={16} />
                    </button>
                  );
                  return on ? (
                    <Tooltip key={cmd} text={label}>
                      {button}
                    </Tooltip>
                  ) : (
                    <span key={cmd}>{button}</span>
                  );
                })}
              </span>
            </div>
            <p className={styles.caption}>These buttons test the controls without the keyboard.</p>
          </div>
        ) : null}
      </>
    );
  }

  return (
    <Panel title="Media" id="appearance-media" right={head}>
      {body}
      <p className={styles.privacy}>
        <Icon name="shield" size={16} />
        Track titles and covers go only to the keyboard, over USB.
      </p>
    </Panel>
  );
};
