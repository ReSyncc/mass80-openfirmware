import { useEffect, useState } from "react";
import { useLifecycle } from "../../lifecycle/LifecycleProvider";
import { detectPlatform, type Platform } from "./model";

/** The platform of this computer (the one the actions run on): the app's lifecycle `app.platform`, guessed from the web view until it answers. */
export function usePlatform(): Platform {
  const { client } = useLifecycle();
  const [p, setP] = useState<Platform>(detectPlatform);
  useEffect(() => {
    let live = true;
    client.state().then((s) => live && setP(s.app.platform)).catch(() => undefined);
    return () => {
      live = false;
    };
  }, [client]);
  return p;
}
