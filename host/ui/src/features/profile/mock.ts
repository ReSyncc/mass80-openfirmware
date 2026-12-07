import { ServiceError } from "../../service/errors";
import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { ProfileClient } from "./client";
import type { Profile, Scope } from "./types";

// This feature's mock state and constructor options, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    profileState?: Profile;
    /** Scope `profileThemeScope` answers (default `global`). */
    profileThemeScopeState?: Scope;
  }
  interface MockServiceClient {
    /** What `profileGet` resolves to; rename and forget update it. */
    profileState: Profile;
    profileThemeScopeState: Scope;
    /** What the native dialogs answer (null = cancelled). */
    profilePicked: { save: string | null; file: string | null };
    /** Bytes `profileExport` reports. */
    profileExportBytes: number;
  }
}

const OWN = "000102030405060708090a0b0c0d0e0f";
const DEMO: Profile = {
  host_id: OWN,
  name: "Studio Mac",
  rev: "ba334df4ccf02199",
  synced: true,
  syncing: false,
  last_sync_ms: Date.now() - 3_600_000,
  error: null,
  sections: [{ name: "theme", bytes: 131, sha256: null, error: null }],
  active_on_device: { host_id: OWN, rev: "ba334df4ccf02199", source: "sync" },
  device_profiles: [
    { host_id: OWN, name: "Studio Mac", rev: "ba334df4ccf02199", bytes: 1_468_006, last_used: Math.floor(Date.now() / 1000) },
    { host_id: "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf", name: "Work Laptop", rev: "afeb709bae33cfc5", bytes: 2_202_009, last_used: Math.floor(Date.now() / 1000) - 86_400 },
  ],
};

const encoder = new TextEncoder();

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function profileMock(m: MockServiceClient, opts: MockOptions): ProfileClient {
  m.profileState = opts.profileState ?? structuredClone(DEMO);
  m.profileThemeScopeState = opts.profileThemeScopeState ?? "global";
  m.profilePicked = { save: null, file: null };
  m.profileExportBytes = 1342;
  return {
    async profileGet() {
      await m.enter("profileGet", []);
      return structuredClone(m.profileState);
    },
    async profileRename(name) {
      await m.enter("profileRename", [name]);
      const n = name.trim();
      // eslint-disable-next-line no-control-regex
      if (n === "" || encoder.encode(n).length > 48 || /[\u0000-\u001f\u007f]/.test(n)) {
        throw ServiceError.rpc(-32602, "invalid name", { key: "name" });
      }
      m.profileState.name = n;
      return { name: n };
    },
    async profileExport(path) {
      await m.enter("profileExport", [path]);
      return { path, bytes: m.profileExportBytes };
    },
    async profileImport(path) {
      await m.enter("profileImport", [path]);
      return { parts: ["theme"] };
    },
    async profileForgetOnDevice(hostId) {
      await m.enter("profileForgetOnDevice", [hostId]);
      if (hostId === m.profileState.host_id) {
        throw ServiceError.rpc(-32602, "this computer's own profile cannot be forgotten", { key: "host_id", reason: "own" });
      }
      m.profileState.device_profiles = m.profileState.device_profiles.filter((d) => d.host_id !== hostId);
      return {};
    },
    async profileThemeScope() {
      await m.enter("profileThemeScope", []);
      return m.profileThemeScopeState;
    },
    async profileSetThemeScope(scope) {
      await m.enter("profileSetThemeScope", [scope]);
      m.profileThemeScopeState = scope;
    },
    async profilePickSavePath(defaultName) {
      await m.enter("profilePickSavePath", [defaultName]);
      return m.profilePicked.save;
    },
    async profilePickImportFile() {
      await m.enter("profilePickImportFile", []);
      return m.profilePicked.file;
    },
  };
}
