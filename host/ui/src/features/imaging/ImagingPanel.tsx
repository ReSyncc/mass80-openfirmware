import { useCallback, useEffect, useMemo, useRef, useState, type ComponentType, type KeyboardEvent, type MouseEvent } from "react";
import { Icon } from "../../components/Icon";
import { Panel } from "../../components/Panel";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import type { PanelProps } from "../feature";
import { CropDialog } from "./CropDialog";
import { Menu, MenuItem } from "./Menu";
import { ROTATE_OPTIONS, addFailure, baseName, editTarget, reportsSlot, rotateLabel, scopeView } from "./logic";
import type { Crop, InspectResult, Target, Wallpaper, Wallpapers } from "./types";
import { useThumbs } from "./useThumbs";
import styles from "./Imaging.module.css";

/** "Loading…" shows only after this long (appearance.md "States"). */
export const LOADING_MS = 300;

/** What the service said, without the "Invalid input:" framing. */
const reasonOf = describeError;

interface Picked {
  path: string;
  info: InspectResult;
}

/** Where a thumbnail's context menu opens. */
interface ThumbMenuAt {
  id: string;
  x: number;
  y: number;
}

/**
 * The "Wallpaper" panel on the Appearance page: the `appearance` slot, order 100 (docs/contracts/imaging/README.md,
 * design/screens/desktop/appearance.md). Thumbnails in rotation order (the first is current), the Add image tile and
 * its menu, the crop dialog, the thumbnail menu and the Rotate select. The page's scope view comes in as a prop; the
 * service's `imaging` notifications keep the panel current.
 */
