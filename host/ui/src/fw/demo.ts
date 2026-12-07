// The browser demo's fixtures (development only; factory.ts). The contract's `ipc_fw_status_*.json` and
// `ipc_fw_check_*.json` as the mock's status and check answers.
import type { MockFwClient } from "./mockFw";
import type { FwCheck, FwStatus } from "./types";

const statuses = import.meta.glob<{ result: FwStatus }>("../../../../docs/contracts/fw-update/fixtures/ipc_fw_status_*.json", { eager: true });
const checks = import.meta.glob<{ result: FwCheck }>("../../../../docs/contracts/fw-update/fixtures/ipc_fw_check_*.json", { eager: true });

const find = <T,>(files: Record<string, { result: T }>, prefix: string, name: string): T | null => {
  const hit = Object.entries(files).find(([p]) => p.endsWith(`/${prefix}${name}.json`));
  return hit ? structuredClone(hit[1].result) : null;
};

export function applyDemo(mock: MockFwClient, ask: { fw: string | null; check: string | null; open: string | null }) {
  if (ask.check) {
    const c = find(checks, "ipc_fw_check_", ask.check);
    if (c) mock.setCheck(c.source.kind, c);
  }
  if (ask.open) mock.demoOpen = ask.open;
  if (ask.fw) {
    const s = find(statuses, "ipc_fw_status_", ask.fw);
    if (s) mock.set(s);
  }
}
