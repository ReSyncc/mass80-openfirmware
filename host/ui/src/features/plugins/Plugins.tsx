import { useCallback, useEffect, useState } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { DeviceGate } from "../../components/DeviceGate";
import { PageHeader } from "../../components/PageHeader";
import { Checkbox } from "../../components/Switch";
import { describeError } from "../../service/errors";
import { isAbsolutePath } from "../../service/paths";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import type { PluginEntry } from "./types";
import styles from "./Plugins.module.css";

function PluginsBody() {
  const { client, link, availability } = useService();
  const toast = useToast();
  const supported = link?.device?.caps.includes("plugins") ?? false;
  const [plugins, setPlugins] = useState<PluginEntry[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<PluginEntry | null>(null);
  const [path, setPath] = useState("");
  const [enableAfter, setEnableAfter] = useState(true);
  const [installing, setInstalling] = useState(false);
  const generation = link?.generation;

  const load = useCallback(async () => {
    try {
      setPlugins(await client.pluginsList());
      setLoadError(null);
    } catch (e) {
      setLoadError(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    if (availability === "linked" && supported) void load();
  }, [availability, supported, generation, load]);

  const toggle = async (p: PluginEntry) => {
    setBusyId(p.id);
    try {
      if (p.enabled) await client.pluginsDisable(p.id);
      else await client.pluginsEnable(p.id);
      toast.success(`${p.name} ${p.enabled ? "disabled" : "enabled"}.`);
    } catch (e) {
      toast.error(`Could not ${p.enabled ? "disable" : "enable"} ${p.name}: ${describeError(e)}`);
    } finally {
      setBusyId(null);
      await load();
    }
  };

  const uninstall = async (p: PluginEntry) => {
    setBusyId(p.id);
    try {
      await client.pluginsUninstall(p.id);
      toast.success(`${p.name} uninstalled.`);
    } catch (e) {
      toast.error(`Could not uninstall ${p.name}: ${describeError(e)}`);
    } finally {
      setBusyId(null);
      setConfirming(null);
      await load();
    }
  };

  const pathError = path !== "" && !isAbsolutePath(path) ? "Enter an absolute path, for example /Users/me/my-plugin." : null;

  const install = async () => {
    setInstalling(true);
    try {
      const r = await client.pluginsInstall(path, enableAfter);
      toast.success(`Installed ${r.name} ${r.version} (${r.files} files).`);
      setPath("");
    } catch (e) {
      toast.error(`Install failed: ${describeError(e)}`);
    } finally {
      setInstalling(false);
      await load();
    }
  };

  const browse = async () => {
    const p = await client.pickFolder();
    if (p) setPath(p);
  };

  if (!supported) {
    return <p className="card muted">This keyboard firmware does not support plugins.</p>;
  }

  return (
    <div className={styles.layout}>
      <section aria-labelledby="pl-list">
        <h2 id="pl-list">Installed on the keyboard</h2>
        {loadError ? (
          <div className="card" role="alert">
            <p className="error-text">Could not load plugins: {loadError}</p>
            <button type="button" className="btn" onClick={() => void load()}>Retry</button>
          </div>
        ) : plugins === null ? (
          <p className="muted" role="status">Loading plugins…</p>
        ) : plugins.length === 0 ? (
          <p className="card muted">No plugins installed. Install one from a folder below.</p>
        ) : (
          <ul className={styles.list} aria-label="Plugins">
            {plugins.map((p) => (
              <li key={p.id} className={`card ${styles.item}`}>
                <div className={styles.info}>
                  <strong>{p.name}</strong> <span className="muted">{p.version}</span>
                  {p.description ? <p className={styles.description}>{p.description}</p> : null}
                  <div className="mono muted">{p.id}</div>
                  <div className="row" style={{ marginTop: 6 }}>
                    <span className={`badge ${p.enabled ? "ok" : "off"}`}>{p.enabled ? "Enabled" : "Disabled"}</span>
                    {p.running ? <span className="badge ok">Running</span> : null}
                    {p.has_host && !p.host_loaded ? (
                      <span className="badge warn" title="This build of the service tracks host halves but does not run them yet.">
                        Host part not running
                      </span>
                    ) : null}
                  </div>
                </div>
                <div className="row">
                  <button type="button" className="btn" disabled={busyId === p.id} onClick={() => void toggle(p)} aria-label={`${p.enabled ? "Disable" : "Enable"} ${p.name}`}>
                    {p.enabled ? "Disable" : "Enable"}
                  </button>
                  <button type="button" className="btn quiet" disabled={busyId === p.id} onClick={() => setConfirming(p)} aria-label={`Uninstall ${p.name}`}>
                    Uninstall
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="card" aria-labelledby="pl-install">
        <h2 id="pl-install">Install from folder</h2>
        <div className="field">
          <label htmlFor="plugin-path">Plugin folder (absolute path)</label>
          <div className="row" style={{ flexWrap: "nowrap" }}>
            <input id="plugin-path" className="input mono" value={path} onChange={(e) => setPath(e.target.value)} placeholder="/Users/me/my-plugin" spellCheck={false} aria-invalid={pathError ? true : undefined} aria-describedby={pathError ? "plugin-path-err" : undefined} />
            <button type="button" className="btn" onClick={() => void browse()}>Browse…</button>
          </div>
          {pathError ? <span id="plugin-path-err" className="error-text">{pathError}</span> : null}
          <span className="hint">The folder must contain a manifest.json. Installing an existing id upgrades it.</span>
        </div>
        <div className="field">
          <Checkbox checked={enableAfter} onChange={setEnableAfter}>
            Enable after install
          </Checkbox>
        </div>
        <button type="button" className="btn primary" disabled={installing || path === "" || pathError !== null} onClick={() => void install()}>
          {installing ? "Installing…" : "Install"}
        </button>
      </section>

      {confirming ? (
        <ConfirmDialog title={`Uninstall ${confirming.name}?`} confirmLabel="Uninstall" busy={busyId === confirming.id} onCancel={() => setConfirming(null)} onConfirm={() => void uninstall(confirming)}>
          <p>This removes <span className="mono">{confirming.id}</span> and its files from the keyboard.</p>
        </ConfirmDialog>
      ) : null}
    </div>
  );
}

export function Plugins() {
  return (
    <>
      <PageHeader title="Plugins" />
      <DeviceGate>
        <PluginsBody />
      </DeviceGate>
    </>
  );
}
