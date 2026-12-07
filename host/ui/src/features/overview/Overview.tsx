import { hashFor } from "../../hashRoute";
import { PageHeader } from "../../components/PageHeader";
import { ConnectingState, NoDeviceState, ServiceDownState } from "../../components/States";
import { useEffectiveSafeMode } from "../../fw/context";
import { ServicePanel } from "../../lifecycle/ServicePanel";
import { useServiceView } from "../../lifecycle/view";
import { useService } from "../../state/ServiceProvider";
import { useActivity } from "../activity/useActivity";
import { useComputerName, usePower } from "./hooks";
import { KeyboardPanel } from "./KeyboardPanel";
import styles from "./Overview.module.css";
import { RecentPanel } from "./RecentPanel";
import { SafeModeBanner } from "./SafeModeBanner";
import { ShowingPanel } from "./ShowingPanel";

const open = (route: string, params?: Record<string, string>) => () => {
  window.location.hash = hashFor(route, params);
};

/** The panels of a running service (overview.md "Layout"). */
function Panels() {
  const { availability, link } = useService();
  const safeMode = useEffectiveSafeMode();
  const dev = availability === "linked" ? (link?.device ?? null) : null;
  const computer = useComputerName(true);
  const power = usePower(true);
  const activity = useActivity(5);

  // No keyboard and not in safe mode: the whole body is the no-keyboard state (under the problem banners).
  if (availability === "no-device" && !safeMode) return <NoDeviceState link={link} />;

  return (
    <div className={styles.grid}>
      {dev ? <KeyboardPanel info={dev} computer={computer} /> : <SafeModeBanner />}
      <ServicePanel variant="overview" />
      <ShowingPanel power={power} info={dev} computer={computer} onOpenSleep={open("sleep")} />
      <RecentPanel activity={activity} computer={computer} onOpenActivity={open("deck", { panel: "activity" })} />
    </div>
  );
}

/** The Overview: is everything working? (design/screens/desktop/overview.md) */
export function Overview() {
  const { availability } = useService();
  const view = useServiceView();
  const header = <PageHeader title="Overview" />;

  if (availability === "connecting" || view.state === "checking") {
    return (
      <>
        {header}
        <ConnectingState />
      </>
    );
  }
  // Every state but running replaces the body with its service body (states.md).
  if (availability === "service-down" || view.state !== "running") {
    return (
      <>
        {header}
        <ServiceDownState />
      </>
    );
  }
  return (
    <>
      {header}
      <Panels />
    </>
  );
}
