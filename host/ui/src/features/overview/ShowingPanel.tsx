import { useState } from "react";
import { Btn, LinkButton, Mono } from "../../lifecycle/Parts";
import { clockText } from "../../lifecycle/format";
import { toastReason } from "../../lifecycle/ProblemBanners";
import { useService } from "../../state/ServiceProvider";
import { useToast } from "../../state/Toasts";
import type { DeviceInfo } from "../../service/types";
import { DevicePreview } from "./DevicePreview";
import { useNow, type PowerView } from "./hooks";
import styles from "./Overview.module.css";
import { pageName, showingWords } from "./showing";

/** The Showing now panel (overview.md): the live preview, the display state in words, Sleep now and Keep awake. */
export function ShowingPanel({
  power,
  info,
  computer,
  onOpenSleep,
}: {
  power: PowerView;
  /** The linked keyboard; null with no keyboard (every control disabled). */
  info: DeviceInfo | null;
  computer: string | null;
  onOpenSleep: () => void;
}) {
  const { client } = useService();
  const toast = useToast();
  const now = useNow();
  const [busy, setBusy] = useState(false);
  const { state, unavailable } = power;
  // With no keyboard linked the display is not known, whatever the service last said.
  const display = info ? (state?.display ?? null) : null;
  const override = info ? (state?.override ?? null) : null;
  const reported = !!state && !unavailable;
  const words = state ? showingWords(display, state.policy, override, now) : null;
  const canAct = reported && !!info && !!display && !busy;

  const run = async (what: string, call: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await call();
      await power.reload();
    } catch (e) {
      toast.error(`${what} failed: ${toastReason(e)}`);
    } finally {
      setBusy(false);
    }
  };

  const sentence = words?.sentence ?? null;
  return (
    <section className={styles.panel} aria-labelledby="ov-show">
      <div className={styles.head}>
        <h2 id="ov-show">Showing now</h2>
        <span className={styles.headRight}>
          <LinkButton onClick={onOpenSleep}>Display &amp; Sleep</LinkButton>
        </span>
      </div>
      <div className={styles.showing}>
        <div className={styles.preview}>
          <DevicePreview computer={computer} live={!!info} />
        </div>
        <div className={styles.text}>
          <div className={styles.label}>Display</div>
          {words ? (
            <>
              <div className={styles.stateLine} aria-live="polite">
                <span className={`${styles.dot} ${words.dot === "ok" ? styles.ok : ""}`} aria-hidden="true" />
                {words.line}
              </div>
              {sentence ? (
                <p className={styles.sentence}>
                  {words.mono ? (
                    <>
                      {sentence.slice(0, sentence.indexOf(words.mono))}
                      <Mono>{words.mono}</Mono>
                      {sentence.slice(sentence.indexOf(words.mono) + words.mono.length)}
                    </>
                  ) : (
                    sentence
                  )}
                </p>
              ) : null}
            </>
          ) : (
            <div className={`${styles.stateLine} ${styles.unknown}`}>
              <span className={styles.dot} aria-hidden="true" />
              {unavailable ? "Screen state not reported" : "Not connected"}
            </div>
          )}
          {info ? (
            <dl className={styles.kv}>
              {display ? (
                <div className={styles.kvRow}>
                  <dt>Since</dt>
                  <dd>{clockText(display.since_ms)}</dd>
                </div>
              ) : null}
              {info.page ? (
                <div className={styles.kvRow}>
                  <dt>Showing</dt>
                  <dd>{pageName(info.page)}</dd>
                </div>
              ) : null}
              {info.status ? (
                <div className={styles.kvRow}>
                  <dt>Brightness</dt>
                  <dd>{info.status.brightness}%</dd>
                </div>
              ) : null}
            </dl>
          ) : null}
          <div className={styles.buttons}>
            {override ? (
              <Btn disabled={!canAct} onClick={() => void run("Cancel", () => client.powerOverride("none"))}>
                Cancel
              </Btn>
            ) : (
              <>
                <Btn glyph="moon" disabled={!canAct} onClick={() => void run("Sleep now", () => client.powerOverride("sleep"))}>
                  Sleep now
                </Btn>
                <Btn glyph="awake" disabled={!canAct} onClick={() => void run("Keep awake", () => client.powerOverride("awake", 3600))}>
                  Keep awake for 1 hour
                </Btn>
              </>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
