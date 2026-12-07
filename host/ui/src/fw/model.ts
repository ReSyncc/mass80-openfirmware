// What the flow's box shows for a review, a running job and a result: pure functions of the service's state, so every
// state of firmware-update.md "States and copy" is one value that tests read. The UI decides nothing about safety: it
// maps what the service says to words and buttons.
import { keyboardName, monoize, projectVersion, shortBuild, type Rich } from "./format";
import { T } from "./strings";
import type { FwCheck, FwImageInfo, FwJob, FwKeyboard, FwProgress, FwReason, FwSource } from "./types";

export type Tone = "neutral" | "ok" | "off" | "error" | "warn";

export interface Fact {
  label: string;
  value: string;
  /** The build under the value. */
  sub?: string;
  /** "—" in `color.muted`. */
  absent?: boolean;
}

export interface NoteLine {
  glyph: string;
  caution: boolean;
  text: Rich;
}

/** What a button does; the flow maps each to its call. */
export type ActionId =
  | "review_cancel" // Cancel in a review: nothing is sent
  | "review_close" // Close in the refused review
  | "start" // the review's primary
  | "cancel_job" // fw.cancel
  | "retry" // fw.retry
  | "dismiss" // fw.dismiss, the dialog closes
  | "close_view" // Close in restarting / confirming: the view only
  | "try_again" // fw.check for the job's own source, then its review
  | "install_file" // the file chooser, then the review (a file job found at app start)
  | "put_back" // fw.check previous
  | "write_again"; // fw.check recovery

export interface Btn {
  id: ActionId;
  label: string;
  primary?: boolean;
  disabled?: boolean;
}

export interface Model {
  /** The state's identity: the title is announced once when it changes. */
  key: string;
  glyph: string;
  tone: Tone;
  title: string;
  picture?: "unplug" | "plug_in";
  facts?: Fact[];
  fileName?: string;
  notes?: NoteLine[];
  paragraphs: Rich[];
  /** Several refusals: one per line. */
  list?: Rich[];
  progress?: { stage: string; value: FwProgress };
  buttons: Btn[];
  /** What Escape and a click on the scrim do (the state's Close, Cancel or Done); null: nothing. */
  escape: ActionId | null;
  /** The reason whose detail "Copy details" copies (when its `detail` is not null). */
  reason?: FwReason;
}

export interface Context {
  previous: FwImageInfo | null;
  keyboard: FwKeyboard | null;
}

const para = (s: string): Rich => monoize(s);

/** The last part of a path ("m80fw.bin"). */
export const baseName = (path: string): string => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

// ---------------------------------------------------------------- the reviews

export type ReviewForm = "refused" | "recovery" | "previous" | "older" | "file" | "reinstall_same" | "bundled";

/** Which review a check gets: the first row of "Which review" that applies. */
export function reviewForm(c: FwCheck): ReviewForm {
  if (c.verdict === "refused") return "refused";
  if (c.source.kind === "recovery") return "recovery";
  if (c.source.kind === "previous") return "previous";
  if (c.source.kind === "file") return c.verdict === "older" ? "older" : "file";
  if (c.source.kind === "bundled" && c.verdict === "reinstall" && c.image && c.keyboard && c.image.build === c.keyboard.build) {
    return "reinstall_same";
  }
  return "bundled";
}

