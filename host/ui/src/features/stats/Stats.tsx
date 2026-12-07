import { useCallback, useEffect, useRef, useState, type DragEvent } from "react";
import { Icon } from "../../components/Icon";
import { PageHeader } from "../../components/PageHeader";
import { Panel } from "../../components/Panel";
import { SegmentedControl } from "../../components/SegmentedControl";
import { CoreStrip, NetworkCard, StatCard as StatCardView, type RateValue, type StatHue, type StatState } from "../../components/StatCard";
import { ConnectingState, ServiceDownState } from "../../components/States";
import { Switch } from "../../components/Switch";
import { Tooltip } from "../../components/Tooltip";
import { Note } from "../../lifecycle/Parts";
import { ServiceError, describeError } from "../../service/errors";
import { DASH, formatMemory, percentFromTenths, ratio } from "../../service/units";
import type { StatsSnapshot } from "../../service/types";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import { DEFAULT_LAYOUT, INTERVALS_MS, MAX_SHOWN, STAT_IDS, type StatId, type StatsLayout } from "./types";
import styles from "./Stats.module.css";

export const SAVED_PILL_MS = 2000;
/** A sample is stale after this many intervals without one, and at least `STALE_MIN_MS`. */
export const STALE_FACTOR = 3;
export const STALE_MIN_MS = 3000;

/** The desktop app uses the full stat names (design/screens/desktop/stats.md "Naming rule"). */
export const STAT_NAME: Record<StatId, string> = {
  cpu: "CPU",
  gpu: "GPU active",
  mem: "Memory",
  net: "Network",
  cpu_temp: "CPU temperature",
  gpu_mem: "GPU memory",
  gpu_temp: "GPU temperature",
};
const STAT_HUE: Record<StatId, string | undefined> = {
  cpu: styles.hueBlue,
  gpu: styles.huePurple,
  mem: styles.hueGreen,
  net: styles.hueOrange,
  cpu_temp: styles.hueRed,
  gpu_mem: styles.huePurple,
  gpu_temp: styles.hueRed,
};
/** The snapshot keys a stat reads (`docs/contracts/gaps1/README.md` "Stat ids"). */
const STAT_KEYS: Record<StatId, (keyof StatsSnapshot)[]> = {
  cpu: ["cpu"],
  gpu: ["gpu"],
  mem: ["mem_used", "mem_total"],
  net: ["net_up", "net_down"],
  cpu_temp: ["cpu_temp"],
  gpu_mem: ["gpu_mem_used", "gpu_mem_total"],
  gpu_temp: ["gpu_temp"],
};

const has = (v: unknown): v is number => typeof v === "number" && Number.isFinite(v);
/** A stat with none of its values in a sample the service sent is absent on this computer. */
const isAbsent = (id: StatId, s: StatsSnapshot | null): boolean => s !== null && !STAT_KEYS[id].some((k) => has(s[k]));

const HUE_NAME: Record<StatId, StatHue> = {
  cpu: "blue",
  gpu: "purple",
  mem: "green",
  net: "orange",
  cpu_temp: "red",
  gpu_mem: "purple",
  gpu_temp: "red",
};

/** At most four characters: one decimal while that fits ("7.9", "12.5" is "12"), else whole ("100"). */
const fit = (n: number, decimals = 1): string => {
  const one = n.toFixed(decimals);
  return one.length <= 4 && Math.abs(n) < 10 ? one : String(Math.round(n));
};
/** "12" from protocol tenths of a percent; "7.9" below 10. */
const percentText = (tenths: number | null | undefined): string => (has(tenths) ? fit(tenths / 10) : DASH);
const tempText = (tenths: number | null | undefined): string => (has(tenths) ? String(Math.round(tenths / 10)) : DASH);
/** Memory in GB (binary, as the keyboard writes it) from MiB: value and unit apart, at most four characters. */
function memParts(mib: number | null | undefined): { value: string; unit: string } | null {
  if (!has(mib)) return null;
  const [num, unit] = formatMemory(mib * 1024 * 1024).split(" ") as [string, string];
  return { value: num.length > 4 ? String(Math.round(Number(num))) : num, unit };
}
/** A rate from bytes per second: B/s, KB/s, MB/s or GB/s, whichever keeps it within four characters. */
function rateParts(bytes: number | null | undefined): RateValue | null {
  if (!has(bytes)) return null;
  const units = ["B/s", "KB/s", "MB/s", "GB/s"];
  let n = Math.max(0, bytes);
  let i = 0;
  while (i < units.length - 1 && Math.round(n) >= 1000) {
    n /= 1000;
    i++;
  }
  return { value: i === 0 ? String(Math.round(n)) : fit(n), unit: units[i]! };
}
const rateWords = (v: RateValue | null) => (v ? `${v.value} ${v.unit}` : "not available");
const ghz = (mhz: number | null | undefined) => (has(mhz) ? (mhz / 1000).toFixed(2) : null);

