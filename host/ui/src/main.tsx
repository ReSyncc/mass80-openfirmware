import React from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { createFwClient } from "./fw/factory";
import { FwProvider } from "./fw/FwProvider";
import { createLifecycleClient } from "./lifecycle/factory";
import { LifecycleProvider } from "./lifecycle/LifecycleProvider";
import { createClient } from "./service/factory";
import { ServiceProvider } from "./state/ServiceProvider";
import { ToastProvider } from "./state/Toasts";
import "./styles/tokens.css"; // generated: the design tokens and the built-in default theme (graphite)
import "./styles/fonts.css";
import "./styles/global.css";

const client = createClient();

createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ToastProvider>
      <ServiceProvider client={client}>
        <LifecycleProvider client={createLifecycleClient()}>
          <FwProvider client={createFwClient()}>
            <App />
          </FwProvider>
        </LifecycleProvider>
      </ServiceProvider>
    </ToastProvider>
  </React.StrictMode>,
);
