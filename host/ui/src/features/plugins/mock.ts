import { ServiceError } from "../../service/errors";
import type { MethodName, MockOptions, MockServiceClient } from "../../service/mockClient";
import type { PluginsClient } from "./client";
import type { PluginEntry, PluginsInstallResult } from "./types";

declare module "../../service/mockClient" {
  interface MockOptions {
    plugins?: PluginEntry[];
  }
  interface MockServiceClient {
    /** Plugins installed on the mock device. */
    plugins: PluginEntry[];
  }
}

export const DEMO_PLUGINS: PluginEntry[] = [
  { id: "dev.example.clock", name: "Big Clock", version: "1.2.0", enabled: true, running: true, has_device: true, has_host: false, host_loaded: false, description: "A large clock with the date, for across the room." },
  { id: "dev.example.weather", name: "Weather", version: "0.3.1", enabled: false, running: false, has_device: true, has_host: true, host_loaded: false },
];

export function pluginsMock(m: MockServiceClient, opts: MockOptions): PluginsClient {
  m.plugins = (opts.plugins ?? []).map((p) => ({ ...p }));

  const setPlugin = async (method: MethodName, id: string, f: (p: PluginEntry) => void): Promise<void> => {
    await m.enter(method, [id]);
    const p = m.plugins.find((x) => x.id === id);
    if (!p) throw ServiceError.rpc(-32001, "device error: not found", { device_code: 4, device_error: "not found" });
    f(p);
  };

  return {
    async pluginsList() {
      await m.enter("pluginsList", []);
      return m.plugins.map((p) => ({ ...p }));
    },
    async pluginsInstall(path, enable): Promise<PluginsInstallResult> {
      await m.enter("pluginsInstall", [path, enable]);
      const id = `dev.example.${path.split("/").filter(Boolean).pop() ?? "plugin"}`;
      m.plugins = [
        ...m.plugins.filter((p) => p.id !== id),
        { id, name: id, version: "1.0.0", enabled: enable, running: enable, has_device: true, has_host: false, host_loaded: false },
      ];
      return { id, name: id, version: "1.0.0", files: 2, bytes: 1024, enabled: enable };
    },
    pluginsEnable: (id) =>
      setPlugin("pluginsEnable", id, (p) => {
        p.enabled = true;
        p.running = true;
      }),
    pluginsDisable: (id) =>
      setPlugin("pluginsDisable", id, (p) => {
        p.enabled = false;
        p.running = false;
      }),
    pluginsUninstall: async (id) => {
      await setPlugin("pluginsUninstall", id, () => {});
      m.plugins = m.plugins.filter((p) => p.id !== id);
    },
  };
}
