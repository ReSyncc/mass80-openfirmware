import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";
import { resetKeyboardRestart } from "../features/device/restart";

afterEach(() => {
  cleanup();
  resetKeyboardRestart();
  window.location.hash = "";
});
