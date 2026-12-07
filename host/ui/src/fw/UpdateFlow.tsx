import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../components/Icon";
import { useLifecycle } from "../lifecycle/LifecycleProvider";
import { toastReason } from "../lifecycle/ProblemBanners";
import { Btn, LinkButton } from "../lifecycle/Parts";
import { useToast } from "../state/Toasts";
import { useFw } from "./context";
import { ascii, type Rich } from "./format";
import styles from "./Flow.module.css";
import { detailsReport, jobModel, reviewModel, sourceOfJob, type ActionId, type Model } from "./model";
import { Picture } from "./Pictures";
import { ProgressBar } from "./ProgressBar";
import { T } from "./strings";
import type { FwJob } from "./types";

function RichText({ text }: { text: Rich }) {
  return (
    <>
      {text.map((p, i) =>
        typeof p === "string" ? (
          <span key={i}>{p}</span>
        ) : (
          <span key={i} className={styles.mono}>
            {p.mono}
          </span>
        ),
      )}
    </>
  );
}

/** The `-32010` kind of a failed command (`busy`, `locked`, `refused`...), or null. */
function refusalKind(e: unknown): { kind: string; refusals?: import("./types").FwReason[] } | null {
  const d = e && typeof e === "object" ? (e as { data?: unknown }).data : null;
  return d && typeof d === "object" && typeof (d as { kind?: unknown }).kind === "string" ? (d as { kind: string; refusals?: import("./types").FwReason[] }) : null;
}

/**
 * The update flow (docs/contracts/fw-update/README.md "The flow", design/screens/desktop/firmware-update.md): one
 * dialog from the review to the result. It shows the service's state and asks the person only to confirm, to unplug
 * and plug in, and to choose what follows a failure. Mounted by FwProvider.
 */
export function UpdateFlow() {
  const { flow } = useFw();
  return flow ? <FlowDialog /> : null;
}

