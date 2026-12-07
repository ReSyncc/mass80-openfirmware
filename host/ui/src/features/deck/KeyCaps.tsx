import { useEffect, useRef, useState } from "react";
import { hotkeyCaps, type Platform } from "./model";
import { usePlatform } from "./platform";
import { S } from "./strings";
import styles from "./Pickers.module.css";

/** Caps for a shortcut (design/components/desktop/key-cap.md): display only, one text element with a name in words. */
export function KeyCaps({ keys, platform }: { keys: string[]; platform?: Platform }) {
  const own = usePlatform();
  const p = platform ?? own;
  if (keys.length === 0) return <span className={styles.noShortcut}>{S.noShortcut}</span>;
  const { legends, name } = hotkeyCaps(keys, p);
  return (
    <span role="group" aria-label={name} className={styles.caps}>
      {legends.map((l, i) => (
        <span key={i} className={styles.capWrap}>
          {i > 0 && p !== "macos" ? <span className={styles.plus} aria-hidden="true">+</span> : null}
          <kbd className={styles.cap} aria-hidden="true">{l}</kbd>
        </span>
      ))}
    </span>
  );
}

const MODS: Record<string, string> = { Control: "ctrl", Alt: "alt", Shift: "shift", Meta: "meta" };
const NAMED: Record<string, string> = {
  " ": "space", Tab: "tab", Enter: "enter", Backspace: "backspace", Delete: "delete",
  ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down",
};

/** The key name a keydown stands for (text, lower case), or null for Escape. */
export function keyName(e: Pick<KeyboardEvent, "key" | "code">): { name: string; modifier: boolean } | null {
  if (MODS[e.key]) return { name: MODS[e.key]!, modifier: true };
  if (/^Key[A-Z]$/.test(e.code)) return { name: e.code.slice(3).toLowerCase(), modifier: false };
  if (/^Digit\d$/.test(e.code)) return { name: e.code.slice(5), modifier: false };
  if (NAMED[e.key]) return { name: NAMED[e.key]!, modifier: false };
  if (/^F\d{1,2}$/.test(e.key)) return { name: e.key.toLowerCase(), modifier: false };
  if (e.key.length === 1) return { name: e.key.toLowerCase(), modifier: false };
  return null;
}

/**
 * The shortcut recorder: the "Record shortcut" button and, while recording, the box that catches the keys. The
 * shortcut is committed when every held key is released after at least one non-modifier key; Escape alone, Cancel
 * and a click outside cancel.
 */
export function HotkeyField({ keys, onChange, error }: { keys: string[]; onChange: (keys: string[]) => void; error?: string }) {
  const platform = usePlatform();
  const [recording, setRecording] = useState(false);
  const [held, setHeld] = useState<string[]>([]);
  const box = useRef<HTMLDivElement>(null);
  const seen = useRef<{ keys: string[]; plain: boolean; down: Set<string> }>({ keys: [], plain: false, down: new Set() });
  const button = useRef<HTMLButtonElement>(null);
  const [announce, setAnnounce] = useState("");

  const stop = (focusButton: boolean) => {
    setRecording(false);
    setHeld([]);
    seen.current = { keys: [], plain: false, down: new Set() };
    if (focusButton) button.current?.focus();
  };

  useEffect(() => {
    if (!recording) return;
    box.current?.focus();
    setAnnounce(S.recordingAnnounce);
    const away = (e: MouseEvent) => {
      if (box.current && !box.current.contains(e.target as Node) && e.target !== button.current) stop(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [recording]);

  const down = (e: React.KeyboardEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape" && seen.current.down.size === 0) return stop(true);
    const k = keyName(e.nativeEvent);
    if (!k) return;
    const s = seen.current;
    s.down.add(k.name);
    if (!s.keys.includes(k.name)) s.keys.push(k.name);
    if (!k.modifier) s.plain = true;
    setHeld([...s.keys]);
  };
  const up = (e: React.KeyboardEvent) => {
    e.preventDefault();
    const k = keyName(e.nativeEvent);
    const s = seen.current;
    if (k) s.down.delete(k.name);
    if (s.down.size === 0 && s.plain) {
      const done = [...s.keys];
      stop(true);
      onChange(done);
      setAnnounce(hotkeyCaps(done, platform).name);
    } else if (s.down.size === 0) {
      s.keys = [];
      setHeld([]);
    }
  };

  return (
    <div>
      <div className={styles.capRow}>
        {recording ? (
          <div
            ref={box}
            role="textbox"
            aria-label={S.shortcut}
            aria-readonly="true"
            tabIndex={0}
            className={styles.recorder}
            onKeyDown={down}
            onKeyUp={up}
          >
            {held.length ? <KeyCaps keys={held} /> : <span className={styles.prompt}>{S.pressShortcut}</span>}
          </div>
        ) : (
          <KeyCaps keys={keys} />
        )}
        <span className={styles.spacer} />
        <button
          ref={button}
          type="button"
          className="btn quiet small"
          onClick={() => (recording ? stop(true) : setRecording(true))}
        >
          {recording ? S.cancel : S.recordShortcut}
        </button>
      </div>
      <span className={styles.sr} aria-live="polite">{announce}</span>
      {error ? <p className="error-text" role="alert">{error}</p> : null}
    </div>
  );
}