export function reviewModel(c: FwCheck, opts: { transfers: boolean }): Model {
  const form = reviewForm(c);
  const cancel: Btn = { id: "review_cancel", label: T.cancel };
  if (form === "refused") {
    const list = c.refusals;
    const paragraphs: Rich[] = [];
    let items: Rich[] | undefined;
    if (list.length === 1) {
      paragraphs.push(para(list[0]!.text), para(list[0]!.next));
    } else if (list.length > 1) {
      items = list.map((r) => para(`${r.text} ${r.next}`));
    }
    return {
      key: "review:refused",
      glyph: "alert",
      tone: "error",
      title: T.refusedTitle,
      paragraphs,
      list: items,
      buttons: [{ id: "review_close", label: T.close }],
      escape: "review_close",
    };
  }

  const img = c.image;
  const kb = c.keyboard;
  const imageText = img ? projectVersion(img.project, img.version) : "—";
  const sub = (b: string | undefined) => (b ? shortBuild(b) : undefined);
  const installedFact: Fact = kb && kb.fw_ver
    ? { label: T.installed, value: projectVersion(kb.fw, kb.fw_ver), sub: sub(kb.build ?? undefined) }
    : { label: T.installed, value: "—", absent: true };
  const second = (label: string): Fact => ({ label, value: imageText, sub: sub(img?.build) });
  const keyboardFact: Fact = { label: T.keyboardFact, value: kb ? keyboardName(kb.device_id) : "—", absent: !kb };

  let title: string = T.reviewBundled;
  let primary: string = T.update;
  let facts: Fact[];
  switch (form) {
    case "recovery":
      title = T.reviewRecovery;
      primary = T.writeItAgain;
      facts = [second(T.toInstall), keyboardFact];
      break;
    case "reinstall_same":
      title = T.reviewRecovery;
      primary = T.writeItAgain;
      facts = [installedFact, second(T.toInstall), keyboardFact];
      break;
    case "previous":
      title = T.reviewPutBack(img?.version ?? "");
      primary = T.putItBack;
      facts = [installedFact, second(T.toInstall), keyboardFact];
      break;
    case "older":
      title = T.reviewOlder;
      primary = T.installOlder;
      facts = [installedFact, second(T.toInstall), keyboardFact];
      break;
    case "file":
      title = T.reviewFile;
      primary = T.install;
      facts = [installedFact, second(c.verdict === "update" || c.verdict === "same_version" ? T.newFact : T.toInstall), keyboardFact];
      break;
    default:
      facts = [installedFact, second(c.verdict === "update" || c.verdict === "same_version" ? T.newFact : T.toInstall), keyboardFact];
  }

  const notes: NoteLine[] = [];
  if (c.route === "command" || c.route === "console") notes.push({ glyph: "clock", caution: false, text: para(T.noteClock) });
  if (c.notes.includes("catch_route")) notes.push({ glyph: "usb", caution: false, text: para(T.noteCatch) });
  notes.push({ glyph: "plug", caution: false, text: para(T.notePlug) });
  if (c.notes.includes("same_version")) notes.push({ glyph: "info", caution: false, text: para(T.noteSameVersion(kb?.fw_ver ?? "")) });
  if (form === "reinstall_same") notes.push({ glyph: "info", caution: false, text: para(T.noteSameBuild) });
  if (c.notes.includes("file_source")) notes.push({ glyph: "warn", caution: true, text: para(T.noteFile) });
  if (c.notes.includes("older") && c.notes.includes("settings_may_reset")) {
    notes.push({ glyph: "warn", caution: true, text: para(T.noteOlder(img?.version ?? "", kb?.fw_ver ?? "")) });
  }
  if (opts.transfers) notes.push({ glyph: "warn", caution: true, text: para(T.noteTransfer) });

  return {
    key: `review:${form}`,
    glyph: "download",
    tone: "neutral",
    title,
    facts,
    fileName: form === "file" || form === "older" ? (img?.path ? baseName(img.path) : undefined) : undefined,
    notes,
    paragraphs: [],
    buttons: [cancel, { id: "start", label: primary, primary: true }],
    escape: "review_cancel",
  };
}

// ---------------------------------------------------------------- the job

const WORKING = { glyph: "download", tone: "neutral" } as const;

/** The review's second fact when a check is for a recovery: its image. */
export function sourceOfJob(job: FwJob): FwSource | null {
  if (job.source === "file") return job.target.path ? { kind: "file", path: job.target.path } : null;
  return { kind: job.source };
}

