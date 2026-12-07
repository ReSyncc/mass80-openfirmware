// Wire types of `plugins.*` (host/docs/IPC.md).

export interface PluginEntry {
  id: string;
  name: string;
  version: string;
  enabled: boolean;
  running: boolean;
  has_device: boolean;
  has_host: boolean;
  host_loaded: boolean;
  /** The manifest's description (trimmed, at most 1024 bytes); null when it has none or the service holds no copy; absent from a service before gaps1 row 18. */
  description?: string | null;
}

export interface PluginsInstallResult {
  id: string;
  name: string;
  version: string;
  files: number;
  bytes: number;
  enabled: boolean;
}
