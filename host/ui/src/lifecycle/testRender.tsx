// Rendering helper for this folder's tests: the app's providers with a lifecycle mock in a fixture's state and an
// injected copy function (no test touches the real clipboard), and the MockServiceClient the page runs on.
import { render } from "@testing-library/react";
import type { ReactElement } from "react";
import { MockServiceClient, type MockOptions } from "../service/mockClient";
import { ServiceProvider } from "../state/ServiceProvider";
import { ToastProvider } from "../state/Toasts";
import { stateFixture } from "./demoData";
import { LifecycleProvider } from "./LifecycleProvider";
import { MockLifecycleClient } from "./mockLifecycle";
import type { LoginItem, ServiceLifecycle } from "./types";

export interface Rendered {
  service: MockServiceClient;
  lifecycle: MockLifecycleClient;
  copied: string[];
}

/**
 * `state`: a fixture name (`app_service_state_<name>.json`) or a lifecycle (a test changes a fixture's fields).
 * The service is up unless `opts.connected` is false (every state but `running` has no confirmed connection).
 */
export function renderLifecycle(ui: ReactElement, state: string | ServiceLifecycle, opts: MockOptions = {}, login: Partial<LoginItem> = {}) {
  const lifecycle = MockLifecycleClient.fromFixture(typeof state === "string" ? state : "running");
  if (typeof state !== "string") lifecycle.current = state;
  lifecycle.loginItemState = { ...lifecycle.loginItemState, ...login };
  const service = new MockServiceClient(opts);
  const copied: string[] = [];
  const copy = async (text: string) => {
    copied.push(text);
  };
  const result = render(
    <ToastProvider>
      <ServiceProvider client={service}>
        <LifecycleProvider client={lifecycle} copy={copy}>
          {ui}
        </LifecycleProvider>
      </ServiceProvider>
    </ToastProvider>,
  );
  return { service, lifecycle, copied, ...result } satisfies Rendered & object;
}

/** A copy of a fixture state with fields changed. */
export const variant = (name: string, change: (s: ServiceLifecycle) => void): ServiceLifecycle => {
  const s = stateFixture(name);
  change(s);
  return s;
};