export const ImagingPanel: ComponentType<PanelProps> = ({ view, computer }) => {
  const { client, connection } = useService();
  const toast = useToast();

  /** The slot in effect, from `imaging.get` and the `imaging` notification. */
  const [active, setActive] = useState<Wallpapers | null>(null);
  /** The shared slot while this computer uses its own (`imaging.get {"slot": "global"}`), else null. */
  const [shared, setShared] = useState<Wallpapers | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  /** Pictures being processed (names), shown as Processing fills at the end of the list. */
  const [pending, setPending] = useState<{ key: number; name: string }[]>([]);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [addOpen, setAddOpen] = useState<"above" | "below" | null>(null);
  const [thumbMenu, setThumbMenu] = useState<ThumbMenuAt | null>(null);
  const [rotateOpen, setRotateOpen] = useState(false);
  const [focusAt, setFocusAt] = useState(0);

  const alive = useRef(true);
  const nextKey = useRef(1);
  const pushed = useRef(false);
  const grid = useRef<HTMLUListElement>(null);
  const cells = useRef<(HTMLElement | null)[]>([]);
  const addTile = useRef<HTMLButtonElement>(null);
  const addCell = useRef<HTMLLIElement>(null);
  const rotateButton = useRef<HTMLButtonElement>(null);

  const name = computer ?? "This computer";
  const view$ = active ? scopeView(view, active.scope) : null;
  /** The slot the page's view shows: the shared one while this computer uses its own; null when that cannot be read. */
  const shown = active === null ? null : view$!.differs ? shared : active;

  const loadShared = useCallback(
    async (a: Wallpapers) => {
      if (a.scope !== "this_computer" || !reportsSlot(a)) return setShared(null);
      try {
        const s = await client.imagingGet("global");
        if (alive.current) setShared(s);
      } catch {
        if (alive.current) setShared(null);
      }
    },
    [client],
  );

  const load = useCallback(async () => {
    setLoadError(null);
    pushed.current = false;
    try {
      const a = await client.imagingGet();
      if (!alive.current) return;
      // A notification that arrived first is newer than this answer.
      if (!pushed.current) setActive(a);
      setLoadError(null);
      await loadShared(a);
    } catch (e) {
      if (alive.current) setLoadError(reasonOf(e));
    }
  }, [client, loadShared]);

  useEffect(() => {
    alive.current = true;
    if (connection === "up") void load();
    return () => {
      alive.current = false;
    };
  }, [load, connection]);

  useEffect(() => {
    if (active || loadError) return;
    const t = setTimeout(() => setSlow(true), LOADING_MS);
    return () => clearTimeout(t);
  }, [active, loadError]);

  // The service is the source of truth: the panel follows every `imaging` notification (also the one a first
  // subscription sends with an unchanged list).
  useNotification<Wallpapers | null>("imaging", (p) => {
    if (!p || typeof p !== "object" || !Array.isArray(p.wallpapers)) return;
    pushed.current = true;
    setActive(p);
    void loadShared(p);
  });

  // ---- thumbnails ----
  const list = useMemo(() => shown?.wallpapers ?? [], [shown]);
  const starters = useMemo(() => active?.starters ?? [], [active]);
  const wanted = useMemo(() => [...list, ...(addOpen ? starters : [])], [list, starters, addOpen]);
  const thumbs = useThumbs(client, wanted);

  // ---- edits ----
  const target = (): Target => (active ? editTarget(view, active.scope, reportsSlot(active)) : {});

  /** Puts the service's answer where it belongs: the shared slot's view, or the slot in effect. */
  const adopt = (r: Wallpapers) => {
    if (!alive.current) return;
    if (r.slot !== undefined && active && r.slot !== r.scope) setShared(r);
    else {
      setActive(r);
      if (r.scope === "global") setShared(null);
      else void loadShared(r);
    }
  };

  const setList = async (ids: string[], what: string) => {
    try {
      adopt(await client.imagingSet({ wallpapers: ids, ...target() }));
    } catch (e) {
      if (alive.current) toast.error(`Could not ${what}: ${reasonOf(e)}`);
    }
  };

  const makeCurrent = (id: string) => {
    const w = list.find((x) => x.id === id);
    if (!w || list[0]?.id === id) return;
    void setList([id, ...list.filter((x) => x.id !== id).map((x) => x.id)], `use ${w.name}`);
  };
  const move = (id: string, by: -1 | 1) => {
    const i = list.findIndex((x) => x.id === id);
    const j = i + by;
    if (i < 0 || j < 0 || j >= list.length) return;
    const ids = list.map((x) => x.id);
    [ids[i], ids[j]] = [ids[j]!, ids[i]!];
    void setList(ids, `move ${list[i]!.name}`);
  };
  const remove = async (id: string) => {
    const w = list.find((x) => x.id === id);
    if (!w) return;
    try {
      adopt(await client.imagingRemove({ id, ...target() }));
      if (alive.current) toast.success(`Removed ${w.name}`);
    } catch (e) {
      if (alive.current) toast.error(`Could not remove ${w.name}: ${reasonOf(e)}`);
    }
  };
  const setRotate = async (seconds: number) => {
    if (shown?.rotate_s === seconds) return;
    try {
      adopt(await client.imagingSet({ rotate_s: seconds, ...target() }));
    } catch (e) {
      if (alive.current) toast.error(`Could not change Rotate: ${reasonOf(e)}`);
    }
  };

  /** An add in flight shows a Processing fill until the service has made the image. */
  const adding = async (label: string, run: () => Promise<{ state: Wallpapers }>) => {
    const key = nextKey.current++;
    setPending((p) => [...p, { key, name: label }]);
    try {
      adopt((await run()).state);
    } catch (e) {
      if (alive.current) toast.error(addFailure(e, label));
    } finally {
      if (alive.current) setPending((p) => p.filter((x) => x.key !== key));
    }
  };
  const addStarter = (s: Wallpaper) => {
    setAddOpen(null);
    void adding(s.name, () => client.imagingAdd({ starter: s.id, ...target() }));
  };
  const choosePicture = async () => {
    setAddOpen(null);
    const path = await client.imagingPickPicture();
    if (!path || !alive.current) return;
    try {
      const info = await client.imagingInspect(path);
      if (alive.current) setPicked({ path, info });
    } catch (e) {
      if (alive.current) toast.error(addFailure(e, baseName(path)));
    }
  };
  const addPicture = (crop: Crop) => {
    const p = picked!;
    setPicked(null);
    void adding(baseName(p.path), () => client.imagingAdd({ path: p.path, crop, ...target() }));
  };

  // ---- add menu and thumbnail menu ----
  const openAdd = () => {
    const r = addCell.current?.getBoundingClientRect();
    // 387 is the menu's height in the reference; above the tile when it does not fit below.
    setAddOpen(r && window.innerHeight - r.bottom < 387 + 8 ? "above" : "below");
  };
  const openThumbMenu = (id: string, x: number, y: number) => {
    setAddOpen(null);
    setThumbMenu({ id, x, y });
  };

  // ---- roving focus over the thumbnails and the Add image tile ----
  const slots = list.length + 1;
  const onGridKey = (e: KeyboardEvent) => {
    const cols = Math.max(1, (grid.current ? getComputedStyle(grid.current).gridTemplateColumns : "").split(" ").filter(Boolean).length);
    const across = grid.current ? Math.max(1, Math.floor((grid.current.clientWidth + 12) / 76)) : cols;
    const row = Math.max(cols, across);
    const move$: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: row, ArrowUp: -row };
    let next: number;
    if (focusAt === slots - 1 && (e.key === "ArrowDown" || e.key === "Enter" || e.key === " ")) {
      e.preventDefault();
      openAdd();
      return;
    }
    if (e.key in move$) next = Math.min(slots - 1, Math.max(0, focusAt + move$[e.key]!));
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = slots - 1;
    else return;
    e.preventDefault();
    setFocusAt(next);
    cells.current[next]?.focus();
  };
  const onThumbKey = (e: KeyboardEvent, id: string) => {
    if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      e.preventDefault();
      e.stopPropagation();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      openThumbMenu(id, r.left, r.bottom + 4);
    }
  };

  // ---- render ----
  const head = view$ && active && !loadError ? (
    <>
      {view$.differs ? <span className={styles.status}>{name} differs</span> : null}
      {view$.overrides ? <span className={`${styles.status} ${styles.accentText}`}>Overrides all computers</span> : null}
      {view$.sameAsShared ? <span className={styles.muted}>Same as all computers</span> : null}
      <span className={styles.rotate}>
        <span className={styles.rotateLabel} id="wallpaper-rotate-label">
          Rotate
        </span>
        <span className={styles.selectWrap}>
          <button
            ref={rotateButton}
            type="button"
            className={styles.select}
            aria-haspopup="listbox"
            aria-expanded={rotateOpen}
            aria-labelledby="wallpaper-rotate-label wallpaper-rotate-value"
            disabled={shown === null}
            onClick={() => setRotateOpen((o) => !o)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                setRotateOpen(true);
              }
            }}
          >
            <span id="wallpaper-rotate-value">{rotateLabel(shown?.rotate_s ?? 0)}</span>
            <span className={styles.chev}>
              <Icon name="chev" size={14} />
            </span>
          </button>
          {rotateOpen && shown ? (
            <Menu
              role="listbox"
              label="Rotate"
              className={styles.menuSelect}
              onClose={(refocus) => {
                setRotateOpen(false);
                if (refocus) rotateButton.current?.focus();
              }}
            >
              {ROTATE_OPTIONS.map((o) => (
                <MenuItem
                  key={o.value}
                  role="option"
                  title={o.label}
                  selected={shown.rotate_s === o.value}
                  onSelect={() => {
                    setRotateOpen(false);
                    rotateButton.current?.focus();
                    void setRotate(o.value);
                  }}
                />
              ))}
            </Menu>
          ) : null}
        </span>
      </span>
    </>
  ) : null;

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
  } else if (active === null) {
    body = slow ? <p className={styles.loading}>Loading…</p> : null;
  } else if (shown === null) {
    body = <p className={styles.hint}>{name} uses its own settings, so the shared ones are not shown here.</p>;
  } else {
    const menuThumb = thumbMenu ? list.findIndex((w) => w.id === thumbMenu.id) : -1;
    body = (
      <>
        {list.length === 0 && pending.length === 0 ? <p className={styles.empty}>No wallpaper. Home shows the theme’s plain background.</p> : null}
        <ul className={styles.grid} role="group" aria-label="Wallpapers" ref={grid} onKeyDown={onGridKey}>
          {list.map((w, i) => (
            <li key={w.id} className={styles.cell}>
              <button
                ref={(el) => {
                  cells.current[i] = el;
                }}
                type="button"
                className={`${styles.thumb} ${thumbs[w.id] ? "" : styles.processing}`}
                aria-label={w.missing ? `${w.name}, missing` : w.name}
                aria-pressed={i === 0}
                title={w.missing ? "Missing" : undefined}
                tabIndex={i === Math.min(focusAt, slots - 1) ? 0 : -1}
                onFocus={() => setFocusAt(i)}
                onClick={() => makeCurrent(w.id)}
                onContextMenu={(e: MouseEvent) => {
                  e.preventDefault();
                  openThumbMenu(w.id, e.clientX, e.clientY);
                }}
                onKeyDown={(e) => onThumbKey(e, w.id)}
              >
                {thumbs[w.id] ? <img src={thumbs[w.id]} alt="" draggable={false} /> : null}
                {i === 0 ? (
                  <span className={styles.tick} aria-hidden="true">
                    <Icon name="check" size={12} />
                  </span>
                ) : null}
              </button>
            </li>
          ))}
          {pending.map((p) => (
            <li key={p.key} className={styles.cell}>
              <span className={`${styles.thumb} ${styles.processing}`} role="img" aria-busy="true" aria-label={`Adding ${p.name}`} />
            </li>
          ))}
          <li className={styles.cell} ref={addCell}>
            <button
              ref={(el) => {
                addTile.current = el;
                cells.current[list.length] = el;
              }}
              type="button"
              className={styles.add}
              aria-haspopup="menu"
              aria-expanded={addOpen !== null}
              tabIndex={list.length === Math.min(focusAt, slots - 1) ? 0 : -1}
              onFocus={() => setFocusAt(list.length)}
              onClick={() => (addOpen ? setAddOpen(null) : openAdd())}
            >
              <span className={styles.plus}>
                <Icon name="plus" size={16} />
              </span>
              Add image
            </button>
            {addOpen ? (
              <Menu
                label="Add image"
                className={styles.menuAdd}
                style={{
                  ...(addOpen === "above" ? { bottom: "calc(100% + 4px)" } : { top: "calc(100% + 4px)" }),
                  ...((addCell.current?.getBoundingClientRect().left ?? 0) > window.innerWidth / 2 ? { right: 0 } : { left: 0 }),
                }}
                onClose={(refocus) => {
                  setAddOpen(null);
                  if (refocus) addTile.current?.focus();
                }}
              >
                <MenuItem lead="fimg" title="Choose a picture…" caption="PNG or JPEG" onSelect={() => void choosePicture()} />
                <hr className={styles.sep} />
                <div className={styles.section} role="presentation">
                  Starters
                </div>
                {starters.map((s) => {
                  const added = list.some((w) => w.id === s.id);
                  return (
                    <MenuItem
                      key={s.id}
                      title={s.name}
                      picture={thumbs[s.id] ?? null}
                      disabled={added}
                      end={
                        added ? (
                          <span className={styles.added}>
                            <Icon name="check" size={14} />
                            Added
                          </span>
                        ) : undefined
                      }
                      onSelect={() => addStarter(s)}
                    />
                  );
                })}
              </Menu>
            ) : null}
          </li>
        </ul>
        <p className={styles.hint}>PNG or JPEG. Pictures are cropped to 480 × 480 and darkened so the clock stays readable.</p>
        {thumbMenu && menuThumb >= 0 ? (
          <Menu
            label={`${list[menuThumb]!.name} menu`}
            className={`${styles.menuFixed} ${styles.menuThumb}`}
            style={{ left: Math.min(thumbMenu.x, Math.max(0, window.innerWidth - 216)), top: Math.min(thumbMenu.y, Math.max(0, window.innerHeight - 160)) }}
            onClose={(refocus) => {
              setThumbMenu(null);
              if (refocus) cells.current[menuThumb]?.focus();
            }}
          >
            <MenuItem title="Use as wallpaper" disabled={menuThumb === 0} onSelect={() => { setThumbMenu(null); makeCurrent(thumbMenu.id); }} />
            <MenuItem title="Move left" disabled={menuThumb === 0} onSelect={() => { setThumbMenu(null); move(thumbMenu.id, -1); }} />
            <MenuItem title="Move right" disabled={menuThumb === list.length - 1} onSelect={() => { setThumbMenu(null); move(thumbMenu.id, 1); }} />
            <hr className={styles.sep} />
            <MenuItem title="Remove" onSelect={() => { setThumbMenu(null); void remove(thumbMenu.id); }} />
          </Menu>
        ) : null}
      </>
    );
  }

  return (
    <>
      <Panel title="Wallpaper" id="appearance-wallpaper" right={head}>
        {body}
      </Panel>
      {picked ? <CropDialog info={picked.info} file={baseName(picked.path)} onCancel={() => setPicked(null)} onAdd={addPicture} /> : null}
    </>
  );
};