export function jobModel(job: FwJob, ctx: Context, opts: { cancelling: boolean }): Model {
  if (job.result) return resultModel(job, ctx);
  const cancel: Btn[] = job.cancellable ? [{ id: "cancel_job", label: T.cancel }] : [];
  const cancelEsc = job.cancellable ? "cancel_job" : null;
  const base = (key: string, title: string, rest: Partial<Model> = {}): Model => ({
    key,
    ...WORKING,
    title,
    paragraphs: [],
    buttons: cancel,
    escape: cancelEsc,
    ...rest,
  });
  switch (job.stage) {
    case "preparing":
      return base("preparing", T.gettingReady);
    case "entering":
      return job.route === "command"
        ? base("entering", T.enteringTitle, { paragraphs: [para(T.enteringBody)] })
        : base("entering", T.gettingReady);
    case "catch": {
      const usb = { glyph: "usb", tone: "neutral" } as const;
      if (job.waiting_for === "unplug") return base("catch:unplug", T.unplugTitle, { ...usb, picture: "unplug", paragraphs: [para(T.unplugBody)] });
      if (job.waiting_for === "plug_in") return base("catch:plug_in", T.plugInTitle, { ...usb, picture: "plug_in", paragraphs: [para(T.plugInBody)] });
      if (job.waiting_for === "retry") {
        const r = job.retry_reason;
        return base(`catch:retry:${r?.kind ?? ""}`, r?.text ?? T.tryAgain, {
          ...usb,
          paragraphs: r?.next ? [para(r.next)] : [],
          buttons: [...cancel, { id: "retry", label: T.tryAgain, primary: true }],
          reason: r ?? undefined,
        });
      }
      return base("catch", T.gettingReady);
    }
    case "connecting":
    case "checking": {
      const progress = job.progress ? { stage: job.stage, value: job.progress } : undefined;
      if (opts.cancelling) {
        return base("cancelling", T.checking, {
          paragraphs: [para(T.cancellingBody)],
          buttons: [{ id: "cancel_job", label: T.cancelling, disabled: true }],
          escape: null,
          progress,
        });
      }
      return base("checking", T.checking, { progress });
    }
    case "writing":
    case "verifying":
      return base(job.stage, job.stage === "writing" ? T.writing : T.verifying, {
        paragraphs: [para(T.keepPlugged)],
        progress: job.progress ? { stage: job.stage, value: job.progress } : undefined,
        buttons: [],
        escape: null,
      });
    case "restarting": {
      const close: Btn[] = [{ id: "close_view", label: T.close }];
      if (job.waiting_for === "replug") {
        return base("restarting:replug", T.replugTitle, { glyph: "usb", paragraphs: [para(T.replugBody)], buttons: close, escape: "close_view" });
      }
      return base("restarting", T.restarting, { glyph: "restart", buttons: close, escape: "close_view" });
    }
    case "confirming":
      return base("confirming", T.starting(job.target.version), {
        glyph: "timer",
        paragraphs: [para(T.startingBody)],
        buttons: [{ id: "close_view", label: T.close }],
        escape: "close_view",
      });
    default:
      return base(job.stage, T.gettingReady);
  }
}

// ---------------------------------------------------------------- the results

/** `refused` kinds found before the port was open: no reset was sent. */
const NO_RESET = new Set(["two_consoles", "console_other"]);

export function resultModel(job: FwJob, ctx: Context): Model {
  const r = job.result!;
  const reason = r.reason;
  const close: Btn = { id: "dismiss", label: T.close };
  const withDetail = reason.detail ? { reason } : {};
  const textNext = (): Rich[] => [para([reason.text, reason.next].filter(Boolean).join(" "))];
  switch (r.outcome) {
    case "updated":
      return {
        key: "updated",
        glyph: "check",
        tone: "ok",
        title: T.updated(job.target.version),
        paragraphs: [para(T.updatedBody)],
        buttons: [{ id: "dismiss", label: T.done, primary: true }],
        escape: "dismiss",
      };
    case "rehearsed":
      return {
        key: "rehearsed",
        glyph: "check",
        tone: "ok",
        title: T.rehearsed,
        paragraphs: [para(T.rehearsedBody(job.from?.fw_ver ?? job.target.version))],
        buttons: [{ id: "dismiss", label: T.done, primary: true }],
        escape: "dismiss",
      };
    case "refused": {
      const paragraphs = textNext();
      if (!NO_RESET.has(reason.kind)) paragraphs.push(para(T.refusedRestarting));
      else if (job.route === "command") paragraphs.push(para(T.refusedFlashMode));
      return { key: "refused", glyph: "refused", tone: "off", title: T.refused, paragraphs, buttons: [close], escape: "dismiss", ...withDetail };
    }
    case "not_flashed": {
      const paragraphs = reason.kind === "cancelled_in_flash_mode" ? [para(reason.next)] : textNext();
      // A file job found at app start has lost its path: "Try again" is the file chooser.
      const again: Btn =
        job.source === "file" && !job.target.path
          ? { id: "install_file", label: T.installFromFile, primary: true }
          : { id: "try_again", label: T.tryAgain, primary: true };
      return { key: `not_flashed:${reason.kind}`, glyph: "refused", tone: "off", title: T.notFlashed, paragraphs, buttons: [close, again], escape: "dismiss", ...withDetail };
    }
    case "write_interrupted":
      return {
        key: "write_interrupted",
        glyph: "alert",
        tone: "error",
        title: T.interrupted,
        paragraphs: [para(T.interruptedBody)],
        buttons: [close, { id: "write_again", label: T.writeItAgain, primary: true }],
        escape: "dismiss",
        ...withDetail,
      };
    case "stopped":
      return stoppedModel(job, ctx);
    default:
      return {
        key: `other:${reason.kind}`,
        glyph: "warn",
        tone: "warn",
        title: reason.text,
        paragraphs: reason.next ? [para(reason.next)] : [],
        buttons: [close],
        escape: "dismiss",
        ...withDetail,
      };
  }
}

