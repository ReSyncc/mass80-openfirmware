import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { renderWith } from "./test/render";

// The UI shell root hook (feature.ts `root`; docs/contracts/theme/README.md "Seams this contract uses"): a
// feature's root is mounted once inside the service provider and lives as long as the app, whatever the route.
// A probe feature root is added to the real registry's roots here, as theme-ui's applier will be.

const probe = vi.hoisted(() => ({ mounts: 0, unmounts: 0, renders: 0 }));

vi.mock("./features/registry", async (importOriginal) => {
  const real = await importOriginal<typeof import("./features/registry")>();
  const { useEffect } = await import("react");
  const { useService } = await import("./state/ServiceProvider");
  function ProbeRoot() {
    const { availability } = useService(); // throws outside <ServiceProvider>
    probe.renders++;
    useEffect(() => {
      probe.mounts++;
      return () => {
        probe.unmounts++;
      };
    }, []);
    return <span data-testid="probe-root" data-availability={availability} hidden />;
  }
  return { ...real, FEATURE_ROOTS: [...real.FEATURE_ROOTS, { id: "probe", Root: ProbeRoot }] };
});

describe("feature roots", () => {
  it("mounts each root once, inside the service provider, for the app's lifetime", async () => {
    const { client, unmount } = renderWith(<App />);
    expect(screen.getAllByTestId("probe-root")).toHaveLength(1);
    expect(probe.mounts).toBe(1);

    const nav = screen.getByRole("navigation", { name: "Sections" });
    await userEvent.click(within(nav).getByRole("link", { name: "Stats" }));
    await screen.findByRole("heading", { level: 1, name: "Stats" });
    await userEvent.click(within(nav).getByRole("link", { name: "Device" }));
    await screen.findByRole("heading", { level: 1, name: "Device" });

    // it follows the service state like any component under the provider
    await act(async () => client.setConnected(false));
    expect(screen.getByTestId("probe-root")).toHaveAttribute("data-availability", "service-down");

    expect(screen.getAllByTestId("probe-root")).toHaveLength(1);
    expect(probe.mounts).toBe(1);
    expect(probe.unmounts).toBe(0);
    expect(probe.renders).toBeGreaterThan(1);

    unmount();
    expect(probe.unmounts).toBe(1);
  });
});
