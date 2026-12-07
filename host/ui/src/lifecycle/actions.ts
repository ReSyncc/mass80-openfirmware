import { useCallback, useRef, useState } from "react";
import { useToast } from "../state/Toasts";
import { errorMessage } from "./format";
import { useLifecycle } from "./LifecycleProvider";
import { S } from "./strings";

export type Busy = "start" | "restart" | "stop" | "login" | "copy" | null;

/**
 * The app commands the screens run, with the toasts the design words. One at a time (the bridge serialises them
 * too): while one runs `busy` names it and the others are no-ops. A command's answer is the new state, taken at once.
 */
export function useLifecycleActions() {
  const { client, copy, adopt, adoptLoginItem } = useLifecycle();
  const toast = useToast();
  const [busy, setBusy] = useState<Busy>(null);
  const running = useRef(false);

  const run = useCallback(
    async (what: Exclude<Busy, null>, fn: () => Promise<void>) => {
      if (running.current) return false;
      running.current = true;
      setBusy(what);
      try {
        await fn();
        return true;
      } finally {
        running.current = false;
        setBusy(null);
      }
    },
    [],
  );

  const lifecycleCommand = useCallback(
    (what: "start" | "restart" | "stop") =>
      run(what, async () => {
        try {
          adopt(await client[what]());
        } catch {
          // these commands never fail (ipc.md §3); the state event says what happened
        }
      }),
    [run, client, adopt],
  );

  const reveal = useCallback(
    async (what: "log" | "config") => {
      try {
        await client.reveal(what);
      } catch (e) {
        toast.error((what === "log" ? S.couldNotOpenLogs : S.couldNotShowConfig)(errorMessage(e)));
      }
    },
    [client, toast],
  );

  const copyDetails = useCallback(
    () =>
      run("copy", async () => {
        try {
          await copy(await client.details());
          toast.info(S.detailsCopied);
        } catch (e) {
          toast.error(S.couldNotCopy(errorMessage(e)));
        }
      }),
    [run, client, copy, toast],
  );

  /** `set_login_item`; on an error the toast says why and the caller's view stays as it was. */
  const setLoginItem = useCallback(
    (enabled: boolean) =>
      run("login", async () => {
        try {
          adoptLoginItem(await client.setLoginItem(enabled));
        } catch (e) {
          toast.error(S.loginError(errorMessage(e)));
        }
      }),
    [run, client, adoptLoginItem, toast],
  );

  /** "Use this app’s copy": `use_this_copy`, then `restart_service` when the app offers it (README "Start at login row"). */
  const useThisCopy = useCallback(
    (canRestart: boolean) =>
      run("login", async () => {
        try {
          adoptLoginItem(await client.useThisCopy());
        } catch (e) {
          toast.error(S.loginError(errorMessage(e)));
          return;
        }
        if (canRestart) {
          try {
            adopt(await client.restart());
          } catch {
            // see above
          }
        }
      }),
    [run, client, adopt, adoptLoginItem, toast],
  );

  return {
    busy,
    start: () => lifecycleCommand("start"),
    restart: () => lifecycleCommand("restart"),
    stop: () => lifecycleCommand("stop"),
    reveal,
    copyDetails,
    setLoginItem,
    useThisCopy,
  };
}
