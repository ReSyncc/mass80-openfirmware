/**
 * What a feature's real client slice (`src/features/<name>/client.ts`) gets to reach the service.
 * Both methods reject with `ServiceError`. Provided by `TauriServiceClient`; tests can pass a fake.
 */
export interface Transport {
  /**
   * Any m80d JSON-RPC method by its wire name (`"power.get"`), params forwarded unchanged (default
   * `{}`), result returned unchanged. Goes through the generic `rpc` command of src-tauri, so new
   * methods need no Rust change. Use this in new features.
   */
  rpc<T = unknown>(method: string, params?: Record<string, unknown>): Promise<T>;
  /**
   * A dedicated src-tauri command (`"plugins_list"`), for the methods that had one before the
   * generic `rpc` command existed.
   */
  command<T = unknown>(name: string, args?: Record<string, unknown>): Promise<T>;
}
