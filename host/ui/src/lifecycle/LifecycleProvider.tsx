import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { LifecycleClient } from "./client";
import type { LoginItem, ServiceLifecycle } from "./types";

/** Puts text on the clipboard; rejects when it cannot. Injected so tests never touch the real clipboard. */
export type CopyFn = (text: string) => Promise<void>;

const systemCopy: CopyFn = async (text) => {
  if (typeof navigator === "undefined" || !navigator.clipboard) throw new Error("the clipboard is not available");
  await navigator.clipboard.writeText(text);
};

export interface LifecycleState {
  client: LifecycleClient;
  /** The Supervisor's last state; null until the first answer. */
  lifecycle: ServiceLifecycle | null;
  /** The login item as the app last read it; null until the first answer. */
  loginItem: LoginItem | null;
  copy: CopyFn;
  /** Takes a state a command returned (the event for the same change may or may not come first). */
  adopt: (s: ServiceLifecycle) => void;
  adoptLoginItem: (l: LoginItem) => void;
}

const Ctx = createContext<LifecycleState | null>(null);

/**
 * The app's lifecycle client and what it last said, for the screens (inside the service provider; main.tsx,
 * test/render.tsx). It reads `service_state` once, follows `m80:service`, and reads `login_item` at start and
 * whenever the state or the notice changes (the first-run step and the repair change the login item).
 */
export function LifecycleProvider({ client, copy, children }: { client: LifecycleClient; copy?: CopyFn; children: ReactNode }) {
  const [lifecycle, setLifecycle] = useState<ServiceLifecycle | null>(null);
  const [loginItem, setLoginItem] = useState<LoginItem | null>(null);
  const heard = useRef(false);

  useEffect(() => {
    let alive = true;
    heard.current = false;
    const off = client.subscribe((s) => {
      if (!alive) return;
      heard.current = true;
      setLifecycle(s);
    });
    client
      .state()
      .then((s) => {
        if (alive && !heard.current) setLifecycle(s);
      })
      .catch(() => {});
    return () => {
      alive = false;
      off();
    };
  }, [client]);

  const state = lifecycle?.state;
  const notice = lifecycle?.notice;
  useEffect(() => {
    let alive = true;
    client
      .loginItem()
      .then((l) => {
        if (alive) setLoginItem(l);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [client, state, notice]);

  const adopt = useCallback((s: ServiceLifecycle) => {
    heard.current = true;
    setLifecycle(s);
  }, []);

  const value = useMemo<LifecycleState>(
    () => ({ client, lifecycle, loginItem, copy: copy ?? systemCopy, adopt, adoptLoginItem: setLoginItem }),
    [client, lifecycle, loginItem, copy, adopt],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

/** The lifecycle client and the state it last reported. */
export function useLifecycle(): LifecycleState {
  const v = useContext(Ctx);
  if (!v) throw new Error("useLifecycle outside a LifecycleProvider");
  return v;
}
