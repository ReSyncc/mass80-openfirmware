import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useFwOptional } from "../fw/context";
import { T as FW } from "../fw/strings";
import { Btn } from "../lifecycle/Parts";
import { toastReason } from "../lifecycle/ProblemBanners";
import type { DevicesList, LinkStatus, SerialPortEntry } from "../service/types";
import { useService } from "../state/ServiceProvider";
import { useToast } from "../state/Toasts";
import { Icon } from "./Icon";
import styles from "./States.module.css";

/** The hero tile of an empty state: 56 px, `surface-2`, a 28 px glyph (empty-state.md). */
function Hero({ glyph }: { glyph: string }) {
  return (
    <span className={styles.hero}>
      <Icon name={glyph} size={28} />
    </span>
  );
}

export { ConnectingLine as ConnectingState, ServiceBody as ServiceDownState } from "../lifecycle/ServiceBody";

/** The last four hex digits of a device id, upper case. */
const shortId = (id: string) => id.slice(-4).toUpperCase();

/**
 * The page-form state fills the space under the page header and the problem banners and centres in it, with 32 px of
 * extra bottom padding (empty-state.md; `state-port-busy`: "centred in the space left under them"). The space is the
 * window's height from the state's own top, so it follows the banners above it.
 */
function useFillBelow() {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const fit = () => {
      el.style.minHeight = "0px";
      const top = el.getBoundingClientRect().top + (el.parentElement?.scrollTop ?? 0);
      // 24 px of content padding under the body
      el.style.minHeight = `${Math.max(0, window.innerHeight - top - 24)}px`;
    };
    fit();
    window.addEventListener("resize", fit);
    const main = el.parentElement;
    const ro = typeof ResizeObserver === "undefined" || !main ? null : new ResizeObserver(fit);
    // The banners above it appear and leave: refit when the element before it changes size.
    const prev = el.previousElementSibling;
    if (ro && prev) ro.observe(prev);
    return () => {
      window.removeEventListener("resize", fit);
      ro?.disconnect();
    };
  }, []);
  return ref;
}

const CHECKS = [
  "Plug the keyboard in with a USB cable that carries data. Some cables only charge.",
  "Use a port on the computer itself, not a hub or a display.",
  "If the keyboard screen says Safe mode, open Device to see what to do.",
];

const usbEndpoint = (endpoint: string) => endpoint === "" || endpoint.startsWith("auto") || endpoint.startsWith("serial");

/** "Looking for the keyboard on USB · next try in 4 s (attempt 3)": the countdown follows the clock once a second. */
function useStatusLines(link: LinkStatus | null): string[] {
  const [left, setLeft] = useState<number | null>(null);
  const retryMs = link?.state === "waiting" ? (link.retry_in_ms ?? null) : null;
  useEffect(() => {
    if (retryMs === null) {
      setLeft(null);
      return;
    }
    let s = Math.max(1, Math.ceil(retryMs / 1000));
    setLeft(s);
    const t = setInterval(() => {
      s = Math.max(0, s - 1);
      setLeft(s);
    }, 1000);
    return () => clearInterval(t);
  }, [retryMs, link?.attempt, link?.last_error]);

  const where = link && !usbEndpoint(link.endpoint) ? link.endpoint : "USB";
  const err = link?.last_error ?? null;
  // A keyboard that answered but cannot be used (-32003 or a protocol mismatch): the status line says so.
  if (err && /protocol|incompatible|max_frame|-32003/i.test(err)) return [`Found a keyboard the service cannot use: ${err}`];
  let first = `Looking for the keyboard on ${where}`;
  if (left !== null && link?.state === "waiting") {
    first += ` · next try in ${left} s${link.attempt ? ` (attempt ${link.attempt})` : ""}`;
  }
  return err ? [first, `Last try: ${err}`] : [first];
}

const roleOf = (p: SerialPortEntry) => p.role ?? (p.matches ? "keyboard" : "other");

