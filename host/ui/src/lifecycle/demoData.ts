// The lifecycle contract's fixtures (docs/contracts/lifecycle/fixtures/app_*.json) as demo data for the browser
// (`npm run dev`: `?demo=down&svc=failed_to_start_config`) and for tests.
import login from "../../../../docs/contracts/lifecycle/fixtures/app_login_item.json";
import log from "../../../../docs/contracts/lifecycle/fixtures/app_service_log.json";
import details from "../../../../docs/contracts/lifecycle/fixtures/app_service_details.json";
import checking from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_checking.json";
import crashedGaveUp from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_crashed_gave_up.json";
import failedConfig from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_failed_to_start_config.json";
import failedNotFound from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_failed_to_start_not_found.json";
import notResponding from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_not_responding.json";
import restarting from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_restarting.json";
import running from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_running.json";
import runningAfterCrash from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_running_after_crash.json";
import runningElsewhere from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_running_elsewhere.json";
import runningFirstRun from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_running_first_run.json";
import runningUpdate from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_running_update.json";
import starting from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_starting.json";
import stoppedByUser from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_stopped_by_user.json";
import wrongElsewhere from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_wrong_version_elsewhere.json";
import wrongOwn from "../../../../docs/contracts/lifecycle/fixtures/app_service_state_wrong_version_own.json";
import type { LogTail, LoginItem, ServiceLifecycle } from "./types";

const clone = <T,>(v: T): T => structuredClone(v);
const result = <T,>(f: { result: unknown }) => f.result as T;

/** `service_state` fixtures by file name (without `app_service_state_`). */
export const STATE_FIXTURES: Record<string, ServiceLifecycle> = {
  checking: result(checking),
  starting: result(starting),
  running: result(running),
  running_first_run: result(runningFirstRun),
  running_update: result(runningUpdate),
  running_elsewhere: result(runningElsewhere),
  running_after_crash: result(runningAfterCrash),
  not_responding: result(notResponding),
  stopped_by_user: result(stoppedByUser),
  failed_to_start_config: result(failedConfig),
  failed_to_start_not_found: result(failedNotFound),
  crashed_gave_up: result(crashedGaveUp),
  restarting: result(restarting),
  wrong_version_own: result(wrongOwn),
  wrong_version_elsewhere: result(wrongElsewhere),
};

// The crash of a service started outside the app (no restarts given up): the other form of the crashed body.
STATE_FIXTURES.crashed_elsewhere = {
  ...structuredClone(STATE_FIXTURES.crashed_gave_up!),
  restarts: { recent: 1, limit: 3, window_s: 60, gave_up: false },
};

/** A copy of a fixture state (a test or the demo changes it freely). */
export const stateFixture = (name: string): ServiceLifecycle => {
  const f = STATE_FIXTURES[name];
  if (!f) throw new Error(`No lifecycle fixture "${name}"`);
  return clone(f);
};

export const loginItemFixture = (): LoginItem => clone(result<LoginItem>(login));
export const logFixture = (): LogTail => clone(result<LogTail>(log));
export const detailsFixture = (): string => (details.result as { text: string }).text;
