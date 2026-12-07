import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { Problem } from "../../service/types";
import examples from "../../../../../docs/contracts/lifecycle/fixtures/problems_examples.json";
import type { LifecycleServiceClient } from "./client";

declare module "../../service/mockClient" {
  interface MockOptions {
    /** The problems `status` reports (default: none). */
    problems?: Problem[];
  }
  interface MockServiceClient {
    /** What `problemCall` answers (default `{}`). */
    problemResult: unknown;
  }
}

/** The browser demo's problems: `?problems=1` shows the contract's examples (a stack of banners on Overview). */
function demoProblems(): Problem[] | undefined {
  if (typeof window === "undefined" || !window.location.search) return undefined;
  if (new URLSearchParams(window.location.search).get("problems") === null) return undefined;
  const ids = ["profile.sync_failed", "files.card_full", "stats.disabled"];
  return ids.map((id) => (examples as unknown as Record<string, Problem>)[id]!);
}

/** Mock implementation (tests, browser demo). `opts.problems` also becomes `status.problems`. */
export function lifecycleMock(m: MockServiceClient, opts: MockOptions): LifecycleServiceClient {
  m.problemResult = {};
  const problems = opts.problems ?? demoProblems();
  if (problems) {
    const status = m.status.bind(m);
    m.status = async () => ({ ...(await status()), problems });
  }
  return {
    problemCall: async (method, params) => {
      await m.enter("problemCall", [method, params]);
      return m.problemResult;
    },
  };
}
