// The words of the lifecycle screens, from the design (design/screens/desktop/states.md, overview.md, device.md,
// components/desktop/{banner,dialog,sidebar,toast,status-pill}.md; lifecycle README "In the app"). Apostrophes are
// typographic (U+2019). The service-side texts (`Reason.text`, problem titles and details, action labels) are never
// here: the screens render what the service and the bridge send.
import type { LifecycleState } from "./types";

export const S = {
  // sidebar row (sidebar.md "States")
  row: {
    checking: "Connecting to the service",
    starting: "Starting the service",
    running: "Service running",
    stopping: "Stopping the service",
    not_responding: "Service not responding",
    stopped: "Service stopped",
    failed_to_start: "Service did not start",
    crashed: "Service quit unexpectedly",
    restarting: "Restarting the service",
    wrong_version_own: "Service needs a restart",
    wrong_version_elsewhere: "Service cannot be used",
  },

  // service bodies (states.md)
  connecting: "Connecting to the MASS80 service",
  startingTitle: "Starting the MASS80 service…",
  startingText: "This takes a few seconds.",
  restartingTitle: "Restarting the MASS80 service…",
  restartingAgain: "The app is starting it again.",
  stoppedTitle: "The MASS80 service is stopped.",
  stoppedMeans: "The keyboard keeps working, but stats, Quick Actions, time sync and file transfers need the service.",
  failedTitle: "The MASS80 service did not start.",
  crashedTitle: "The MASS80 service quit unexpectedly.",
  gaveUp: (limit: number, windowS: number) =>
    `It stopped ${limit} times within ${windowS === 60 ? "a minute" : `${windowS} seconds`}, so the app stopped restarting it.`,
  crashedOutside: "It was started outside this app, so the app did not restart it.",
  notRespondingTitle: "The MASS80 service is not responding.",
  leftAlone: "It was started outside this app, so the app leaves it alone.",
  notRespondingFoot: "This window reconnects when the service answers again.",
  wrongVersionTitle: "This app cannot use the running MASS80 service.",
  wrongVersionOwn: "Restart it to use this app’s version,",
  wrongVersionElsewhereFrom: "It runs from",
  wrongVersionElsewhereRest: ", outside this app. Stop it, and this app starts its own.",
  footBefore: "Or start it from a terminal with ",
  footCommand: "m80d run",
  footAfter: ". This window reconnects by itself.",

  // buttons and links
  start: "Start the service",
  tryAgain: "Try again",
  restartBody: "Restart the service",
  stopBody: "Stop the service",
  showConfig: "Show the configuration file",
  openLogs: "Open logs",
  showDetails: "Show details",
  copyDetails: "Copy details",
  detailsCopied: "Details copied",
  restart: "Restart",
  stop: "Stop",
  stopping: "Stopping…",

  // the Start at login line (states.md)
  loginOn: "Start at login is on.",
  loginOff: "Start at login is off.",
  loginBlocked: "Start at login is turned off in System Settings.",
  loginBlockedWindows: "Start at login is turned off in Task Manager.",
  turnOff: "Turn off",
  turnOn: "Turn on",
  loginError: (m: string) => `Could not change Start at login: ${m}`,
  couldNotOpenLogs: (m: string) => `Could not open the logs: ${m}`,
  couldNotShowConfig: (m: string) => `Could not show the configuration file: ${m}`,
  couldNotCopy: (m: string) => `Could not copy the details: ${m}`,

  // the Service panel (overview.md, device.md)
  service: "Service",
  running: "Running",
  version: "Version",
  startedBy: "Started by",
  startedByLogin: "Start at login",
  startedByApp: "This app",
  startedByOutside: "Outside the app",
  runningFor: "Running for",
  startAtLogin: "Start at login",
  startAtLoginCaption: "Start the MASS80 service when you log in",
  notAvailableSystem: "Not available on this system",
  notAvailableMissing: "Not available: this app’s copy of the service is missing.",
  updateNote: (v: string) => ({ before: "This app carries ", v, after: ". Restart the service to use it." }),
  updateNoteOther: (v: string) => ({
    before: "This app carries ",
    v,
    after: ", but Start at login starts another copy. Restart keeps using that copy.",
  }),
  useThisCopy: "Use this app’s copy",
  startsOther: "Starts",
  startsOtherRest: ", not this app’s copy.",
  startsMissing: "Starts a program that is no longer there.",
  blockedMac: "Turned off in System Settings → General → Login Items.",
  blockedWindows: "Turned off in Task Manager → Startup apps.",
  outsideTip: "Started outside this app. Stop it where it was started.",
  noLogTip: "The service writes no log file",

  // notices (banner.md)
  firstRunTitle: "The MASS80 service now starts when you log in",
  firstRunDetail:
    "So the keyboard keeps its clock, stats and Quick Actions even when this app is closed. You can change this under Start at login.",
  keepOn: "Keep it on",
  repairedTitle: "Start at login was updated",
  repairedDetail: "This app was moved, so Start at login now starts the service from its new place.",
  dismiss: "Dismiss",
  openDevice: "Open Device",
  incidentTitle: "The MASS80 service quit unexpectedly and was restarted",
  incidentWhileClosed: "It happened while this app was closed.",
  moreOnOverview: (n: number) => `${n} more on Overview`,
  problems: "Problems",
  done: "Done",
  actionFailed: (label: string, reason: string) => `${label} failed: ${reason}`,
  error: "Error:",
  warning: "Warning:",

  // the details dialog (dialog.md)
  whatHappened: "What happened",
  when: "When",
  exit: "Exit",
  protocol: "Protocol",
  serviceMessage: "Service message",
  lastLines: "Last lines of the log",
  noLog: "The service writes no log file.",
  whileClosed: "While this app was closed",
  close: "Close",
  serviceStopped: "The MASS80 service stopped",
} as const;

/** Sidebar words of a state (`own`: the app's own service, for `wrong_version`). */
export function rowWords(state: LifecycleState, o: { stopping?: boolean; own?: boolean } = {}): string {
  if (state === "running") return o.stopping ? S.row.stopping : S.row.running;
  if (state === "wrong_version") return o.own === false ? S.row.wrong_version_elsewhere : S.row.wrong_version_own;
  return S.row[state];
}
