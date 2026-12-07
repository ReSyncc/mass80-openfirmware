import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useService } from "../../state/ServiceProvider";
import { BackFace, IconArt, tileClass, tileLook, tileStyle } from "./Tile";
import { cellRect, PREVIEW_SCALE, PREVIEW_SIZE, SCREEN, scaleRect, tileGeometry, type Rect } from "./geometry";
import { buttonAt, kindWord, planDrop, type DropPlan } from "./model";
import { S } from "./strings";
import type { ButtonCfg, PageCfg } from "./types";
import { useIconPreview } from "./usePreview";
import styles from "./DeviceGrid.module.css";

interface Props {
  page: PageCfg;
  pageIndex: number;
  selectedId: string | null;
  /** Id of the element holding the inspector (`aria-controls`). */
  controls?: string;
  onSelect: (id: string) => void;
  onAddAt: (x: number, y: number) => void;
  onMove: (moves: DropPlan["moves"]) => void;
  onOpenFolder: (pageId: string) => void;
  onRemove: (id: string) => void;
}

type Entry =
  | { key: string; kind: "button"; button: ButtonCfg; x: number; y: number; w: number; h: number }
  | { key: string; kind: "empty"; x: number; y: number; w: 1; h: 1 }
  | { key: string; kind: "back"; x: 0; y: 0; w: 1; h: 1 };

interface Lift {
  id: string;
  over: { x: number; y: number } | null;
  /** Pointer position inside the preview and the grab offset, for the lifted tile. */
  pointer?: { x: number; y: number; gx: number; gy: number };
  via: "pointer" | "keyboard";
}

const DRAG_START_PX = 4;

/** The tile of one button, laid out at the keyboard's true 480 px size by `tileGeometry` (scaled by the parent). */
function PreviewTile({ page, b, lifted }: { page: PageCfg; b: ButtonCfg; lifted?: boolean }) {
  const { client } = useService();
  const geo = tileGeometry(page.cols, page.rows, b.x, b.y, b.w, b.h);
  const label = b.state?.label ?? b.label;
  const preview = useIconPreview(client, b.icon_src, Math.min(152, Math.max(8, geo.glyph.size)));
  const fillImage = b.icon_fill && b.icon_src && !b.icon_src.startsWith("lib:");
  return (
    <div
      className={`${tileClass(b)} ${styles.tileAbs} ${lifted ? styles.lifted : ""}`}
      style={{ ...tileStyle(b), left: geo.body.x, top: geo.body.y, width: geo.body.w, height: geo.body.h }}
      data-testid={`tile-${b.id}`}
      data-look={tileLook(b).look}
      data-label={geo.label && !fillImage ? "shown" : "hidden"}
    >
      {fillImage ? (
        <IconArt preview={preview} box="fill" fill />
      ) : (
        <>
          <span
            className={styles.glyph}
            style={{ left: geo.glyph.x - geo.body.x, top: geo.glyph.y - geo.body.y, width: geo.glyph.size, height: geo.glyph.size }}
          >
            <IconArt preview={preview} box={geo.glyph.size} />
          </span>
          {geo.label && label ? (
            <span className={styles.labelAbs} style={{ top: geo.label.y - geo.body.y, maxWidth: geo.label.max_w, height: geo.label.h }}>
              {label}
            </span>
          ) : null}
        </>
      )}
    </div>
  );
}

function BackTile({ page }: { page: PageCfg }) {
  const geo = tileGeometry(page.cols, page.rows, 0, 0, 1, 1);
  return (
    <div className={styles.tileAbs} style={{ left: geo.body.x, top: geo.body.y, width: geo.body.w, height: geo.body.h }} data-testid="tile-back">
      <BackFace glyph={geo.glyph.size} labelled={geo.label !== null} />
    </div>
  );
}

/**
 * The preview of one Quick Actions page with the editor's hit areas, rings and drag on top
 * (design/components/desktop/tile-grid-editor.md, device-preview.md). The screen is laid out at 480 x 480 and
 * scaled once by 408 / 480; the hit areas are the scaled cell rectangles of fixtures/grid.json.
 */
