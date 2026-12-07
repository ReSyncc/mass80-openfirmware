import { useEffect, useRef } from "react";
import { useService } from "./ServiceProvider";

/**
 * Calls `handler` with the params of every m80d notification named `method` (e.g. `"power"`).
 * The topic must be declared in the feature's `index.ts` (`topics: ["power"]`) so the bridge
 * subscribes it. Params arrive unchanged from the wire; validate what you use. The latest
 * `handler` is used without re-subscribing.
 */
export function useNotification<T = unknown>(method: string, handler: (params: T) => void): void {
  const { client } = useService();
  const latest = useRef(handler);
  useEffect(() => {
    latest.current = handler;
  });
  useEffect(
    () =>
      client.subscribe((e) => {
        if (e.type === "notification" && e.method === method) latest.current(e.params as T);
      }),
    [client, method],
  );
}