function PortRow({
  port,
  keyboards,
  selected,
  choosing,
  canChoose,
  onChoose,
}: {
  port: SerialPortEntry;
  keyboards: number;
  selected: string | null;
  choosing: string | null;
  canChoose: boolean;
  onChoose: (id: string) => void;
}) {
  const role = roleOf(port);
  const kind = role === "keyboard" ? "MASS80 keyboard" : role === "chip_port" ? "Keyboard in safe mode or flash mode" : "Other device";
  const dot = role === "keyboard" ? styles.ok : role === "chip_port" ? styles.warn : styles.off;
  const id = role === "keyboard" ? (port.device_id ?? null) : null;
  const detail =
    role === "keyboard" ? (
      id ? (
        <>
          ID <span className={styles.mono}>{shortId(id)}</span>
        </>
      ) : null
    ) : (
      port.product
    );
  // The end slot, keyboard rows only, while two or more keyboards are listed.
  const several = keyboards >= 2 && id !== null && canChoose;
  return (
    <li className={styles.port}>
      <div className={styles.portText}>
        <span className={styles.portPath} title={port.path}>
          {port.path}
        </span>
        <span className={styles.portKind}>
          <span className={`${styles.dot} ${dot}`} aria-hidden="true" />
          <span className={styles.kind}>{kind}</span>
          {detail ? (
            <>
              <span className={styles.sep}> · </span>
              <span className={styles.detail}>{detail}</span>
            </>
          ) : null}
        </span>
      </div>
      {several ? (
        selected === id ? (
          <span className={styles.pill}>In use</span>
        ) : (
          <Btn small disabled={choosing !== null} onClick={() => onChoose(id)}>
            {choosing === id ? "Choosing…" : "Use this one"}
          </Btn>
        )
      ) : null}
    </li>
  );
}

/** The USB port list (states.md "USB port list"). */
function PortList({ list, onChoose, choosing }: { list: DevicesList; onChoose: (id: string) => void; choosing: string | null }) {
  const keyboards = list.ports.filter((p) => roleOf(p) === "keyboard").length;
  // A fixed endpoint in the configuration has no keyboard to choose: no buttons.
  const canChoose = list.endpoint.startsWith("auto");
  return (
    <>
      {list.ports.length === 0 ? (
        <p className={styles.noPorts}>No serial ports found.</p>
      ) : (
        <ul className={styles.ports} aria-label="Serial ports">
          {list.ports.map((p) => (
            <PortRow key={p.path} port={p} keyboards={keyboards} selected={list.selected ?? null} choosing={choosing} canChoose={canChoose} onChoose={onChoose} />
          ))}
        </ul>
      )}
      <p className={styles.caption}>
        Looking for USB ID {list.usb_filter}
        {list.usb_product ? ` named “${list.usb_product}”` : ""}.
      </p>
    </>
  );
}

/** No keyboard: the checklist, "Check USB ports", the status line and, after a check, the port list (states.md). */
export function NoDeviceState({ link }: { link: LinkStatus | null }) {
  const { client } = useService();
  const toast = useToast();
  const [ports, setPorts] = useState<DevicesList | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [choosing, setChoosing] = useState<string | null>(null);
  const fill = useFillBelow();
  const lines = useStatusLines(link);
  const fw = useFwOptional();
  const recovery = !!fw?.status?.recovery;

  const read = async () => {
    setBusy(true);
    setErr(null);
    try {
      setPorts(await client.devicesList());
    } catch (e) {
      setErr(`Could not list USB ports: ${toastReason(e)}.`);
    } finally {
      setBusy(false);
    }
  };

  const choose = async (id: string) => {
    setChoosing(id);
    try {
      await client.devicesSelect(id);
      setPorts(await client.devicesList());
    } catch (e) {
      toast.error(`Could not choose the keyboard: ${toastReason(e)}`);
    } finally {
      setChoosing(null);
    }
  };

  return (
    <div ref={fill} className={styles.page}>
      <section className={styles.state} aria-labelledby="no-dev">
        <Hero glyph="usb" />
        <h2 id="no-dev">No keyboard found</h2>
        <p>The MASS80 service is running but cannot see the keyboard. Check these, in order:</p>
        <ol className={styles.steps}>
          {CHECKS.map((text, i) => (
            <li key={text}>
              <span className={styles.num} aria-hidden="true">
                {i + 1}
              </span>
              <span>{text}</span>
            </li>
          ))}
        </ol>
        <div className={styles.actions}>
          {recovery ? (
            // Recovery only (states.md): the primary, first, opens the recovery review.
            <Btn primary disabled={fw?.busy.has("recovery")} aria-busy={fw?.busy.has("recovery") || undefined} onClick={() => void fw?.openReview({ kind: "recovery" })}>
              {FW.writeTheFirmwareAgain}
            </Btn>
          ) : null}
          <Btn glyph="usb" disabled={busy} onClick={() => void read()}>
            Check USB ports
          </Btn>
        </div>
        <div className={styles.status}>
          {lines.map((l) => (
            <p key={l}>{l}</p>
          ))}
        </div>
        {err ? (
          <p className={styles.error} role="alert">
            {err}
          </p>
        ) : null}
        {ports ? <PortList list={ports} onChoose={(id) => void choose(id)} choosing={choosing} /> : null}
      </section>
    </div>
  );
}
