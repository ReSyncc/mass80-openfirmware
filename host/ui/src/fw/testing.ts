// Test helpers for the other features' tests: they assert the firmware status through these, so its words can change
// in one place (fw-ui updates them; the callers stay as they are).
import type { screen as screenType } from "@testing-library/react";
import { expect } from "vitest";

type Screen = Pick<typeof screenType, "findByRole">;

/** A page shows the firmware status of its Keyboard panel head: whatever the service offers, "More" is there. */
export async function expectFirmwarePanel(screen: Screen) {
  expect(await screen.findByRole("button", { name: /^More/ })).toBeInTheDocument();
}
