import type { ReactNode } from "react";
import { ProblemBanners } from "../lifecycle/ProblemBanners";
import styles from "./PageHeader.module.css";

/**
 * One line under each page's title, from its spec (design/screens/desktop/<page>.md "Copy"), keyed by the title the
 * page passes. A page that passes its own `description` wins; a page whose spec gives none shows none (Settings, which
 * stands in for the Device page until it is built).
 */
export const PAGE_DESCRIPTIONS: Readonly<Record<string, string>> = {
  Overview: "The keyboard, the MASS80 service and what the screen shows right now.",
  Appearance: "Theme and wallpaper for the keyboard screen. This app wears the same theme.",
  Stats: "Live values from this computer, in the order the keyboard’s Stats screen shows them.",
  "Quick Actions": "Buttons on the keyboard screen. Each one runs an action on this computer.",
  Plugins: "Pages from other people for the keyboard screen, with an optional part on this computer.",
  "Display & Sleep": "Brightness, when the screen dims and sleeps, and how it avoids burn-in.",
  Files: "The keyboard’s SD card: pictures, icons and plugin files.",
  Computers: "Each computer keeps its own Quick Actions and plugins. Choose what else they share.",
  Device: "Firmware, restarts and the MASS80 service on this computer.",
};

/**
 * The top of every page (design/components/desktop/page-header.md): the title (the page's `h1`), an optional
 * one-line description, and the page-wide controls at the right. The header scrolls with the body.
 */
export function PageHeader({ title, description: given, children }: { title: string; description?: string; children?: ReactNode }) {
  const description = given ?? PAGE_DESCRIPTIONS[title];
  return (
    <>
      <header className={styles.header}>
        <div className={styles.text}>
          <h1 className={styles.title} title={title}>{title}</h1>
          {description ? <p className={styles.description} title={description}>{description}</p> : null}
        </div>
        {children ? <div className={styles.right}>{children}</div> : null}
      </header>
      <ProblemBanners />
    </>
  );
}
