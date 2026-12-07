import type { ReactNode } from "react";
import { useService } from "../state/ServiceProvider";
import { ConnectingState, NoDeviceState, ServiceDownState } from "./States";

/** Renders children only when a keyboard is linked; otherwise the matching empty state. */
export function DeviceGate({ children }: { children: ReactNode }) {
  const { availability, link } = useService();
  switch (availability) {
    case "connecting":
      return <ConnectingState />;
    case "service-down":
      return <ServiceDownState />;
    case "no-device":
      return <NoDeviceState link={link} />;
    case "linked":
      return <>{children}</>;
  }
}
