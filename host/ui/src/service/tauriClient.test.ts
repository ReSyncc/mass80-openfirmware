import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ServiceEvent } from "./types";

const tauri = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listeners: new Map<string, (e: { payload: unknown }) => void>(),
}));

vi.mock("@tauri-apps/api/core", () => ({ invoke: tauri.invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, cb: (e: { payload: unknown }) => void) => {
    tauri.listeners.set(event, cb);
    return () => tauri.listeners.delete(event);
  }),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

const { open: openDialog } = await import("@tauri-apps/plugin-dialog");
const { TauriServiceClient, tauriTransport } = await import("./tauriClient");

const flush = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  tauri.invoke.mockReset();
  tauri.listeners.clear();
});

describe("TauriServiceClient", () => {
  it("maps the existing methods to their dedicated commands", async () => {
    const c = new TauriServiceClient();
    tauri.invoke.mockResolvedValue({ plugins: [{ id: "a" }] });
    expect(await c.pluginsList()).toEqual([{ id: "a" }]);
    tauri.invoke.mockResolvedValue({});
    await c.filesPush("/l", "/r");
    await c.settingsSet("brightness", 40);
    await c.pluginsInstall("/p", true);
    await c.status();
    expect(tauri.invoke.mock.calls).toEqual([
      ["plugins_list", undefined],
      ["rpc", { method: "files.push", params: { local: "/l", remote: "/r" } }],
      ["settings_set", { key: "brightness", value: 40 }],
      ["plugins_install", { path: "/p", enable: true }],
      ["status", undefined],
    ]);
  });

  it("pickFolder passes an optional starting folder to the system dialog; pickFile has none", async () => {
    const c = new TauriServiceClient();
    vi.mocked(openDialog).mockResolvedValue("/Applications/Notes.app");
    expect(await c.pickFolder("/Applications")).toBe("/Applications/Notes.app");
    await c.pickFolder();
    await c.pickFile();
    expect(vi.mocked(openDialog).mock.calls).toEqual([
      [{ directory: true, multiple: false, defaultPath: "/Applications" }],
      [{ directory: true, multiple: false }],
      [{ directory: false, multiple: false }],
    ]);
  });

  it("devices.select goes through the generic rpc command with the device id (or null)", async () => {
    const c = new TauriServiceClient();
    tauri.invoke.mockResolvedValue({});
    await c.devicesSelect("0a0b0c0d0e0f");
    await c.devicesSelect(null);
    await c.activityRecent({ limit: 5 });
    expect(tauri.invoke.mock.calls).toEqual([
      ["rpc", { method: "devices.select", params: { device_id: "0a0b0c0d0e0f" } }],
      ["rpc", { method: "devices.select", params: { device_id: null } }],
      ["rpc", { method: "activity.recent", params: { limit: 5 } }],
    ]);
  });

  it("forwards any method through the generic rpc command", async () => {
    tauri.invoke.mockResolvedValue({ ok: 1 });
    expect(await tauriTransport.rpc("power.get")).toEqual({ ok: 1 });
    await tauriTransport.rpc("power.override", { mode: "awake", for_s: 60 });
    expect(tauri.invoke.mock.calls).toEqual([
      ["rpc", { method: "power.get", params: {} }],
      ["rpc", { method: "power.override", params: { mode: "awake", for_s: 60 } }],
    ]);
  });

  it("turns bridge errors into ServiceErrors", async () => {
    tauri.invoke.mockRejectedValue({ kind: "rpc", code: -32602, message: "bad", data: { key: "dim_level" } });
    await expect(tauriTransport.rpc("power.set_policy", {})).rejects.toMatchObject({ kind: "rpc", code: -32602, data: { key: "dim_level" } });
    tauri.invoke.mockRejectedValue({ kind: "service_down", message: "down" });
    await expect(tauriTransport.rpc("power.get")).rejects.toMatchObject({ kind: "service_down" });
  });

  it("delivers m80:notification events as notification events, next to the core ones", async () => {
    const c = new TauriServiceClient([]);
    const seen: ServiceEvent[] = [];
    c.subscribe((e) => seen.push(e));
    await flush();
    tauri.listeners.get("m80:link")!({ payload: { state: "linked" } });
    tauri.listeners.get("m80:notification")!({ payload: { method: "power", params: { display: { state: "dim" } } } });
    expect(seen).toEqual([
      { type: "link", link: { state: "linked" } },
      { type: "notification", method: "power", params: { display: { state: "dim" } } },
    ]);
    expect(tauri.invoke).not.toHaveBeenCalledWith("subscribe_topics", expect.anything());
  });

  it("asks the bridge once for the feature topics, after the listeners exist", async () => {
    tauri.invoke.mockResolvedValue({ topics: ["power"] });
    const c = new TauriServiceClient(["power"]);
    const unsub = c.subscribe(() => {});
    c.subscribe(() => {});
    await flush();
    expect(tauri.invoke.mock.calls).toEqual([["subscribe_topics", { topics: ["power"] }]]);
    expect(tauri.listeners.has("m80:notification")).toBe(true);
    unsub();
  });

  it("keeps working when the service rejects a topic", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    tauri.invoke.mockRejectedValueOnce({ kind: "rpc", code: -32602, message: "unknown topic" });
    const c = new TauriServiceClient(["nope"]);
    c.subscribe(() => {});
    await flush();
    expect(warn).toHaveBeenCalled();
    tauri.invoke.mockResolvedValue({ connected: true, endpoint: "x" });
    expect(await c.connectionState()).toEqual({ connected: true, endpoint: "x" });
    warn.mockRestore();
  });
});
