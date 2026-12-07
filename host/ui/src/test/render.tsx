import { render } from "@testing-library/react";
import type { ReactElement } from "react";
import { FwProvider } from "../fw/FwProvider";
import { MockFwClient } from "../fw/mockFw";
import { LifecycleProvider } from "../lifecycle/LifecycleProvider";
import { MockLifecycleClient } from "../lifecycle/mockLifecycle";
import { DEMO_DEVICE_LINK, DEMO_WAITING_LINK, MockServiceClient, type MockOptions } from "../service/mockClient";
import { ServiceProvider } from "../state/ServiceProvider";
import { ToastProvider } from "../state/Toasts";

export { DEMO_DEVICE_LINK, DEMO_WAITING_LINK };

export function renderWith(
  ui: ReactElement,
  opts: MockOptions = {},
  client = new MockServiceClient(opts),
  lifecycle = new MockLifecycleClient(),
  fw = new MockFwClient(),
) {
  const result = render(
    <ToastProvider>
      <ServiceProvider client={client}>
        <LifecycleProvider client={lifecycle}>
          <FwProvider client={fw}>{ui}</FwProvider>
        </LifecycleProvider>
      </ServiceProvider>
    </ToastProvider>,
  );
  return { client, lifecycle, fw, ...result };
}