const frac = (v: number | null | undefined, of = 100) => (has(v) ? Math.min(1, Math.max(0, v / of)) : null);

function StatCard({ id, s, stale, first }: { id: StatId; s: StatsSnapshot; stale: number | null; first: boolean }) {
  const absent = isAbsent(id, s);
  const state: StatState = absent ? "absent" : stale !== null ? "stale" : "live";
  const label = STAT_NAME[id];
  const hue = HUE_NAME[id];
  const common = { label, hue, state, staleSeconds: stale, first };
  const gone = `${label}, not available`;
  const staleLead = (v: string) => (state === "stale" ? `${label}, no data for ${stale ?? 0} seconds, last ${v}` : null);
  switch (id) {
    case "cpu": {
      const clock = ghz(s.cpu_mhz);
      const temp = tempText(s.cpu_temp);
      const said = `${label}, ${percentText(s.cpu)} percent, ${clock ?? "no"} gigahertz, ${temp} degrees`;
      return (
        <StatCardView
          {...common}
          value={percentText(s.cpu)}
          unit="%"
          note={`${clock ?? DASH} GHZ · ${temp === DASH ? DASH : `${temp}°C`}`}
          fraction={frac(percentFromTenths(s.cpu))}
          summary={absent ? gone : (staleLead(`${percentText(s.cpu)} percent`) ?? said)}
        />
      );
    }
    case "gpu": {
      const temp = tempText(s.gpu_temp);
      return (
        <StatCardView
          {...common}
          value={percentText(s.gpu)}
          unit="%"
          note={`TEMP ${temp === DASH ? DASH : `${temp}°C`}`}
          fraction={frac(percentFromTenths(s.gpu))}
          summary={absent ? gone : (staleLead(`${percentText(s.gpu)} percent`) ?? `${label}, ${percentText(s.gpu)} percent, ${temp} degrees`)}
        />
      );
    }
    case "mem":
    case "gpu_mem": {
      const used = id === "mem" ? s.mem_used : s.gpu_mem_used;
      const total = id === "mem" ? s.mem_total : s.gpu_mem_total;
      const u = memParts(used);
      const t = memParts(total);
      return (
        <StatCardView
          {...common}
          value={u?.value ?? DASH}
          unit={u?.unit}
          note={t ? `OF ${t.value.replace(/\.0$/, "")} ${t.unit}` : `OF ${DASH}`}
          fraction={ratio(used, total)}
          summary={absent ? gone : (staleLead(u ? `${u.value} ${u.unit}` : "unknown") ?? `${label}, ${u ? `${u.value} ${u.unit}` : "not available"}${t ? ` of ${t.value} ${t.unit}` : ""}`)}
        />
      );
    }
    case "net": {
      const up = rateParts(s.net_up);
      const down = rateParts(s.net_down);
      return (
        <NetworkCard
          label={label}
          state={state}
          staleSeconds={stale}
          first={first}
          up={up}
          down={down}
          summary={absent ? gone : (staleLead(`up ${rateWords(up)}, down ${rateWords(down)}`) ?? `${label}, up ${rateWords(up)}, down ${rateWords(down)}`)}
        />
      );
    }
    case "cpu_temp":
    case "gpu_temp": {
      const t = id === "cpu_temp" ? s.cpu_temp : s.gpu_temp;
      const v = tempText(t);
      return (
        <StatCardView
          {...common}
          value={v}
          unit="°C"
          fraction={frac(has(t) ? t / 10 : null)}
          summary={absent ? gone : (staleLead(`${v} degrees`) ?? `${label}, ${v} degrees`)}
        />
      );
    }
  }
}

/** Seconds since the last sample once it counts as stale (3 x the interval, at least 3 s); null while it is fresh. */
function useStale(stats: StatsSnapshot | null, intervalMs: number | undefined): number | null {
  const arrived = useRef<number>(Date.now());
  const last = useRef<StatsSnapshot | null>(stats);
  if (last.current !== stats) {
    last.current = stats;
    arrived.current = Date.now();
  }
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, []);
  const limit = Math.max(STALE_FACTOR * (intervalMs ?? 1000), STALE_MIN_MS);
  const age = now - arrived.current;
  return stats !== null && age >= limit ? Math.floor(age / 1000) : null;
}

