import { useCallback, useEffect, useRef, useState } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { PageHeader } from "../../components/PageHeader";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { describeError, ServiceError } from "../../service/errors";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { useNotification } from "../../state/useNotification";
import { PROFILE_EXT } from "./client";
import styles from "./Computers.module.css";
import {
  baseName,
  folderName,
  groupedId,
  lastSyncedText,
  NAME_HINT,
  nameProblem,
  profileDetail,
  sortProfiles,
  syncPill,
} from "./logic";
import { SharedPanel } from "./SharedPanel";
import type { DeviceProfile, Profile } from "./types";

const LOADING_MS = 300;

function isProfile(p: unknown): p is Profile {
  return !!p && typeof p === "object" && typeof (p as Profile).host_id === "string" && Array.isArray((p as Profile).device_profiles);
}

function NameField({ profile, onSaved }: { profile: Profile; onSaved: (name: string) => void }) {
  const { client } = useService();
  const [draft, setDraft] = useState(profile.name);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const stored = useRef(profile.name);
  const escaped = useRef(false);
  const inflight = useRef(false);

  // Follow the service when the name changes elsewhere (notification, import) and we are not editing.
  useEffect(() => {
    stored.current = profile.name;
    if (!inflight.current) setDraft(profile.name);
  }, [profile.name]);

  const commit = async () => {
    if (escaped.current) {
      escaped.current = false;
      return;
    }
    if (inflight.current) return;
    const trimmed = draft.trim();
    if (trimmed === stored.current && !problem) {
      setDraft(stored.current);
      return;
    }
    const bad = nameProblem(draft);
    if (bad) {
      setProblem(bad);
      return;
    }
    if (trimmed === stored.current) {
      setProblem(null);
      return;
    }
    inflight.current = true;
    setSaving(true);
    setProblem(null);
    try {
      const r = await client.profileRename(trimmed);
      stored.current = r.name;
      setDraft(r.name);
      onSaved(r.name);
    } catch (e) {
      setProblem(`Could not rename: ${describeError(e)}`);
    } finally {
      inflight.current = false;
      setSaving(false);
    }
  };

  return (
    <div>
      <input
        id="computer-name"
        aria-label="Name"
        className={`input ${problem ? styles.nameInput + " " + styles.invalid : ""}`}
        value={draft}
        aria-invalid={problem ? true : undefined}
        aria-describedby="computer-name-hint"
        onChange={(e) => {
          setDraft(e.target.value);
          setProblem(null);
        }}
        onBlur={() => void commit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          else if (e.key === "Escape") {
            escaped.current = true;
            setDraft(stored.current);
            setProblem(null);
            e.currentTarget.blur();
            escaped.current = false;
          }
        }}
      />
      <p id="computer-name-hint" className={problem ? "error-text" : "hint"} role={problem ? "alert" : undefined} style={{ margin: "4px 0 0" }}>
        {problem ?? (saving ? "Saving…" : NAME_HINT)}
      </p>
    </div>
  );
}

function SyncRow({ profile, linked }: { profile: Profile; linked: boolean }) {
  const pill = syncPill(profile, linked);
  return (
    <>
      <dt>Sync</dt>
      <dd>
        <span className={`badge ${pill.tone === "none" ? "" : pill.tone}`} title={pill.title}>
          {pill.label}
        </span>
        {profile.error ? (
          <p className="hint" style={{ margin: "4px 0 0" }}>
            {profile.error.message}
          </p>
        ) : null}
      </dd>
      {profile.last_sync_ms !== null ? (
        <>
          <dt>Last synced</dt>
          <dd>{lastSyncedText(profile.last_sync_ms)}</dd>
        </>
      ) : null}
    </>
  );
}

