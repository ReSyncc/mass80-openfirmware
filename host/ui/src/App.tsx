import { useEffect, useRef, useState } from "react";
import styles from "./App.module.css";
import { FEATURE_ROOTS } from "./features/registry";
import { DEFAULT_ROUTE, ROUTES, routeFromHash } from "./routes";
import { Sidebar } from "./components/Sidebar";
import { windowBandOn } from "./windowBand";

function useRoute(): [string, (id: string) => void] {
  const [id, setId] = useState(() => routeFromHash(window.location.hash));
  useEffect(() => {
    const on = () => setId(routeFromHash(window.location.hash));
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return [id, (next) => { window.location.hash = `/${next}`; }];
}

/** The UI shell root hook: every feature's `root`, mounted once for the app's lifetime (feature.ts). */
function FeatureRoots() {
  return (
    <>
      {FEATURE_ROOTS.map(({ id, Root }) => (
        <Root key={id} />
      ))}
    </>
  );
}

export function App() {
  const [routeId, go] = useRoute();
  const route = ROUTES.find((r) => r.id === routeId) ?? ROUTES.find((r) => r.id === DEFAULT_ROUTE)!;
  const Screen = route.component;
  const main = useRef<HTMLElement>(null);
  const band = windowBandOn();
  // Opening a page is instant and starts at the top of the content area.
  useEffect(() => {
    main.current?.scrollTo?.(0, 0);
  }, [route.id]);
  useEffect(() => {
    document.title = `${route.label} · MASS80`;
  }, [route.label]);

  return (
    <>
      <FeatureRoots />
      <div className={styles.shell}>
        <Sidebar routes={ROUTES} current={route.id} onOpen={go} />
        {band ? <div className={styles.dragBand} data-tauri-drag-region /> : null}
        <main ref={main} className={styles.main} id="main" tabIndex={-1}>
          {Screen ? <Screen /> : null}
        </main>
      </div>
    </>
  );
}
