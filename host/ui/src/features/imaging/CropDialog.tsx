import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { FRAME, HOME_PREVIEW, clampCrop, initialCrop, panCrop, toSourceCrop, zoomCrop, type CropView } from "./logic";
import type { Crop, InspectResult } from "./types";
import styles from "./Imaging.module.css";

const KEY_STEP = 12;

/**
 * "Add picture" (design/screens/desktop/appearance.md "Further states"): a 270 x 270 frame over the picture's preview,
 * drag to move, wheel or pinch (or + and -, arrow keys) to zoom and move, never outside the picture; a 106 preview of
 * Home with the darkened result; Cancel and "Add picture". `onAdd` gets the square in source pixels.
 */
export function CropDialog({ info, file, onCancel, onAdd }: { info: InspectResult; file: string; onCancel: () => void; onAdd: (crop: Crop) => void }) {
  const size = { w: info.preview.w, h: info.preview.h };
  const [crop, setCrop] = useState<CropView>(() => initialCrop(size));
  const dialog = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLDivElement>(null);
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<number | null>(null);
  const src = `data:image/png;base64,${info.preview.png_base64}`;

  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    frame.current?.focus();
    return () => prev?.focus?.();
  }, []);

  // The wheel listener is native: React's is passive, and the page must not scroll under the frame.
  const sizeKey = `${size.w}x${size.h}`;
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const fx = r.width ? (e.clientX - r.left) / r.width : 0.5;
      const fy = r.height ? (e.clientY - r.top) / r.height : 0.5;
      setCrop((c) => zoomCrop(c, Math.exp(-e.deltaY * 0.0025), fx, fy, size));
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `size` is read through its key
  }, [sizeKey]);

  const distance = () => {
    const [a, b] = [...pointers.current.values()];
    return a && b ? Math.hypot(a.x - b.x, a.y - b.y) : null;
  };
  const down = (e: PointerEvent) => {
    e.currentTarget.setPointerCapture?.(e.pointerId);
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    pinch.current = distance();
  };
  const move = (e: PointerEvent) => {
    const last = pointers.current.get(e.pointerId);
    if (!last) return;
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pointers.current.size >= 2) {
      const d = distance();
      if (d && pinch.current) setCrop((c) => zoomCrop(c, d / pinch.current!, 0.5, 0.5, size));
      pinch.current = d;
    } else {
      setCrop((c) => panCrop(c, e.clientX - last.x, e.clientY - last.y, size));
    }
  };
  const up = (e: PointerEvent) => {
    pointers.current.delete(e.pointerId);
    pinch.current = distance();
  };

  const onFrameKey = (e: KeyboardEvent) => {
    const arrows: Record<string, [number, number]> = { ArrowLeft: [KEY_STEP, 0], ArrowRight: [-KEY_STEP, 0], ArrowUp: [0, KEY_STEP], ArrowDown: [0, -KEY_STEP] };
    if (e.key in arrows) {
      e.preventDefault();
      setCrop((c) => panCrop(c, arrows[e.key]![0], arrows[e.key]![1], size));
    } else if (e.key === "+" || e.key === "=" || e.key === "-") {
      e.preventDefault();
      setCrop((c) => zoomCrop(c, e.key === "-" ? 1 / 1.25 : 1.25, 0.5, 0.5, size));
    }
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      onCancel();
    } else if (e.key === "Tab") {
      const els = dialog.current?.querySelectorAll<HTMLElement>('button:not(:disabled), [tabindex="0"]');
      if (!els || els.length === 0) return;
      const first = els[0]!;
      const last = els[els.length - 1]!;
      if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    }
  };

  const c = clampCrop(crop, size);
  const k = FRAME / c.s;
  const h = HOME_PREVIEW / c.s;
  return (
    <div className={styles.backdrop}>
      <div ref={dialog} className={styles.dialog} role="dialog" aria-modal="true" aria-labelledby="add-picture-title" onKeyDown={onKeyDown}>
        <h2 id="add-picture-title">Add picture</h2>
        <div className={styles.cropBody}>
          <div
            ref={frame}
            className={styles.frame}
            role="group"
            aria-label={`Crop frame for ${file}`}
            tabIndex={0}
            onPointerDown={down}
            onPointerMove={move}
            onPointerUp={up}
            onPointerCancel={up}
            onKeyDown={onFrameKey}
          >
            <img
              src={src}
              alt=""
              draggable={false}
              style={{ width: size.w * k, height: size.h * k, transform: `translate(${-c.cx * k}px, ${-c.cy * k}px)` }}
            />
          </div>
          <div className={styles.side}>
            <span className={styles.sideLabel}>Home</span>
            <div
              className={styles.homePreview}
              role="img"
              aria-label="Preview of Home with the picture darkened"
              style={{
                backgroundImage: `url(${src})`,
                backgroundSize: `${size.w * h}px ${size.h * h}px`,
                backgroundPosition: `${-c.cx * h}px ${-c.cy * h}px`,
              }}
            >
              <span className={styles.homeDarken} />
              <span className={styles.homeClock} aria-hidden="true">
                10:41
              </span>
            </div>
            <p className={styles.cropHint}>Drag to move, scroll to zoom.</p>
          </div>
        </div>
        <div className={styles.actions}>
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
          <button type="button" className="btn primary" onClick={() => onAdd(toSourceCrop(c, info))}>
            Add picture
          </button>
        </div>
      </div>
    </div>
  );
}