function FlowDialog() {
  const fw = useFw();
  const { flow, status, client, closeFlow, setFlow, openReview, chooseFile, adopt, busy } = fw;
  const toast = useToast();
  const { copy } = useLifecycle();
  const titleId = useId();
  const [pending, setPending] = useState(false);
  const [cancelling, setCancelling] = useState<number | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const innerRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(document.activeElement as HTMLElement | null);
  const handled = useRef(new Set<number>());
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const ctx = { previous: status?.previous ?? null, keyboard: status?.keyboard ?? null };
  let model: Model | null = null;
  let job: FwJob | null = null;
  if (flow?.kind === "review") {
    model = reviewModel(flow.check, { transfers: flow.transfers });
  } else if (flow?.kind === "job") {
    const j = status?.job ?? null;
    if (j && (flow.jobId === null || flow.jobId === j.job_id)) {
      job = j;
      model = jobModel(j, ctx, { cancelling: cancelling === j.job_id });
    } else if (flow.jobId !== null) {
      // `fw.start` answered, the job's first notification has not arrived yet.
      model = { key: "preparing", glyph: "download", tone: "neutral", title: T.gettingReady, paragraphs: [], buttons: [], escape: null };
    }
  }

  // A job view with no job (dismissed elsewhere): nothing to show.
  useEffect(() => {
    if (flow?.kind === "job" && flow.jobId === null && !status?.job) closeFlow();
  }, [flow, status, closeFlow]);

  const dismiss = useCallback(
    (j: FwJob) => {
      client.dismiss(j.job_id).then(adopt, () => {}); // a failed dismiss shows nothing
      closeFlow();
    },
    [client, adopt, closeFlow],
  );

  // `cancelled`: the flow closes with a plain toast and the app dismisses the job without showing it.
  useEffect(() => {
    if (!job?.result || handled.current.has(job.job_id)) return;
    if (job.result.outcome === "not_flashed" && job.result.reason.kind === "cancelled") {
      handled.current.add(job.job_id);
      toast.info(T.cancelled);
      dismiss(job);
    }
  }, [job, toast, dismiss]);

  // Focus: Cancel in a review, else the first button; on close, back to what opened it.
  useEffect(() => {
    const el = opener.current;
    return () => el?.focus?.();
  }, []);
  const key = model?.key ?? "";
  useEffect(() => {
    const box = boxRef.current;
    if (!box || box.contains(document.activeElement)) return;
    // Cancel in a review (dialog.md); in the job's states the box itself, so no ring jumps between buttons.
    const first = key.startsWith("review:") ? box.querySelector<HTMLElement>("button:not(:disabled)") : null;
    (first ?? box).focus();
  }, [key]);

  // Height and top: the top edge sits where a 348 high box would be centred, a taller box is centred itself.
  const [geom, setGeom] = useState<{ h: number; top: number } | null>(null);
  const [animate, setAnimate] = useState(false);
  const measure = useCallback(() => {
    const inner = innerRef.current;
    if (!inner) return;
    const h = Math.max(264, Math.ceil(inner.scrollHeight) + 48);
    const win = window.innerHeight || 760;
    const capped = Math.min(h, win - 96);
    const top = Math.max(48, Math.round((win - Math.max(capped, 348)) / 2));
    setGeom((g) => (g && g.h === h && g.top === top ? g : { h, top }));
  }, []);
  useLayoutEffect(() => {
    measure();
  });
  useEffect(() => {
    const raf = requestAnimationFrame(() => setAnimate(true));
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    if (innerRef.current) ro?.observe(innerRef.current);
    window.addEventListener("resize", measure);
    return () => {
      cancelAnimationFrame(raf);
      ro?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [measure]);

  const locked = pending; // until a call answers, the buttons ignore input

  const act = useCallback(
    async (id: ActionId) => {
      if (!model || pending) return;
      const guard = async (fn: () => Promise<void>) => {
        setPending(true);
        try {
          await fn();
        } finally {
          if (mounted.current) setPending(false);
        }
      };
      switch (id) {
        case "review_cancel":
        case "review_close":
        case "close_view":
          closeFlow();
          return;
        case "dismiss":
          if (job) dismiss(job);
          else closeFlow();
          return;
        case "start": {
          if (flow?.kind !== "review") return;
          const c = flow.check;
          if (!c.image || !c.keyboard) return;
          await guard(async () => {
            try {
              const confirm = {
                sha256: c.image!.sha256,
                device_id: c.keyboard!.device_id,
                ...(c.verdict === "older" ? { allow_older: true } : {}),
              };
              const { job_id } = await client.start(c.source, confirm);
              if (mounted.current) setFlow({ kind: "job", jobId: job_id });
            } catch (e) {
              const d = refusalKind(e);
              if (d?.kind === "busy") {
                // a job runs already: take its state, then show it
                await client.status().then(adopt, () => {});
                setFlow({ kind: "job", jobId: null });
              }
              else if (d?.kind === "locked") {
                closeFlow();
                toast.info(T.locked);
              } else if (d?.kind === "refused") {
                setFlow({ ...flow, check: { ...c, verdict: "refused", refusals: d.refusals ?? [] } });
              } else {
                toast.error(T.couldNotStart(toastReason(e)));
              }
            }
          });
          return;
        }
        case "cancel_job": {
          if (!job) return;
          const early = job.stage === "connecting" || job.stage === "checking";
          if (early) setCancelling(job.job_id);
          await guard(async () => {
            try {
              adopt(await client.cancel(job.job_id));
            } catch (e) {
              if (early) setCancelling(null);
              toast.error(T.couldNotCancel(toastReason(e)));
            }
          });
          return;
        }
        case "retry": {
          if (!job) return;
          await guard(async () => {
            try {
              adopt(await client.retry(job.job_id));
            } catch (e) {
              toast.error(T.couldNotRetry(toastReason(e)));
            }
          });
          return;
        }
        case "try_again": {
          const source = job ? sourceOfJob(job) : null;
          if (source) await openReview(source);
          else await chooseFile();
          return;
        }
        case "install_file":
          await chooseFile();
          return;
        case "put_back":
          await openReview({ kind: "previous" });
          return;
        case "write_again":
          await openReview({ kind: "recovery" });
          return;
      }
    },
    [model, pending, job, flow, client, closeFlow, dismiss, setFlow, openReview, chooseFile, adopt, toast],
  );

  const copyDetails = async () => {
    const reason = model?.reason;
    if (!reason) return;
    try {
      await copy(detailsReport(reason, ascii, job));
      toast.info(T.detailsCopied);
    } catch (e) {
      toast.error(T.couldNotCopy(e instanceof Error ? e.message : String(e)));
    }
  };

  // Escape acts as the state's Close, Cancel or Done, and does nothing where there is none.
  const escape = model?.escape ?? null;
  const actRef = useRef(act);
  actRef.current = act;
  useEffect(() => {
    const on = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      if (escape && !pending) void actRef.current(escape);
    };
    document.addEventListener("keydown", on, true);
    return () => document.removeEventListener("keydown", on, true);
  }, [escape, pending]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== "Tab") return;
    const els = boxRef.current?.querySelectorAll<HTMLElement>("button:not(:disabled), [tabindex='0']");
    if (!els || els.length === 0) {
      e.preventDefault();
      return;
    }
    const first = els[0]!;
    const last = els[els.length - 1]!;
    if (e.shiftKey && document.activeElement === first) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  };

  if (!model) return null;
  const m = model;
  const anyChecking = busy.size > 0;
  const buttonBusy = (id: ActionId) => (id === "write_again" && busy.has("recovery")) || (id === "put_back" && busy.has("previous")) || (id === "try_again" && anyChecking) || (id === "install_file" && busy.has("file"));
  const buttons: ReactNode = m.buttons.map((b) => (
    <Btn
      key={b.id + b.label}
      primary={b.primary}
      disabled={b.disabled || locked || (anyChecking && ["write_again", "put_back", "try_again", "install_file", "start"].includes(b.id))}
      aria-busy={buttonBusy(b.id) || (b.id === "start" && pending) || undefined}
      onClick={() => void act(b.id)}
    >
      {b.label}
    </Btn>
  ));
  const hasDetail = !!m.reason?.detail;
  const showActions = m.buttons.length > 0 || hasDetail;

  return (
    <div
      className={styles.backdrop}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && escape && !pending) void act(escape);
      }}
    >
      <div
        ref={boxRef}
        className={`${styles.box} ${animate ? styles.animate : ""}`}
        style={geom ? { height: geom.h, top: geom.top } : { top: 206, minHeight: 264 }}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
        onKeyDown={onKeyDown}
        data-state={m.key}
      >
        <div ref={innerRef} className={styles.inner}>
          <div className={styles.head}>
            <span className={`${styles.tile} ${m.tone === "neutral" ? "" : styles[m.tone]}`}>
              <Icon name={m.glyph} size={20} />
            </span>
            <h2 id={titleId} className={styles.title}>
              {m.title}
            </h2>
          </div>
          <div className={styles.body}>
            {m.picture ? <Picture kind={m.picture} /> : null}
            {m.facts ? (
              <dl className={styles.facts}>
                {m.facts.map((f) => (
                  <div key={f.label} className={styles.fact}>
                    <dt>{f.label}</dt>
                    <dd className={f.absent ? styles.absent : undefined}>
                      {f.value}
                      {f.sub ? <span className={styles.sub}>{f.sub}</span> : null}
                    </dd>
                  </div>
                ))}
              </dl>
            ) : null}
            {m.fileName ? <p className={styles.fileName}>{m.fileName}</p> : null}
            {m.notes ? (
              <ul className={styles.notes}>
                {m.notes.map((n, i) => (
                  <li key={i} className={`${styles.note} ${n.caution ? styles.caution : ""}`}>
                    <Icon name={n.glyph} size={16} />
                    <span>
                      {n.caution ? <span className={styles.sr}>Warning: </span> : null}
                      <RichText text={n.text} />
                    </span>
                  </li>
                ))}
              </ul>
            ) : null}
            {m.paragraphs.map((p, i) => (
              <p key={i}>
                <RichText text={p} />
              </p>
            ))}
            {m.list ? (
              <ul className={styles.refusals}>
                {m.list.map((p, i) => (
                  <li key={i}>
                    <RichText text={p} />
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
          {m.progress || showActions ? (
            <div className={styles.bottom}>
              {m.progress ? <ProgressBar stage={m.progress.stage} value={m.progress.value} labelledBy={titleId} /> : null}
              {showActions ? (
                <div className={styles.actions}>
                  {hasDetail ? (
                    <LinkButton className={styles.copy} onClick={() => void copyDetails()}>
                      {T.copyDetails}
                    </LinkButton>
                  ) : null}
                  {buttons}
                </div>
              ) : null}
            </div>
          ) : null}
        </div>
        <span className={styles.sr} role="status" aria-live="polite">
          {m.title}
        </span>
      </div>
    </div>
  );
}
