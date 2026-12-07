import { useCallback, useEffect, useState } from "react";
import { SegmentedControl, type SegmentOption } from "../../components/SegmentedControl";
import { describeError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import styles from "./Computers.module.css";
import type { Scope } from "./types";

const UNAVAILABLE = "Not available yet";

const SCOPE_OPTIONS: readonly SegmentOption<Scope>[] = [
  { value: "global", label: "All computers" },
  { value: "this_computer", label: "This computer" },
];

/** `title` is the reason a disabled switch gives (a tooltip, `aria-disabled`); without one a disabled switch is plainly disabled. */
function ScopeSwitch(props: {
  label: string;
  value: Scope | null;
  disabled?: boolean;
  title?: string;
  onChange: (s: Scope) => void;
}) {
  const { label, value, disabled, title, onChange } = props;
  return (
    <SegmentedControl
      aria-label={`${label} applies to`}
      options={SCOPE_OPTIONS}
      value={value}
      disabled={disabled && !title}
      refused={disabled && Boolean(title)}
      reason={title}
      onChange={onChange}
    />
  );
}

/** "What is shared": one row per setting. Theme and Sleep switch scope over IPC; the rest are fixed or unavailable. */
export function SharedPanel({ computerName }: { computerName: string }) {
  const { client } = useService();
  const toast = useToast();
  const [theme, setTheme] = useState<Scope | null>(null);
  const [themeErr, setThemeErr] = useState<string | undefined>();
  const [sleep, setSleep] = useState<Scope | null>(null);
  const [sleepErr, setSleepErr] = useState<string | undefined>();
  const [busy, setBusy] = useState<"theme" | "sleep" | null>(null);

  const load = useCallback(async () => {
    try {
      setTheme(await client.profileThemeScope());
      setThemeErr(undefined);
    } catch (e) {
      setThemeErr(describeError(e));
    }
    try {
      setSleep((await client.powerGet()).scope);
      setSleepErr(undefined);
    } catch (e) {
      setSleepErr(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    void load();
  }, [load]);

  // A scope switch made elsewhere (the keyboard, the Appearance page) arrives as a theme notification.
  useNotification<{ active?: { scope?: Scope } }>("theme", (p) => {
    const s = p?.active?.scope;
    if (s === "global" || s === "this_computer") setTheme(s);
  });

  const change = async (which: "theme" | "sleep", scope: Scope) => {
    setBusy(which);
    try {
      if (which === "theme") await client.profileSetThemeScope(scope);
      else await client.powerSetPolicy({}, scope);
      (which === "theme" ? setTheme : setSleep)(scope);
    } catch (e) {
      toast.error(`Could not change ${which}: ${describeError(e)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className={`card ${styles.panel}`} aria-labelledby="shared-h">
      <div className={styles.panelHead}>
        <h2 id="shared-h">What is shared</h2>
      </div>
      <p className="desc" style={{ color: "var(--m80-muted)" }}>
        A shared setting has one value on every computer. Choose This computer to give {computerName} its own.
      </p>
      <table className={styles.scope}>
        <thead>
          <tr>
            <th scope="col">SETTING</th>
            <th scope="col">APPLIES TO</th>
          </tr>
        </thead>
        <tbody>
          <tr>
            <td>Theme</td>
            <td>
              <ScopeSwitch label="Theme" value={theme} disabled={busy !== null || theme === null} title={themeErr} onChange={(s) => void change("theme", s)} />
            </td>
          </tr>
          <tr>
            <td>Wallpaper</td>
            <td>
              <ScopeSwitch label="Wallpaper" value={null} disabled title={UNAVAILABLE} onChange={() => undefined} />
            </td>
          </tr>
          <tr>
            <td>Brightness</td>
            <td>
              <ScopeSwitch label="Brightness" value={null} disabled title={UNAVAILABLE} onChange={() => undefined} />
            </td>
          </tr>
          <tr>
            <td>Sleep</td>
            <td>
              <ScopeSwitch label="Sleep" value={sleep} disabled={busy !== null || sleep === null} title={sleepErr} onChange={(s) => void change("sleep", s)} />
            </td>
          </tr>
          <tr>
            <td>Quick Actions</td>
            <td className={styles.fixed}>Always per computer</td>
          </tr>
          <tr>
            <td>Plugins</td>
            <td className={styles.fixed}>Turned on per computer</td>
          </tr>
        </tbody>
      </table>
      <p className="hint" style={{ marginTop: 12 }}>
        Each computer makes these choices for itself. Choosing This computer starts from the shared value.
      </p>
    </section>
  );
}
