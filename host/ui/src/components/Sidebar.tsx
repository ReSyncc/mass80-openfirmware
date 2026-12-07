import { useEffectiveSafeMode } from "../fw/context";
import { useRef, type CSSProperties, type KeyboardEvent } from "react";
import { visibleNav } from "../nav";
import { windowBandOn } from "../windowBand";
import type { RouteDef } from "../features/feature";
import { ServiceRow } from "../lifecycle/ServiceRow";
import { useKeyboardRestart, useRestartWatch } from "../features/device/restart";
import { useService, type Availability } from "../state/ServiceProvider";
import type { LinkStatus } from "../service/types";
import { Icon } from "./Icon";
import styles from "./Sidebar.module.css";

type Dot = "ok" | "warn" | "off";

/** The keyboard card's state: dot and word (sidebar.md "States"). */
export function keyboardState(availability: Availability, link: LinkStatus | null, safeMode = false, restarting = false): { dot: Dot; word: string } {
  if (restarting) return { dot: "off", word: "Restarting" };
  if (safeMode && availability === "no-device") return { dot: "warn", word: "Safe mode" };
  switch (availability) {
    case "linked":
      return { dot: "ok", word: "Connected" };
    case "connecting":
      return { dot: "off", word: "Connecting" };
    case "service-down":
      return { dot: "off", word: "Unknown" };
    case "no-device":
      return link?.state === "handshaking" ? { dot: "off", word: "Connecting" } : { dot: "off", word: "Not connected" };
  }
}

function DeviceCard() {
  const { availability, link } = useService();
  const safeMode = useEffectiveSafeMode(); // "Not connected", never "Safe mode", while a recovery is pending
  useRestartWatch();
  const { restarting } = useKeyboardRestart();
  const s = keyboardState(availability, link, safeMode, restarting);
  return (
    <div className={styles.card} role="status" aria-label="Keyboard">
      <span className={styles.cardGlyph}><Icon name="kbd" size={24} /></span>
      <span className={styles.cardText}>
        <span className={styles.cardName}>MASS 80</span>
        <span className={styles.cardState}>
          <span className={`${styles.dot} ${styles[s.dot]}`} aria-hidden="true" />
          {s.word}
        </span>
      </span>
    </div>
  );
}

/**
 * The fixed left column (design/components/desktop/sidebar.md): the keyboard card, the navigation in two sections,
 * the service state pinned at the bottom. The navigation is one tab stop (roving focus): Up and Down move focus,
 * Home and End jump to the ends, Enter opens the page, Space too; the section labels are skipped.
 */
export function Sidebar({ routes, current, onOpen }: { routes: readonly RouteDef[]; current: string; onOpen: (id: string) => void }) {
  const band = windowBandOn();
  const sections = visibleNav(routes);
  const items = sections.flatMap((s) => s.items);
  const links = useRef(new Map<string, HTMLAnchorElement>());
  // The one tab stop is the open page's item (the first item when the open page is not in the sidebar).
  const stop = (items.find((i) => i.route === current) ?? items[0])?.route;

  const move = (to: number) => {
    const target = items[Math.max(0, Math.min(items.length - 1, to))];
    if (!target) return;
    links.current.get(target.route)?.focus();
  };

  const onKeyDown = (e: KeyboardEvent<HTMLElement>) => {
    const at = items.findIndex((i) => i.route === (document.activeElement as HTMLElement | null)?.dataset.route);
    const keys: Record<string, number | undefined> = {
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      Home: 0,
      End: items.length - 1,
    };
    const to = keys[e.key];
    if (to !== undefined) {
      e.preventDefault();
      move(to);
    } else if (e.key === " " && at >= 0) {
      e.preventDefault();
      onOpen(items[at]!.route);
    }
  };

  return (
    <aside className={`${styles.sidebar} ${band ? styles.withBand : ""}`}>
      {/* The window's drag band (app-shell.md): empty, so the card starts at y 48. Childless, so a press on it is a press on the band. */}
      {band ? <div className={styles.dragBand} data-tauri-drag-region /> : null}
      <DeviceCard />
      <nav className={styles.nav} aria-label="Sections" onKeyDown={onKeyDown}>
        {sections.map((section, si) => {
          const labelId = `nav-section-${si}`;
          return (
            <div key={section.label ?? `s${si}`} role="group" aria-labelledby={section.label ? labelId : undefined}>
              {section.label ? <div id={labelId} className={styles.sectionLabel}>{section.label}</div> : null}
              <ul className={styles.items}>
                {section.items.map((item) => (
                  <li key={item.route}>
                    <a
                      href={`#/${item.route}`}
                      data-route={item.route}
                      ref={(el) => {
                        if (el) links.current.set(item.route, el);
                        else links.current.delete(item.route);
                      }}
                      className={`${styles.item} ${item.route === current ? styles.current : ""}`}
                      aria-current={item.route === current ? "page" : undefined}
                      tabIndex={item.route === stop ? 0 : -1}
                      onClick={(e) => {
                        e.preventDefault();
                        onOpen(item.route);
                      }}
                    >
                      <span
                        className={styles.chip}
                        style={{ "--chip": `var(--m80-hue-${item.hue})`, "--chip-fill": `var(--m80-hue-${item.hue}-fill)` } as CSSProperties}
                      >
                        <Icon name={item.icon} size={16} />
                      </span>
                      <span className={styles.label}>{item.label}</span>
                    </a>
                  </li>
                ))}
              </ul>
            </div>
          );
        })}
      </nav>
      <ServiceRow />
    </aside>
  );
}