export function DeviceGrid({ page, pageIndex, selectedId, controls, onSelect, onAddAt, onMove, onOpenFolder, onRemove }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const [lift, setLift] = useState<Lift | null>(null);
  const liftRef = useRef<Lift | null>(null);
  liftRef.current = lift;
  const down = useRef<{ id: string; x: number; y: number; gx: number; gy: number } | null>(null);
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [announce, setAnnounce] = useState("");
  const cells = useRef(new Map<string, HTMLDivElement>());

  const entries = useMemo<Entry[]>(() => {
    const out: Entry[] = [];
    for (let y = 0; y < page.rows; y++) {
      for (let x = 0; x < page.cols; x++) {
        if (pageIndex > 0 && x === 0 && y === 0) {
          out.push({ key: "back", kind: "back", x: 0, y: 0, w: 1, h: 1 });
          continue;
        }
        const b = buttonAt(page, x, y);
        if (!b) out.push({ key: `empty:${x},${y}`, kind: "empty", x, y, w: 1, h: 1 });
        else if (b.x === x && b.y === y) out.push({ key: b.id, kind: "button", button: b, x, y, w: b.w, h: b.h });
      }
    }
    return out;
  }, [page, pageIndex]);

  const rectOf = (e: Entry): Rect =>
    scaleRect(
      e.kind === "button" ? tileGeometry(page.cols, page.rows, e.x, e.y, e.w, e.h).body : cellRect(page.cols, page.rows, e.x, e.y),
    );

  // The roving stop: the focused entry, else the selected button, else the first selectable one.
  const stop = useMemo(() => {
    if (focusKey && entries.some((e) => e.key === focusKey && e.kind !== "back")) return focusKey;
    if (selectedId && entries.some((e) => e.key === selectedId)) return selectedId;
    return entries.find((e) => e.kind !== "back")?.key ?? null;
  }, [focusKey, selectedId, entries]);

  const cellAt = useCallback(
    (px: number, py: number): { x: number; y: number } | null => {
      for (let y = 0; y < page.rows; y++) {
        for (let x = 0; x < page.cols; x++) {
          const r = scaleRect(cellRect(page.cols, page.rows, x, y));
          if (px >= r.x && px < r.x + r.w && py >= r.y && py < r.y + r.h) return { x, y };
          // the gap belongs to the cell on its left/top
        }
      }
      // nearest cell for positions in the gaps
      let best: { x: number; y: number; d: number } | null = null;
      for (let y = 0; y < page.rows; y++) {
        for (let x = 0; x < page.cols; x++) {
          const r = scaleRect(cellRect(page.cols, page.rows, x, y));
          const d = Math.hypot(px - (r.x + r.w / 2), py - (r.y + r.h / 2));
          if (!best || d < best.d) best = { x, y, d };
        }
      }
      return best && px >= 0 && py >= 0 && px <= PREVIEW_SIZE && py <= PREVIEW_SIZE ? { x: best.x, y: best.y } : null;
    },
    [page.cols, page.rows],
  );

  const plan = useMemo(
    () => (lift && lift.over ? planDrop(page, pageIndex, lift.id, lift.over.x, lift.over.y) : null),
    [lift, page, pageIndex],
  );
  const planRef = useRef<DropPlan | null>(null);
  planRef.current = plan;

  const labelOf = (id: string) => page.buttons.find((b) => b.id === id)?.label || S.unnamedButton;

  const finishDrop = useCallback(
    (cancel: boolean) => {
      const l = liftRef.current;
      const p = planRef.current;
      setLift(null);
      if (!l) return;
      if (cancel || !p || !p.fit.ok || p.moves.length === 0) {
        setAnnounce(cancel ? S.dragCancelled(labelOf(l.id)) : p && !p.fit.ok ? S.cannotDrop(p.fit.reason) : "");
        return;
      }
      onMove(p.moves);
      const m = p.moves.find((mv) => mv.id === l.id)!;
      setAnnounce(S.dropped(labelOf(l.id), m.y + 1, m.x + 1));
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps -- labelOf reads the current page
    [onMove, page],
  );

  // ---- pointer (mouse) drag: a press selects, moving 4 px lifts, Escape cancels ----
  useEffect(() => {
    const local = (e: MouseEvent) => {
      const r = box.current?.getBoundingClientRect();
      return { x: e.clientX - (r?.left ?? 0), y: e.clientY - (r?.top ?? 0) };
    };
    const move = (e: MouseEvent) => {
      const d = down.current;
      if (!d) return;
      const p = local(e);
      const l = liftRef.current;
      if (!l && Math.hypot(e.clientX - d.x, e.clientY - d.y) < DRAG_START_PX) return;
      const over = cellAt(p.x, p.y);
      const next: Lift = { id: d.id, over, pointer: { x: p.x, y: p.y, gx: d.gx, gy: d.gy }, via: "pointer" };
      setLift(next);
    };
    const up = () => {
      if (!down.current) return;
      down.current = null;
      if (liftRef.current?.via === "pointer") finishDrop(false);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape" && liftRef.current?.via === "pointer") {
        down.current = null;
        finishDrop(true);
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      window.removeEventListener("keydown", key);
    };
  }, [cellAt, finishDrop, page.buttons]);

  // The announcement of an invalid or swapping target while a lift is going on.
  useEffect(() => {
    if (!lift || !plan || !lift.over) return;
    if (!plan.fit.ok) setAnnounce(S.cannotDrop(plan.fit.reason));
    else setAnnounce(S.lifted(labelOf(lift.id), lift.over.y + 1, lift.over.x + 1, plan.swapWith ? plan.swapWith.label || S.unnamedButton : null));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- announce on target change only
  }, [lift?.over?.x, lift?.over?.y, lift?.id]);

  const focusEntry = (key: string) => {
    setFocusKey(key);
    cells.current.get(key)?.focus();
  };

  const neighbour = (e: Entry, dx: number, dy: number): Entry | null => {
    const tx = dx > 0 ? e.x + e.w : e.x + dx;
    const ty = dy > 0 ? e.y + e.h : e.y + dy;
    if (tx < 0 || ty < 0 || tx >= page.cols || ty >= page.rows) return null;
    const hit = entries.find((n) => tx >= n.x && tx < n.x + n.w && ty >= n.y && ty < n.y + n.h);
    return hit && hit.kind !== "back" ? hit : null;
  };

  const onCellKey = (ev: React.KeyboardEvent, e: Entry) => {
    const l = liftRef.current;
    const arrow: Record<string, [number, number]> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
    if (l?.via === "keyboard") {
      if (ev.key in arrow) {
        ev.preventDefault();
        const [dx, dy] = arrow[ev.key]!;
        const cur = l.over ?? { x: e.x, y: e.y };
        setLift({ ...l, over: { x: Math.max(0, Math.min(page.cols - 1, cur.x + dx)), y: Math.max(0, Math.min(page.rows - 1, cur.y + dy)) } });
      } else if (ev.key === " " || ev.key === "Enter") {
        ev.preventDefault();
        finishDrop(false);
      } else if (ev.key === "Escape") {
        ev.preventDefault();
        finishDrop(true);
      }
      return;
    }
    if (ev.key in arrow) {
      ev.preventDefault();
      const n = neighbour(e, ...arrow[ev.key]!);
      if (n) focusEntry(n.key);
    } else if (ev.key === "Home" || ev.key === "End") {
      ev.preventDefault();
      const list = entries.filter((n) => n.kind !== "back");
      const n = ev.key === "Home" ? list[0] : list[list.length - 1];
      if (n) focusEntry(n.key);
    } else if (ev.key === " " && e.kind === "button") {
      ev.preventDefault();
      setLift({ id: e.button.id, over: { x: e.x, y: e.y }, via: "keyboard" });
    } else if (ev.key === "Enter" && e.kind === "empty") {
      ev.preventDefault();
      onAddAt(e.x, e.y);
    } else if (ev.key === "Enter" && e.kind === "button" && e.button.kind === "folder" && e.button.target) {
      ev.preventDefault();
      onOpenFolder(e.button.target);
    } else if ((ev.key === "Delete" || ev.key === "Backspace") && e.kind === "button") {
      ev.preventDefault();
      onRemove(e.button.id);
    }
  };

  const overRect = lift && lift.over ? scaleRect(cellRect(page.cols, page.rows, lift.over.x, lift.over.y)) : null;
  const liftedButton = lift ? page.buttons.find((b) => b.id === lift.id) : undefined;

  return (
    <div className={styles.frame} style={{ width: PREVIEW_SIZE, height: PREVIEW_SIZE }}>
      <div ref={box} className={styles.box} style={{ width: PREVIEW_SIZE, height: PREVIEW_SIZE }}>
        <div className={styles.screen} style={{ width: SCREEN, height: SCREEN, transform: `scale(${PREVIEW_SCALE})` }} aria-hidden="true" data-testid="screen">
          {pageIndex > 0 ? <BackTile page={page} /> : null}
          {page.buttons.map((b) =>
            lift && lift.id === b.id ? null : <PreviewTile key={b.id} page={page} b={b} />,
          )}
        </div>

        <div
          role="grid"
          aria-label={S.gridAria(page.name, page.cols, page.rows)}
          aria-controls={controls}
          className={styles.hits}
        >
          {Array.from({ length: page.rows }, (_, row) => (
            <div role="row" key={row} className={styles.row}>
              {entries
                .filter((e) => e.y === row)
                .map((e) => {
                  const r = rectOf(e);
                  const common = {
                    style: { left: r.x, top: r.y, width: r.w, height: r.h },
                    "data-testid": `cell-${e.key}`,
                    "data-rect": `${r.x},${r.y},${r.w},${r.h}`,
                    role: "gridcell" as const,
                    ref: (el: HTMLDivElement | null) => {
                      if (el) cells.current.set(e.key, el);
                      else cells.current.delete(e.key);
                    },
                  };
                  if (e.kind === "back") {
                    return <div key={e.key} {...common} className={styles.back} aria-label={S.backTile} aria-disabled="true" />;
                  }
                  const selected = e.kind === "button" && e.button.id === selectedId;
                  const name =
                    e.kind === "button"
                      ? S.buttonCell(e.button.label || S.noLabel, kindWord(e.button.kind), e.y + 1, e.x + 1, selected)
                      : S.emptyCell(e.y + 1, e.x + 1);
                  return (
                    <div
                      key={e.key}
                      {...common}
                      className={`${styles.cell} ${e.kind === "empty" ? styles.empty : styles.occupied} ${selected ? styles.selected : ""} ${lift && lift.id === e.key ? styles.source : ""}`}
                      tabIndex={stop === e.key ? 0 : -1}
                      aria-label={name}
                      aria-selected={e.kind === "button" ? selected : undefined}
                      onFocus={() => {
                        setFocusKey(e.key);
                        if (e.kind === "button" && e.button.id !== selectedId) onSelect(e.button.id);
                      }}
                      onKeyDown={(ev) => onCellKey(ev, e)}
                      onMouseDown={(ev) => {
                        if (ev.button !== 0) return;
                        if (e.kind === "button") {
                          const r0 = box.current?.getBoundingClientRect();
                          down.current = {
                            id: e.button.id,
                            x: ev.clientX,
                            y: ev.clientY,
                            gx: ev.clientX - (r0?.left ?? 0) - r.x,
                            gy: ev.clientY - (r0?.top ?? 0) - r.y,
                          };
                          onSelect(e.button.id);
                        }
                      }}
                      onClick={() => {
                        if (e.kind === "empty") onAddAt(e.x, e.y);
                        else onSelect(e.button.id);
                      }}
                      onDoubleClick={() => {
                        if (e.kind === "button" && e.button.kind === "folder" && e.button.target) onOpenFolder(e.button.target);
                      }}
                    >
                      {e.kind === "empty" ? <span className={styles.plus} aria-hidden="true">+</span> : null}
                    </div>
                  );
                })}
            </div>
          ))}
        </div>

        {overRect ? (
          <div
            className={`${styles.target} ${plan && !plan.fit.ok ? styles.invalid : ""}`}
            style={{ left: overRect.x, top: overRect.y, width: overRect.w, height: overRect.h }}
            data-testid="drop-target"
            data-valid={plan?.fit.ok ? "true" : "false"}
            title={plan && !plan.fit.ok ? plan.fit.reason : undefined}
          />
        ) : null}

        {lift?.via === "pointer" && lift.pointer && liftedButton ? (
          <div
            className={styles.ghost}
            data-testid="lifted"
            style={{ left: lift.pointer.x - lift.pointer.gx, top: lift.pointer.y - lift.pointer.gy }}
          >
            <GhostTile page={page} b={liftedButton} />
          </div>
        ) : null}
      </div>
      <div className={styles.live} role="status" aria-live="polite" data-testid="grid-announce">
        {announce}
      </div>
      {plan && !plan.fit.ok ? (
        <div className={styles.tip} role="tooltip" data-testid="drop-tip">
          {plan.fit.reason}
        </div>
      ) : null}
    </div>
  );
}

/** The dragged tile at preview scale, under the pointer. */
function GhostTile({ page, b }: { page: PageCfg; b: ButtonCfg }) {
  const geo = tileGeometry(page.cols, page.rows, b.x, b.y, b.w, b.h);
  return (
    <div style={{ width: geo.body.w, height: geo.body.h, transform: `scale(${PREVIEW_SCALE})`, transformOrigin: "0 0", position: "relative" }}>
      <GhostFace b={b} geo={geo} />
    </div>
  );
}

function GhostFace({ b, geo }: { b: ButtonCfg; geo: ReturnType<typeof tileGeometry> }) {
  const { client } = useService();
  const preview = useIconPreview(client, b.icon_src, Math.min(152, Math.max(8, geo.glyph.size)));
  return (
    <div className={`${tileClass(b)}`} style={{ ...tileStyle(b), width: geo.body.w, height: geo.body.h, position: "relative" }}>
      <span className={styles.glyph} style={{ left: geo.glyph.x - geo.body.x, top: geo.glyph.y - geo.body.y, width: geo.glyph.size, height: geo.glyph.size }}>
        <IconArt preview={preview} box={geo.glyph.size} />
      </span>
    </div>
  );
}