function ThisComputer({ profile, linked, onSaved, onChanged }: { profile: Profile; linked: boolean; onSaved: (n: string) => void; onChanged: () => void }) {
  const { client } = useService();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [confirmImport, setConfirmImport] = useState<string | null>(null);

  const doExport = async () => {
    try {
      const path = await client.profilePickSavePath(`${profile.name}.${PROFILE_EXT}`);
      if (!path) return;
      setBusy(true);
      await client.profileExport(path);
      const folder = folderName(path);
      toast.success(`Exported the ${profile.name} profile${folder ? ` to ${folder}` : ""}`);
    } catch (e) {
      toast.error(`Could not export: ${describeError(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const pickImport = async () => {
    try {
      const path = await client.profilePickImportFile();
      if (path) setConfirmImport(path);
    } catch (e) {
      toast.error(`Could not import: ${describeError(e)}`);
    }
  };

  const doImport = async () => {
    const path = confirmImport;
    if (!path) return;
    setBusy(true);
    try {
      await client.profileImport(path);
      toast.success(`Imported the profile from “${baseName(path)}”`);
      setConfirmImport(null);
      onChanged();
    } catch (e) {
      setConfirmImport(null);
      if (e instanceof ServiceError && e.code === -32602 && (e.data as { reason?: string } | undefined)?.reason === "not_a_profile") {
        toast.error(`“${baseName(path)}” is not a MASS80 profile.`);
      } else if (e instanceof ServiceError && e.code === -32602 && (e.data as { reason?: string } | undefined)?.reason === "part") {
        const errs = (e.data as { errors?: { part: string; message: string }[] }).errors ?? [];
        toast.error(`Could not import: ${errs.map((x) => `${x.part}: ${x.message}`).join("; ") || describeError(e)}`);
      } else {
        toast.error(`Could not import: ${describeError(e)}`);
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className={`card ${styles.panel}`} aria-labelledby="this-h">
      <div className={styles.panelHead}>
        <h2 id="this-h">This computer</h2>
        <span className={`badge ${linked ? "ok" : "off"}`}>{linked ? "Connected now" : "Not connected"}</span>
      </div>
      <dl className={styles.kv}>
        <dt>
          <label htmlFor="computer-name">Name</label>
        </dt>
        <dd>
          <NameField profile={profile} onSaved={onSaved} />
        </dd>
        <SyncRow profile={profile} linked={linked} />
        <dt>Profile ID</dt>
        <dd className="mono" title={profile.host_id}>
          {groupedId(profile.host_id)}
        </dd>
      </dl>
      <div className={styles.actions}>
        <button type="button" className="btn" disabled={busy} onClick={() => void doExport()}>
          Export profile
        </button>
        <button type="button" className="btn" disabled={busy} onClick={() => void pickImport()}>
          Import profile
        </button>
      </div>
      {confirmImport ? (
        <ConfirmDialog title={`Replace the ${profile.name} profile?`} confirmLabel="Replace" busy={busy} onConfirm={() => void doImport()} onCancel={() => setConfirmImport(null)}>
          <p>
            “{baseName(confirmImport)}” replaces the Quick Actions and settings of this computer. This cannot be undone.
          </p>
        </ConfirmDialog>
      ) : null}
    </section>
  );
}

function OnKeyboard({ profile, linked, onChanged }: { profile: Profile; linked: boolean; onChanged: () => void }) {
  const { client } = useService();
  const toast = useToast();
  const [confirm, setConfirm] = useState<DeviceProfile | null>(null);
  const [busy, setBusy] = useState(false);
  const rows = sortProfiles(profile.device_profiles, profile.host_id);
  const activeId = profile.active_on_device?.host_id ?? null;

  const forget = async () => {
    const target = confirm;
    if (!target) return;
    setBusy(true);
    try {
      await client.profileForgetOnDevice(target.host_id);
      toast.success(`Forgot ${target.name}`);
      onChanged();
    } catch (e) {
      toast.error(`Could not forget ${target.name}: ${describeError(e)}`);
    } finally {
      setBusy(false);
      setConfirm(null);
    }
  };

  return (
    <section className={`card ${styles.panel}`} aria-labelledby="kbd-h">
      <div className={styles.panelHead}>
        <h2 id="kbd-h">On the keyboard</h2>
      </div>
      <p className="desc" style={{ color: "var(--m80-muted)" }}>
        The keyboard keeps one profile per computer. A forgotten one comes back when that computer connects.
      </p>
      {!linked ? (
        <p className="hint" role="status">
          As the keyboard reported it last.
        </p>
      ) : null}
      {rows.length === 0 ? (
        <p className="muted">The keyboard has not reported its profiles yet.</p>
      ) : (
        <ul className={styles.list} aria-label="Profiles on the keyboard">
          {rows.map((d) => {
            const own = d.host_id === profile.host_id;
            const inUse = d.host_id === activeId;
            return (
              <li key={d.host_id} className={styles.item}>
                <div className={styles.itemText}>
                  <span className={styles.itemName}>{d.name}</span>
                  <span className={styles.itemDetail}>{profileDetail(d, own, inUse)}</span>
                </div>
                {inUse ? <span className="badge ok">In use</span> : null}
                {own ? null : (
                  <button
                    type="button"
                    className="btn"
                    disabled={!linked}
                    title={linked ? undefined : "Connect the keyboard to forget a profile."}
                    aria-label={`Forget ${d.name}`}
                    onClick={() => setConfirm(d)}
                  >
                    Forget
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {confirm ? (
        <ConfirmDialog title={`Forget “${confirm.name}”?`} confirmLabel="Forget" busy={busy} onConfirm={() => void forget()} onCancel={() => setConfirm(null)}>
          <p>The keyboard deletes this computer’s profile. It comes back when that computer connects.</p>
        </ConfirmDialog>
      ) : null}
    </section>
  );
}

function ProfileBody() {
  const { client, availability } = useService();
  const [profile, setProfile] = useState<Profile | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  const linked = availability === "linked";

  const load = useCallback(async () => {
    try {
      setProfile(await client.profileGet());
      setError(null);
    } catch (e) {
      setError(describeError(e));
    }
  }, [client]);

  useEffect(() => {
    void load();
  }, [load]);

  // The link state decides "In sync" / "Updates when connected": refresh when it changes.
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    void load();
  }, [linked, load]);

  useNotification("profile", (p) => {
    if (isProfile(p)) {
      setProfile(p);
      setError(null);
    }
  });

  useEffect(() => {
    const t = setTimeout(() => setSlow(true), LOADING_MS);
    return () => clearTimeout(t);
  }, []);

  if (error && !profile) {
    return (
      <div className="card" role="alert">
        <p className="error-text">Could not load: {error}</p>
        <button type="button" className="btn" onClick={() => void load()}>
          Retry
        </button>
      </div>
    );
  }

  if (!profile) {
    return (
      <div className={styles.layout}>
        <div className={styles.col}>
          <section className="card" aria-label="This computer">
            <h2>This computer</h2>
            {slow ? <p className="muted" role="status">Loading…</p> : null}
          </section>
          <section className="card" aria-label="On the keyboard">
            <h2>On the keyboard</h2>
            {slow ? <p className="muted">Loading…</p> : null}
          </section>
        </div>
        <div className={styles.col}>
          <section className="card" aria-label="What is shared">
            <h2>What is shared</h2>
            {slow ? <p className="muted">Loading…</p> : null}
          </section>
        </div>
      </div>
    );
  }

  const setName = (name: string) => setProfile((p) => (p ? { ...p, name } : p));
  return (
    <div className={styles.layout}>
      <div className={styles.col}>
        <ThisComputer profile={profile} linked={linked} onSaved={setName} onChanged={() => void load()} />
        <OnKeyboard profile={profile} linked={linked} onChanged={() => void load()} />
      </div>
      <div className={styles.col}>
        <SharedPanel computerName={profile.name} />
      </div>
    </div>
  );
}

/** The Computers page. Works without a keyboard: only the service must be up. */
export function ProfileScreen() {
  const { availability } = useService();
  return (
    <>
      <PageHeader title="Computers" />
      <p className={styles.lede}>Each computer keeps its own Quick Actions and plugins. Choose what else they share.</p>
      {availability === "connecting" ? <ConnectingState /> : availability === "service-down" ? <ServiceDownState /> : <ProfileBody />}
    </>
  );
}
