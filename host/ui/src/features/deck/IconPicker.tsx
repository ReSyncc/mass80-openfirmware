import { useCallback, useEffect, useId, useRef, useState } from "react";
import { Icon } from "../../components/Icon";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { Dialog } from "./Dialog";
import { MiniTile } from "./Tile";
import { S } from "./strings";
import type { IconInfo, IconSearchResult } from "./types";
import styles from "./Pickers.module.css";

export const SEARCH_DEBOUNCE_MS = 150;
export const ROW_LIMIT = 15;
export const SUGGESTED_LIMIT = 7;
export const DIALOG_LIMIT = 200;
const PER_ROW = 8;
const IMAGE_EXT = /\.(png|jpe?g|svg)$/i;

interface Props {
  /** The button's current `icon_src`. */
  current: string | null;
  hue: number;
  onPick: (src: string) => void;
  error?: string;
}

const asSrc = (i: IconInfo) => `lib:${i.id}`;

/** A file path from a dropped file: only hosts that give the file an absolute path (`path`) can use it. */
const droppedPath = (f: File): string | null => {
  const p = (f as File & { path?: unknown }).path;
  return typeof p === "string" && p ? p : null;
};

/** Search + results row + Show all (design/components/desktop/icon-picker.md). */
export function IconPicker({ current, hue, onPick, error }: Props) {
  const { client } = useService();
  const [q, setQ] = useState("");
  const [total, setTotal] = useState<number | null>(null);
  const [suggested, setSuggested] = useState<IconInfo[]>([]);
  const [found, setFound] = useState<IconSearchResult | null>(null);
  const [hint, setHint] = useState<string | null>(null);
  const [drag, setDrag] = useState(false);
  const [all, setAll] = useState(false);
  const [focus, setFocus] = useState(0);
  const [announce, setAnnounce] = useState("");
  const seq = useRef(0);
  const field = useRef<HTMLInputElement>(null);
  const opts = useRef<(HTMLDivElement | null)[]>([]);
  const listId = useId();

  // The answer to an empty query: the placeholder's count and the suggestions.
  useEffect(() => {
    let live = true;
    client
      .deckIconsSearch("", SUGGESTED_LIMIT)
      .then((r) => {
        if (!live) return;
        setTotal(r.total);
        setSuggested(r.icons);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [client]);

  // Typing searches after 150 ms without a key; results stay until the new ones arrive.
  useEffect(() => {
    const query = q.trim();
    if (!query) {
      setFound(null);
      return;
    }
    const mine = ++seq.current;
    const t = setTimeout(() => {
      client
        .deckIconsSearch(query, ROW_LIMIT)
        .then((r) => {
          if (mine !== seq.current) return;
          setFound(r);
          setFocus(0);
          setAnnounce(S.iconCount(r.icons.length));
        })
        .catch(() => undefined);
    }, SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(t);
  }, [q, client]);

  const chooseImagePath = useCallback(
    (path: string) => {
      if (!IMAGE_EXT.test(path)) {
        setHint(S.imageWrongType);
        return;
      }
      setHint(null);
      onPick(path);
    },
    [onPick],
  );

  // Row contents.
  const query = q.trim();
  const currentTile = current ? [{ src: current, name: current.startsWith("lib:") ? current.slice(4).split("/").pop()!.replace(/-/g, " ") : S.imageIcon }] : [];
  const tiles: { src: string; name: string }[] = query
    ? (found?.icons ?? []).map((i) => ({ src: asSrc(i), name: i.name }))
    : [
        ...currentTile,
        ...suggested.map((i) => ({ src: asSrc(i), name: i.name })).filter((t) => t.src !== current).slice(0, 6),
      ];
  const noResults = !!query && found !== null && found.icons.length === 0;
  const focusAt = (n: number) => {
    const i = Math.max(0, Math.min(tiles.length - 1, n));
    setFocus(i);
    opts.current[i]?.focus();
  };
  const onOptKey = (e: React.KeyboardEvent, i: number) => {
    const k = e.key;
    if (k === "ArrowRight") focusAt(i + 1);
    else if (k === "ArrowLeft") focusAt(i - 1);
    else if (k === "ArrowDown") focusAt(i + PER_ROW);
    else if (k === "ArrowUp") focusAt(i - PER_ROW);
    else if (k === "Home") focusAt(0);
    else if (k === "End") focusAt(tiles.length - 1);
    else if (k === "Enter" || k === " ") onPick(tiles[i]!.src);
    else return;
    e.preventDefault();
  };

  return (
    <div className={styles.picker}>
      <div className={styles.searchWrap}>
        <span className={styles.searchGlyph}><Icon name="search" size={16} /></span>
        <input
          ref={field}
          type="search"
          className={`input ${styles.searchInput} ${drag ? styles.dragOver : ""} ${hint || error ? styles.refused : ""}`}
          aria-label={S.icon}
          placeholder={drag ? S.dropImage : S.searchIcons(total)}
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown" && tiles.length) {
              e.preventDefault();
              focusAt(focus);
            }
          }}
          onDragOver={(e) => {
            if (e.dataTransfer?.types?.includes("Files")) {
              e.preventDefault();
              setDrag(true);
            }
          }}
          onDragLeave={() => setDrag(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDrag(false);
            const f = e.dataTransfer?.files?.[0];
            if (!f) return;
            const p = droppedPath(f);
            if (p) chooseImagePath(p);
            else setHint(S.imageUnreadable);
          }}
        />
      </div>

      {noResults ? (
        <p className={styles.none}>{S.noIcons(query)}</p>
      ) : (
        <div className={styles.results}>
          <div id={listId} role="listbox" aria-label="Icons" className={styles.tiles}>
            {tiles.map((t, i) => {
              const selected = t.src === current;
              return (
                <div
                  key={t.src}
                  ref={(el) => {
                    opts.current[i] = el;
                  }}
                  role="option"
                  aria-selected={selected}
                  aria-label={t.name}
                  title={t.name}
                  tabIndex={i === Math.min(focus, tiles.length - 1) ? 0 : -1}
                  className={`${styles.opt} ${selected ? styles.optOn : ""}`}
                  onClick={() => onPick(t.src)}
                  onFocus={() => setFocus(i)}
                  onKeyDown={(e) => onOptKey(e, i)}
                >
                  <MiniTile button={{ hue }} src={t.src} />
                </div>
              );
            })}
          </div>
          <button type="button" className={styles.showAll} aria-label={S.showAllLabel} onClick={() => setAll(true)}>
            {S.showAll}
          </button>
        </div>
      )}
      <span className={styles.sr} role="status" aria-live="polite">{announce}</span>
      {hint || error ? <p className="error-text" role="alert">{hint ?? error}</p> : null}

      {all ? (
        <ShowAll
          initial={q}
          current={current}
          hue={hue}
          onClose={() => setAll(false)}
          onPick={(src) => {
            setAll(false);
            if (src.startsWith("lib:")) onPick(src);
            else chooseImagePath(src);
          }}
        />
      ) : null}
    </div>
  );
}

function ShowAll({ initial, current, hue, onPick, onClose }: { initial: string; current: string | null; hue: number; onPick: (src: string) => void; onClose: () => void }) {
  const { client } = useService();
  const [q, setQ] = useState(initial);
  const [r, setR] = useState<IconSearchResult | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const seq = useRef(0);

  useEffect(() => {
    const mine = ++seq.current;
    const t = setTimeout(
      () => {
        client
          .deckIconsSearch(q.trim(), DIALOG_LIMIT)
          .then((x) => mine === seq.current && setR(x))
          .catch((e: unknown) => mine === seq.current && setErr(describeError(e)));
      },
      r === null ? 0 : SEARCH_DEBOUNCE_MS,
    );
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the first answer needs no debounce
  }, [q, client]);

  return (
    <Dialog title={S.allIcons} onClose={onClose}>
      <div className={styles.searchWrap}>
        <span className={styles.searchGlyph}><Icon name="search" size={16} /></span>
        <input
          type="search"
          className={`input ${styles.searchInput}`}
          aria-label={S.icon}
          placeholder={S.searchIcons(r?.total ?? null)}
          value={q}
          onChange={(e) => setQ(e.target.value)}
        />
      </div>
      <div role="listbox" aria-label="All icons" className={styles.allGrid}>
        {(r?.icons ?? []).map((i) => (
          <div
            key={i.id}
            role="option"
            aria-selected={asSrc(i) === current}
            aria-label={i.name}
            title={i.name}
            tabIndex={0}
            className={`${styles.opt} ${asSrc(i) === current ? styles.optOn : ""}`}
            onClick={() => onPick(asSrc(i))}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                onPick(asSrc(i));
              }
            }}
          >
            <MiniTile button={{ hue }} src={asSrc(i)} />
          </div>
        ))}
      </div>
      {r && r.matches === 0 ? <p className={styles.none}>{S.noIcons(q.trim())}</p> : null}
      {r && r.matches > DIALOG_LIMIT ? <p className="hint">{S.showing(r.icons.length, r.matches)}</p> : null}
      {err ? <p className="error-text" role="alert">{err}</p> : null}
      <div className={styles.dialogFoot}>
        <button
          type="button"
          className="btn small"
          onClick={() => {
            void client.pickFile().then((p) => p && onPick(p));
          }}
        >
          {S.chooseImage}
        </button>
      </div>
    </Dialog>
  );
}
