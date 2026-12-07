// Test helpers for the other features' tests (pre-commit U4): they assert "the service is not running" through these,
// so the words can change in one place (lifecycle-ui keeps them to the design's words; the callers stay as they
// are). "Not running" here means every state but a confirmed `running`: a service body, or the one line while the
// app has not confirmed the service yet.
import { act, waitFor, type screen as screenType } from "@testing-library/react";
import { expect, vi } from "vitest";
import { S } from "./strings";

type Screen = typeof screenType;

/** The sidebar's service row words, by what the helper is asked to expect. */
const ROW_WORDS = {
  running: [S.row.running],
  not_running: [
    S.row.checking,
    S.row.starting,
    S.row.not_responding,
    S.row.stopped,
    S.row.failed_to_start,
    S.row.crashed,
    S.row.restarting,
    S.row.wrong_version_own,
    S.row.wrong_version_elsewhere,
  ],
  connecting: [S.row.checking],
} as const;

/** The titles of the service bodies, and the connecting line. */
const BODY_TITLES: string[] = [
  S.startingTitle,
  S.restartingTitle,
  S.stoppedTitle,
  S.failedTitle,
  S.crashedTitle,
  S.notRespondingTitle,
  S.wrongVersionTitle,
];

const isBody = (screen: Screen) =>
  screen.queryAllByRole("heading").some((h) => BODY_TITLES.includes(h.textContent ?? "")) ||
  screen.queryByText(S.connecting) !== null;

// Each helper looks first without waiting (tests on fake timers, where Testing Library's waiting never settles, call
// them once the page is drawn), then waits as findBy / waitFor do.

/** A page shows a service body (or the connecting line) instead of its content. */
export async function expectServiceBody(screen: Screen) {
  if (isBody(screen)) return;
  // the connecting line comes after 300 ms; on fake timers the helper lets that time pass
  if (vi.isFakeTimers()) await act(async () => void (await vi.advanceTimersByTimeAsync(300)));
  if (isBody(screen)) return;
  await waitFor(() => expect(isBody(screen)).toBe(true));
}

/** The sidebar's service row says `words` ("not_running": any state but running; "running"; "connecting"). */
export async function expectServiceRow(screen: Screen, words: keyof typeof ROW_WORDS) {
  const wanted = ROW_WORDS[words] as readonly string[];
  const matches = () => {
    const text = screen.queryByRole("status", { name: "Service" })?.textContent ?? "";
    return wanted.some((w) => text.includes(w));
  };
  if (matches()) return;
  await waitFor(() => expect(matches()).toBe(true));
}
