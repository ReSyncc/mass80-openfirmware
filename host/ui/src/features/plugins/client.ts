import type { Transport } from "../../service/transport";
import type { PluginEntry, PluginsInstallResult } from "./types";

/** Methods this feature adds to `ServiceClient`. */
export interface PluginsClient {
  pluginsList(): Promise<PluginEntry[]>;
  pluginsInstall(path: string, enable: boolean): Promise<PluginsInstallResult>;
  pluginsEnable(id: string): Promise<void>;
  pluginsDisable(id: string): Promise<void>;
  pluginsUninstall(id: string): Promise<void>;
}

declare module "../../service/client" {
  interface ServiceClient extends PluginsClient {}
}

export const pluginsClient = (t: Transport): PluginsClient => ({
  pluginsList: async () => (await t.command<{ plugins: PluginEntry[] }>("plugins_list")).plugins,
  pluginsInstall: (path, enable) => t.command<PluginsInstallResult>("plugins_install", { path, enable }),
  pluginsEnable: async (id) => {
    await t.command("plugins_enable", { id });
  },
  pluginsDisable: async (id) => {
    await t.command("plugins_disable", { id });
  },
  pluginsUninstall: async (id) => {
    await t.command("plugins_uninstall", { id });
  },
});