function stoppedModel(job: FwJob, ctx: Context): Model {
  const reason = job.result!.reason;
  const withDetail = reason.detail ? { reason } : {};
  const close: Btn = { id: "dismiss", label: T.close };
  const again: Btn = { id: "write_again", label: T.writeItAgain, primary: true };
  const target = job.target.version;
  const prev = ctx.previous;
  const mk = (key: string, title: string, body: string, buttons: Btn[], escape: ActionId | null): Model => ({
    key: `stopped:${key}`,
    glyph: "warn",
    tone: "warn",
    title,
    paragraphs: [para(body)],
    buttons,
    escape,
    ...withDetail,
  });
  switch (reason.kind) {
    case "not_started":
      return mk(
        "not_started",
        T.notStarted,
        reason.next,
        [close, ...(prev ? [{ id: "put_back" as const, label: T.putBack(prev.version) }] : []), again],
        "dismiss",
      );
    case "unconfirmed":
      // Keep and Put back are the only ways out: Escape and the scrim do nothing.
      return mk(
        "unconfirmed",
        T.unconfirmed,
        prev ? T.unconfirmedBody(target, prev.version) : reason.next,
        [
          { id: "dismiss", label: T.keep(target) },
          ...(prev ? [{ id: "put_back" as const, label: T.putBack(prev.version), primary: true }] : []),
        ],
        null,
      );
    case "unconfirmed_no_previous":
      return mk("unconfirmed_no_previous", T.unconfirmed, T.unconfirmedNoPrevBody(target), [close, again], "dismiss");
    case "other_build":
      return mk(
        "other_build",
        T.otherBuild,
        T.otherBuildBody(shortBuild(job.target.build), shortBuild(ctx.keyboard?.build)),
        [close],
        "dismiss",
      );
    case "not_confirmed_after_restart":
      return mk("not_confirmed", T.notConfirmed, T.notConfirmedBody, [close], "dismiss");
    default:
      return mk(reason.kind, reason.text, reason.next, [close], "dismiss");
  }
}

/** The result's title for the panel head ("Show"). */
export function resultTitle(job: FwJob, ctx: Context): string {
  return resultModel(job, ctx).title;
}

/** Silent results: the app dismisses them itself (FU-DC1, FU-DC7). */
export function isSilent(job: FwJob): boolean {
  const r = job.result;
  if (!r) return false;
  return r.outcome === "updated" || r.outcome === "rehearsed" || (r.outcome === "not_flashed" && r.reason.kind === "cancelled");
}

/** A finished job that needs the person's attention: not updated, rehearsed or cancelled. */
export const needsAttention = (job: FwJob | null | undefined): job is FwJob => !!job && !!job.result && !isSilent(job);

/** The ASCII report "Copy details" puts on the clipboard: one "Label: value" line per fact. */
export function detailsReport(reason: FwReason, ascii: (s: string) => string, job: FwJob | null): string {
  const lines = [`Reason: ${reason.kind}`, `Text: ${ascii(reason.text)}`];
  if (reason.next) lines.push(`Next: ${ascii(reason.next)}`);
  if (reason.detail) lines.push(`Detail: ${ascii(reason.detail)}`);
  if (job) {
    lines.push(`Job: ${job.job_id}`, `Stage: ${job.stage}`, `Source: ${job.source}`, `Target: ${ascii(projectVersion(job.target.project, job.target.version))} ${job.target.build}`);
    if (job.route) lines.push(`Route: ${job.route}`);
    if (job.attempt) lines.push(`Attempt: ${job.attempt}`);
    if (job.from) lines.push(`Installed: ${job.from.fw_ver ?? "unknown"} ${job.from.build ?? ""}`.trimEnd());
  }
  return lines.join("\n");
}