// ---------------------------------------------------------------------------------------------

type Save = "idle" | "saving" | "saved";

const reasonOf = (e: unknown) => (e instanceof ServiceError && e.kind === "rpc" && e.code === -32602 ? e.message : describeError(e));

function ShownPanel({ stats, onShown }: { stats: StatsSnapshot | null; onShown: (shown: StatId[]) => void }) {
  const { client } = useService();
  const toast = useToast();
  const [layout, setLayout] = useState<StatsLayout>(DEFAULT_LAYOUT);
  const [rest, setRest] = useState<StatId[]>(() => STAT_IDS.filter((s) => !DEFAULT_LAYOUT.shown.includes(s)));
  const [state, setState] = useState<"loading" | "ok" | "missing" | "error">("loading");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [save, setSave] = useState<Save>("idle");
  const [drag, setDrag] = useState<{ id: StatId; from: "shown" | "rest" } | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const alive = useRef(true);
  const chain = useRef<Promise<void>>(Promise.resolve());
  const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const current = useRef({ layout, rest });
  current.current = { layout, rest };

  // The Live panel follows `shown`.
  const shownKey = layout.shown.join(",");
  useEffect(() => onShown(layout.shown), [shownKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const load = useCallback(async () => {
    setLoadError(null);
    setState("loading");
    try {
      const l = await client.statsLayoutGet();
      if (!alive.current) return;
      setLayout(l);
      setRest(STAT_IDS.filter((s) => !l.shown.includes(s)));
      setState("ok");
    } catch (e) {
      if (!alive.current) return;
      if (e instanceof ServiceError && e.code === -32601) setState("missing");
      else {
        setLoadError(describeError(e));
        setState("error");
      }
    }
  }, [client]);

  useEffect(() => {
    alive.current = true;
    void load();
    return () => {
      alive.current = false;
      if (savedTimer.current) clearTimeout(savedTimer.current);
    };
  }, [load]);

  /** Applies a change at once on screen and saves it; a refusal puts the stored layout back. */
  const commit = (change: Partial<StatsLayout>, nextRest?: StatId[]) => {
    const before = current.current;
    setLayout({ ...before.layout, ...change });
    if (nextRest) setRest(nextRest);
    setSave("saving");
    chain.current = chain.current.then(async () => {
      try {
        const saved = await client.statsLayoutSet(change);
        if (!alive.current) return;
        setLayout(saved);
        setSave("saved");
        if (savedTimer.current) clearTimeout(savedTimer.current);
        savedTimer.current = setTimeout(() => alive.current && setSave((s) => (s === "saved" ? "idle" : s)), SAVED_PILL_MS);
      } catch (e) {
        if (!alive.current) return;
        setLayout(before.layout);
        setRest(before.rest);
        setSave("idle");
        toast.error(`Could not save Stats: ${reasonOf(e)}`);
      }
    });
  };

  const editable = state === "ok";
  const blocked = state === "missing" ? "Not available yet" : undefined;
  const { shown } = layout;

  const turnOff = (id: StatId) => {
    if (shown.length <= 1) return;
    commit({ shown: shown.filter((s) => s !== id) }, [id, ...rest]);
  };
  const turnOn = (id: StatId) => {
    if (shown.length >= MAX_SHOWN) return;
    commit({ shown: [...shown, id] }, rest.filter((s) => s !== id));
  };
  /** Puts `id` at position `index` of the shown list. A fifth stat is refused: the row stays where it was. */
  const place = (id: StatId, index: number) => {
    if (shown.includes(id)) {
      const without = shown.filter((s) => s !== id);
      const at = Math.min(index > shown.indexOf(id) ? index - 1 : index, without.length);
      const next = [...without.slice(0, at), id, ...without.slice(at)];
      if (next.join() !== shown.join()) commit({ shown: next });
    } else if (shown.length < MAX_SHOWN) {
      commit({ shown: [...shown.slice(0, index), id, ...shown.slice(index)] }, rest.filter((s) => s !== id));
    }
  };
  const nudge = (id: StatId, delta: number) => {
    const i = shown.indexOf(id);
    const j = i + delta;
    if (i < 0 || j < 0 || j >= shown.length) return;
    const next = [...shown];
    [next[i], next[j]] = [next[j]!, next[i]!];
    commit({ shown: next });
  };

  const startDrag = (id: StatId, from: "shown" | "rest") => (e: DragEvent) => {
    if (!editable) return;
    setDrag({ id, from });
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", id);
  };
  const endDrag = () => {
    setDrag(null);
    setOver(null);
  };
  const overRow = (index: number) => (e: DragEvent) => {
    if (!drag) return;
    e.preventDefault();
    e.stopPropagation();
    e.dataTransfer.dropEffect = "move";
    if (over !== index) setOver(index);
  };
  const dropRow = (index: number) => (e: DragEvent) => {
    if (!drag) return;
    e.preventDefault();
    e.stopPropagation();
    const d = drag;
    endDrag();
    place(d.id, index);
  };
  const dropRest = (e: DragEvent) => {
    if (!drag) return;
    e.preventDefault();
    const d = drag;
    endDrag();
    if (d.from === "shown") turnOff(d.id);
  };

  const sw = (id: StatId, on: boolean) => {
    const lastOne = on && shown.length <= 1;
    const full = !on && shown.length >= MAX_SHOWN;
    const tip = blocked ?? (lastOne ? "Keep at least one stat" : full ? "Turn another stat off first." : undefined);
    const refused = !editable || lastOne || full;
    return (
      <Tooltip text={tip}>
        <Switch
          aria-label={`Show ${STAT_NAME[id]} on the keyboard`}
          checked={on}
          refused={refused}
          onChange={() => {
            if (on) turnOff(id);
            else turnOn(id);
          }}
        />
      </Tooltip>
    );
  };

  const gpuTemp = stats !== null && has(stats.gpu_temp);
  const savePill = (
    <span className={styles.muted} role="status" aria-live="polite">
      {save === "saving" ? "Saving…" : save === "saved" ? "Saved" : ""}
    </span>
  );

  return (
    <Panel title="Shown on the keyboard" id="st-shown" right={savePill} description="The Stats screen has room for four. Drag to change the order.">
      {state === "error" ? (
        <div role="alert">
          <p className="error-text">Could not load which stats the keyboard shows: {loadError}</p>
          <button type="button" className="btn" onClick={() => void load()}>
            Retry
          </button>
        </div>
      ) : (
        <>
          <ul
            className={styles.list}
            aria-label="Shown on the keyboard"
            onDragOver={(e) => {
              if (drag) {
                e.preventDefault();
                if (over !== shown.length) setOver(shown.length);
              }
            }}
            onDrop={dropRow(shown.length)}
          >
            {shown.map((id, i) => (
              <li
                key={id}
                className={`${styles.row} ${STAT_HUE[id] ?? ""} ${over === i && drag ? styles.dropBefore : ""} ${drag?.id === id ? styles.dragging : ""}`}
                draggable={editable}
                onDragStart={startDrag(id, "shown")}
                onDragEnd={endDrag}
                onDragOver={overRow(i)}
                onDrop={dropRow(i)}
              >
                <span className={styles.position} aria-hidden="true">{i + 1}</span>
                <Tooltip text={blocked}>
                  <button
                    type="button"
                    className={styles.handle}
                    aria-label={`Move ${STAT_NAME[id]}`}
                    aria-disabled={!editable ? true : undefined}
                    onKeyDown={(e) => {
                      if (!editable) return;
                      if (e.key === "ArrowUp" || e.key === "ArrowDown") {
                        e.preventDefault();
                        nudge(id, e.key === "ArrowUp" ? -1 : 1);
                      }
                    }}
                  >
                    <Icon name="grip" size={16} />
                  </button>
                </Tooltip>
                <span className={styles.hue} aria-hidden="true" />
                <span className={styles.name} data-testid="stat-name">{STAT_NAME[id]}</span>
                {sw(id, true)}
              </li>
            ))}
          </ul>

          <div onDragOver={(e) => drag && drag.from === "shown" && e.preventDefault()} onDrop={dropRest}>
            <p className={styles.sectionLabel}>Not shown</p>
            <ul className={styles.list} aria-label="Not shown">
              {rest.map((id) => {
                const absent = isAbsent(id, stats);
                return (
                  <li
                    key={id}
                    className={`${styles.row} ${STAT_HUE[id] ?? ""} ${styles.dim}`}
                    draggable={editable && !absent}
                    onDragStart={startDrag(id, "rest")}
                    onDragEnd={endDrag}
                  >
                    <span className={styles.position} aria-hidden="true" />
                    <span className={styles.handle} aria-hidden="true"><Icon name="grip" size={16} /></span>
                    <span className={styles.hue} aria-hidden="true" />
                    <span className={styles.name} data-testid="stat-name">{STAT_NAME[id]}</span>
                    {absent ? <span className={styles.muted}>Not available</span> : sw(id, false)}
                  </li>
                );
              })}
            </ul>
          </div>

          <div className={styles.every}>
            <span id="st-every">Update every</span>
            <SegmentedControl
              aria-labelledby="st-every"
              options={INTERVALS_MS.map((ms) => ({ value: ms, label: `${ms / 1000} s` }))}
              value={layout.interval_ms}
              refused={!editable}
              reason={blocked}
              onChange={(ms) => commit({ interval_ms: ms })}
            />
          </div>

          <Note boxed>
            <strong>GPU active</strong> is the share of time the GPU was busy. It is not load and not memory use.
            {gpuTemp ? "" : " This computer reports no GPU temperature, so the note reads TEMP —."}
          </Note>
        </>
      )}
    </Panel>
  );
}

// ---------------------------------------------------------------------------------------------

function LivePanels({ shown, linked }: { shown: StatId[]; linked: boolean }) {
  const { stats, status, client } = useService();
  const stream = status?.stats_stream;
  const stale = useStale(stats, stream?.interval_ms);
  const [computer, setComputer] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    void client.themeProfileName().then((n) => live && setComputer(n));
    return () => {
      live = false;
    };
  }, [client]);

  /** What stands in place of the values: no keyboard, no stream, or no sample yet. */
  const wait: { text: string; status?: true } | null = !linked
    ? { text: "Stats are sent while the keyboard is connected." }
    : stream && !stream.active
      ? { text: "The keyboard has not asked for stats yet. They appear here when it does." }
      : !stats
        ? { text: "Waiting for the first sample…", status: true }
        : null;
  const line = wait ? (
    <p className={styles.line} role={wait.status ? "status" : undefined}>
      {wait.text}
    </p>
  ) : null;
  const cores = stats?.cpu_cores ?? null;

  const pill =
    linked && stream?.active ? (
      stale !== null ? (
        <span className={styles.pill}>
          <span className={`${styles.dot} ${styles.dotWarn}`} aria-hidden="true" />
          No data for {stale} s
        </span>
      ) : (
        <span className={styles.pill}>
          <span className={styles.dot} aria-hidden="true" />
          Updating every {stream.interval_ms / 1000} s
        </span>
      )
    ) : null;

  return (
    <>
      <Panel title={computer ? `Live from ${computer}` : "Live values"} id="st-live" right={pill}>
        {line ?? (
          <div className={styles.cards}>
            {shown.map((id, i) => (
              <StatCard key={id} id={id} s={stats!} stale={stale} first={i === 0} />
            ))}
          </div>
        )}
      </Panel>

      <Panel
        title="CPU cores"
        id="st-cores"
        right={!wait && cores && cores.length > 0 ? <span className={styles.muted}>{cores.length} cores · same scale as CPU</span> : null}
      >
        {wait ? (
          <p className={styles.line}>{linked ? "Per-core values appear with the first sample." : wait.text}</p>
        ) : cores && cores.length > 0 ? (
          <CoreStrip cores={cores.map((c) => Math.round(c / 10))} stale={stale !== null} />
        ) : (
          <p className="muted">This computer reports no per-core values.</p>
        )}
      </Panel>
    </>
  );
}

function StatsBody({ linked }: { linked: boolean }) {
  const { stats } = useService();
  const [shown, setShown] = useState<StatId[]>(DEFAULT_LAYOUT.shown);
  return (
    <div className={styles.page}>
      <div className={styles.col}>
        <LivePanels shown={shown} linked={linked} />
      </div>
      <ShownPanel stats={stats} onShown={setShown} />
    </div>
  );
}

export function Stats() {
  const { availability } = useService();
  if (availability === "service-down" || availability === "connecting") {
    return (
      <>
        <PageHeader title="Stats" />
        {availability === "service-down" ? <ServiceDownState /> : <ConnectingState />}
      </>
    );
  }
  // No keyboard: the live values wait, but the layout stays editable (it reaches the keyboard with its profile).
  return (
    <>
      <PageHeader title="Stats" />
      <StatsBody linked={availability === "linked"} />
    </>
  );
}
