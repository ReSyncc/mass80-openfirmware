import { describe, expect, it } from "vitest";
import { ServiceError } from "../service/errors";
import { MockServiceClient, type MethodName } from "../service/mockClient";
import type { Transport } from "../service/transport";
import type { Feature } from "./feature";
import { FEATURE_ROOTS, FEATURE_TOPICS, FEATURES } from "./registry";

// Checks every feature in src/features/*/ against the conventions, so a new feature is covered
// without editing this file.

const byPath = import.meta.glob<Feature>("./*/index.ts", { eager: true, import: "default" });
const CORE = ["connectionState", "status", "devicesList", "pickFolder", "pickFile", "subscribe"];
const unusedTransport: Transport = {
  rpc: () => Promise.reject(new Error("not called")),
  command: () => Promise.reject(new Error("not called")),
};

const clientMethods = (f: Feature) => Object.keys(f.client?.(unusedTransport) ?? {}).sort();
const mockMethods = (f: Feature) => Object.keys(f.mock?.(new MockServiceClient(), {}) ?? {}).sort();

describe("feature registry", () => {
  it("finds every feature folder, with its folder name as id", () => {
    expect(FEATURES.length).toBe(Object.keys(byPath).length);
    for (const [path, f] of Object.entries(byPath)) expect(path).toBe(`./${f.id}/index.ts`);
    expect(FEATURES.map((f) => f.id)).toEqual(expect.arrayContaining(["overview", "stats", "settings", "plugins", "files"]));
  });

  it.each(FEATURES.map((f) => [f.id, f] as const))("%s: client and mock slices implement the same methods", (_id, f) => {
    expect(mockMethods(f)).toEqual(clientMethods(f));
  });

  it("no two features (or the core) define the same method", () => {
    const all = [...CORE, ...FEATURES.flatMap(clientMethods)];
    expect(all.filter((m, i) => all.indexOf(m) !== i)).toEqual([]);
  });

  it.each(FEATURES.filter((f) => f.mock).map((f) => [f.id, f] as const))(
    "%s: mock methods go through the shared instrumentation",
    async (_id, f) => {
      for (const name of mockMethods(f) as MethodName[]) {
        const client = new MockServiceClient({ connected: false });
        const method = client[name] as (...args: unknown[]) => Promise<unknown>;
        const err = await method.call(client).catch((e: unknown) => e);
        expect(err, name).toBeInstanceOf(ServiceError);
        expect((err as ServiceError).kind, name).toBe("service_down");
        expect(client.calls.map((c) => c.method), name).toEqual([name]);
      }
    },
  );

  it("collects every feature's root (the shell root hook), once each", () => {
    expect(FEATURE_ROOTS.map((r) => r.id)).toEqual(FEATURES.filter((f) => f.root).map((f) => f.id));
    for (const { id, Root } of FEATURE_ROOTS) expect(typeof Root, id).toBe("function");
  });

  it("no two panels share a slot and an order (the UI panel slot); each is a component", () => {
    const keys = FEATURES.flatMap((f) => (f.panels ?? []).map((p) => `${p.slot}:${p.order}`));
    expect(keys.filter((k, i) => keys.indexOf(k) !== i)).toEqual([]);
    for (const f of FEATURES)
      for (const p of f.panels ?? []) {
        expect(p.slot, f.id).toMatch(/^[a-z][a-z0-9_]*$/);
        expect(typeof p.component, f.id).toBe("function");
      }
  });

  it("collects the declared notification topics", () => {
    const declared = FEATURES.flatMap((f) => f.topics ?? []);
    expect([...FEATURE_TOPICS].sort()).toEqual([...new Set(declared)].sort());
    for (const t of FEATURE_TOPICS) expect(t).toMatch(/^[a-z][a-z0-9_.]*$/);
  });
});
