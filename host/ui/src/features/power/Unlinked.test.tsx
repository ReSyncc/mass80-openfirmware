import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import setOk from "../../../../../docs/contracts/clock/fixtures/ipc_settings_set_unlinked_off.json";
import setBad from "../../../../../docs/contracts/clock/fixtures/ipc_settings_set_unlinked_off_error.json";
import { ServiceError } from "../../service/errors";
import { DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import { STATUS_POLL_MS } from "../../state/ServiceProvider";
import { Sleep, resetSleepView } from "./Sleep";
import { UNLINKED_DEBOUNCE_MS } from "./Unlinked";

const KEY = setOk.params.key;
const settle = () => flush(12);
async function advance(ms: number) {
  await act(async () => {
    vi.advanceTimersByTime(ms);
  });
  await flush();
}
async function render(opts: ConstructorParameters<typeof MockServiceClient>[0] = {}, client?: MockServiceClient) {
  const r = renderWith(<Sleep />, opts, client);
  await settle();
  return r;
}
const panel = () => screen.getByRole("region", { name: "Without a computer" });
const stepper = () => within(panel()).getByRole("spinbutton", { name: "Turn off the screen after" }) as HTMLInputElement;
const plus = () => fireEvent.click(within(panel()).getByRole("button", { name: "Longer" }));
const minus = () => fireEvent.click(within(panel()).getByRole("button", { name: "Shorter" }));
const typeIn = (text: string) => {
  fireEvent.change(stepper(), { target: { value: text } });
  fireEvent.keyDown(stepper(), { key: "Enter" });
};

beforeEach(() => {
  resetSleepView();
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

describe("Without a computer", () => {
  it("is a panel after Sleep with the pill, the row, its caption and the keyboard's value", async () => {
    await render();
    const names = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(names.indexOf("Without a computer")).toBe(names.indexOf("Sleep") + 1);
    expect(within(panel()).getByText("This keyboard")).toBeInTheDocument();
    expect(within(panel()).getByText("While no computer with the MASS80 service is connected. Touch still wakes it.")).toBeInTheDocument();
    expect(stepper().value).toBe("30 min");
    expect(stepper()).toBeEnabled();
  });

  it("the pill's tooltip says where the value is kept", async () => {
    await render();
    const pill = within(panel()).getByText("This keyboard");
    expect(pill).toHaveAttribute("tabindex", "0");
    expect(pill).toHaveAccessibleDescription("Kept on the keyboard, the same with every computer.");
  });

  it("plus and minus go along the rungs 5 min, 15 min, 30 min, 1 h, Never", async () => {
    const { client } = await render();
    plus();
    expect(stepper().value).toBe("1 h");
    plus();
    expect(stepper().value).toBe("Never");
    expect(stepper()).toHaveAttribute("aria-valuetext", "never");
    await advance(UNLINKED_DEBOUNCE_MS);
    expect(client.callsOf("settingsSet")).toEqual([[KEY, 0]]);
    minus();
    minus();
    minus();
    minus();
    expect(stepper().value).toBe("5 min");
  });

  it("sends the fixture's value 500 ms after the last change, once", async () => {
    const { client } = await render();
    minus();
    await advance(UNLINKED_DEBOUNCE_MS - 1);
    expect(client.callsOf("settingsSet")).toEqual([]);
    plus();
    expect(stepper().value).toBe("30 min");
    minus();
    await advance(UNLINKED_DEBOUNCE_MS - 1);
    expect(client.callsOf("settingsSet")).toEqual([]);
    await advance(1);
    expect(client.callsOf("settingsSet")).toEqual([[KEY, setOk.params.value]]);
    expect(client.unlinkedOffS).toBe(900);
  });

  it("a value set elsewhere shows as it is and steps to the rungs either side", async () => {
    await render({ unlinkedOffS: 600 });
    expect(stepper().value).toBe("10 min");
    plus();
    expect(stepper().value).toBe("15 min");
  });

  it("10 min: minus goes to 5 min", async () => {
    await render({ unlinkedOffS: 600 });
    minus();
    expect(stepper().value).toBe("5 min");
  });

  it("0 is Never", async () => {
    await render({ unlinkedOffS: 0 });
    expect(stepper().value).toBe("Never");
  });

  it("a typed value is whole minutes from 1 min to 24 h, else 'Use 1 min to 24 h.' and nothing is sent", async () => {
    const { client } = await render();
    for (const bad of ["30 s", "90 s", "25 h", "0"]) {
      typeIn(bad);
      await advance(UNLINKED_DEBOUNCE_MS);
      expect(within(panel()).getByRole("alert")).toHaveTextContent("Use 1 min to 24 h.");
      expect(client.callsOf("settingsSet")).toEqual([]);
    }
    expect(stepper()).toHaveAttribute("aria-invalid", "true");
    typeIn("10 min");
    expect(within(panel()).queryByRole("alert")).not.toBeInTheDocument();
    await advance(UNLINKED_DEBOUNCE_MS);
    expect(client.callsOf("settingsSet")).toEqual([[KEY, 600]]);
    typeIn("24 h");
    await advance(UNLINKED_DEBOUNCE_MS);
    expect(client.callsOf("settingsSet").at(-1)).toEqual([KEY, 86400]);
  });

  it("follows the settings_device notification in place, with the fixture's shape", async () => {
    const { client } = await render();
    act(() => client.notify("settings_device", { t_ms: 1794500020000, key: KEY, value: 3600, outcome: "ok", reason: null }));
    expect(stepper().value).toBe("1 h");
    act(() => client.notify("settings_device", { t_ms: 1794500020000, key: KEY, value: 0, outcome: "ok", reason: null }));
    expect(stepper().value).toBe("Never");
    // another key is not ours
    act(() => client.notify("settings_device", { t_ms: 1794500020000, key: "clock.h12", value: true, outcome: "ok", reason: null }));
    expect(stepper().value).toBe("Never");
  });

  it("a failed set: the toast, and the value goes back", async () => {
    const client = new MockServiceClient();
    client.fail("settingsSet", ServiceError.rpc(setBad.error.code, setBad.error.message, setBad.error.data));
    await render({}, client);
    minus();
    expect(stepper().value).toBe("15 min");
    await advance(UNLINKED_DEBOUNCE_MS);
    expect(screen.getByText(/Could not save sleep settings: /)).toBeInTheDocument();
    expect(stepper().value).toBe("30 min");
  });

  it("the keyboard going away keeps the last value read, disabled", async () => {
    const { client } = await render();
    expect(stepper().value).toBe("30 min");
    client.link = DEMO_WAITING_LINK;
    await advance(STATUS_POLL_MS + 1);
    expect(stepper()).toBeDisabled();
    expect(stepper().value).toBe("30 min");
    expect(within(panel()).getByText("Connect the keyboard to change this")).toBeInTheDocument();
  });

  it("no keyboard from the start: disabled and blank, 'Connect the keyboard to change this' before the pill", async () => {
    await render({ link: DEMO_WAITING_LINK });
    expect(stepper()).toBeDisabled();
    expect(stepper().value).toBe("");
    const head = within(panel()).getByText("Connect the keyboard to change this");
    expect(head.compareDocumentPosition(within(panel()).getByText("This keyboard")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("a firmware without the key (-32001, device_code 4): disabled and blank, tooltip 'Not available yet'", async () => {
    await render({ unlinkedOffS: null });
    expect(stepper()).toBeDisabled();
    expect(stepper().value).toBe("");
    expect(within(panel()).queryByText("Connect the keyboard to change this")).not.toBeInTheDocument();
    expect(stepper().closest("span[tabindex]")).toHaveAccessibleDescription("Not available yet");
  });
});
