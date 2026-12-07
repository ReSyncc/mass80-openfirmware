import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import getFixture from "../../../../../docs/contracts/power/fixtures/ipc_power_get.json";
import displayNotification from "../../../../../docs/contracts/power/fixtures/ipc_power_notification_display.json";
import overrideNotification from "../../../../../docs/contracts/power/fixtures/ipc_power_notification_override.json";
import userNotification from "../../../../../docs/contracts/power/fixtures/ipc_power_notification_user.json";
import { ServiceError } from "../../service/errors";
import { DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import ipcGet from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_get.json";
import ipcGetSlot from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_get_slot.json";
import ipcNotificationPolicy from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_notification_policy.json";
import ipcBrightnessError from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_set_policy_brightness_error.json";
import ipcRefreshOld from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_refresh_old_firmware_error.json";
import ipcRefreshNotOn from "../../../../../docs/contracts/gaps1/fixtures/ipc_power_refresh_not_on_error.json";
import { BRIGHTNESS_DEBOUNCE_MS, CLEARING_MS, SLEEP_DEBOUNCE_MS, Sleep, resetSleepView } from "./Sleep";
import type { PowerState } from "./types";
import { expectServiceBody } from "../../lifecycle/testing";

const FIXTURE = getFixture as unknown as PowerState;
const T0 = FIXTURE.display!.since_ms + 30_000;

const base = (over: Partial<PowerState> = {}): PowerState => ({ ...structuredClone(FIXTURE), ...over });

async function settle() {
  await flush(12);
}
async function advance(ms: number) {
  await act(async () => {
    vi.advanceTimersByTime(ms);
  });
  await flush();
}
async function render(opts: Parameters<typeof renderWith>[1] = {}, client?: MockServiceClient) {
  const r = renderWith(<Sleep />, { powerState: base(), ...opts }, client);
  await settle();
  return r;
}
const slider = () => screen.getByRole("slider", { name: "Brightness" });
const LOCK_NAME: Record<string, string> = { off: "Turn off", dim: "Dim", stay: "Stay on" };
/** Types a duration into a stepper and commits it with Enter ("90 s", "7 min", or a bare number of the unit showing). */
const type = (label: string, text: string) => {
  const f = screen.getByRole("spinbutton", { name: label });
  fireEvent.change(f, { target: { value: text } });
  fireEvent.keyDown(f, { key: "Enter" });
};
const spin = (label: string) => screen.getByRole("spinbutton", { name: label });
const change = (label: string, value: string) => {
  if (label === "Brightness") fireEvent.change(slider(), { target: { value } });
  else if (label === "Dim level") fireEvent.change(screen.getByRole("slider", { name: "Dim level" }), { target: { value } });
  else if (label === "When the computer locks") fireEvent.click(screen.getByRole("radio", { name: LOCK_NAME[value]! }));
  else type(label, value);
};
const lastPolicyCall = (c: MockServiceClient) => c.callsOf("powerSetPolicy").at(-1);

beforeEach(() => {
  resetSleepView();
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});
afterEach(() => vi.useRealTimers());

describe("Sleep: states", () => {
  it("shows service-down", async () => {
    renderWith(<Sleep />, { connected: false });
    await settle();
    await expectServiceBody(screen);
  });

  it("with no keyboard the policy stays editable and the live parts are off", async () => {
    const { client } = await render({ link: DEMO_WAITING_LINK, powerState: base({ display: null }) });
    expect(screen.queryByText("No keyboard found")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Dim after")).toBeEnabled();
    expect(slider()).toBeEnabled();
    expect(screen.getByText("Not connected")).toBeInTheDocument();
    expect(screen.getByText("The keyboard is not connected.")).toBeInTheDocument();
    expect(screen.getByText("History appears when the keyboard is connected.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sleep now" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Keep awake for 1 hour" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Clear ghosting" })).toHaveAttribute("aria-disabled", "true");
    change("Dim level", "40");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 40 }]]);
  });

  it("reports a load error and retries", async () => {
    const client = new MockServiceClient({ powerState: base() });
    client.fail("powerGet", ServiceError.rpc(-32002, "timeout"));
    renderWith(<Sleep />, {}, client);
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent(/did not answer in time/);
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    await settle();
    expect(screen.getByLabelText("Dim after")).toBeInTheDocument();
  });

  it("explains a missing display state", async () => {
    await render({ powerState: base({ display: null }) });
    expect(screen.getByText(/has not reported its screen state/)).toBeInTheDocument();
  });
});

describe("Sleep: loading from the fixture", () => {
  it("fills the indicator and the form", async () => {
    await render();
    expect(screen.getByTestId("display-state")).toHaveTextContent("On");
    expect(screen.getByText(/You are using the computer/)).toBeInTheDocument();
    expect(screen.getByText(/· 30 s$/)).toBeInTheDocument();
    expect(screen.getByTestId("user-state")).toHaveTextContent("Active");
    // 120 s and 300 s are shown in minutes, 600 s in minutes, 30 s in seconds.
    expect(spin("Dim after")).toHaveValue("2 min");
    expect(spin("Dim after")).toHaveAttribute("aria-valuenow", "120");
    expect(spin("Turn off after")).toHaveValue("5 min");
    expect(spin("Stay awake after a touch")).toHaveValue("30 s");
    expect(spin("Static content limit")).toHaveValue("10 min");
    expect(screen.getByLabelText("Dim level")).toHaveValue("15");
    expect(screen.getByRole("radiogroup", { name: "When the computer locks" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Turn off" })).toBeChecked();
    expect(screen.getByLabelText("Wake on touch")).toBeChecked();
    expect(screen.getByLabelText("Always-on clock")).not.toBeChecked();
    expect(screen.getByLabelText("Pixel shift")).toBeChecked();
    expect(screen.getByRole("button", { name: "View: All computers" })).toBeInTheDocument();
    expect(screen.getByText(/No override is on/)).toBeInTheDocument();
  });

  it("uses hours for whole hours", async () => {
    const s = base();
    s.policy.off_after_s = 7200;
    await render({ powerState: s });
    expect(spin("Turn off after")).toHaveValue("2 h");
  });

  it("shows the computer's idle time", async () => {
    await render({ powerState: base({ user: { state: "idle", idle_s: 125 } }) });
    expect(screen.getByTestId("user-state")).toHaveTextContent("Idle for 2 min 5 s");
  });
});

describe("Sleep: saving", () => {
  it.each([
    ["Dim after", "1", { dim_after_s: 60 }], // a bare number is in the unit showing (minutes)
    ["Turn off after", "10", { off_after_s: 600 }],
    ["Stay awake after a touch", "45", { touch_awake_s: 45 }],
    ["Static content limit", "20", { static_limit_s: 1200 }],
    ["Dim level", "40", { dim_level: 40 }],
    ["When the computer locks", "stay", { on_lock: "stay" }],
  ])("%s saves only its own key after the debounce", async (label, value, partial) => {
    const { client } = await render();
    change(label, value);
    await advance(SLEEP_DEBOUNCE_MS - 10);
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0);
    await advance(20);
    expect(client.callsOf("powerSetPolicy")).toEqual([[partial]]);
    expect(screen.getByText("Saved")).toBeInTheDocument();
  });

  it.each([
    ["Wake on touch", { wake_on_touch: false }],
    ["Always-on clock", { always_on_clock: true }],
    ["Pixel shift", { pixel_shift: false }],
  ])("switch %s saves", async (label, partial) => {
    const { client } = await render();
    expect(screen.getByRole("switch", { name: label })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("switch", { name: label }));
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[partial]]);
  });

  it("plus and minus step to the next and previous rung of the ladder and save", async () => {
    const { client } = await render();
    const row = within(spin("Dim after").parentElement!);
    fireEvent.click(row.getByRole("button", { name: "Longer" }));
    expect(spin("Dim after")).toHaveValue("3 min");
    fireEvent.click(row.getByRole("button", { name: "Longer" }));
    expect(spin("Dim after")).toHaveValue("5 min");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_after_s: 300 }]]);
  });

  it("Up on the spin button steps a rung (Turn off after goes from 5 to 10 min)", async () => {
    const { client } = await render();
    fireEvent.keyDown(spin("Turn off after"), { key: "ArrowUp" });
    expect(spin("Turn off after")).toHaveValue("10 min");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ off_after_s: 600 }]]);
  });

  it("accepts fractional minutes that are whole seconds", async () => {
    const { client } = await render();
    change("Dim after", "1.5");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(lastPolicyCall(client)).toEqual([{ dim_after_s: 90 }]);
  });

  it("batches several quick edits into one partial policy", async () => {
    const { client } = await render();
    change("Dim level", "30");
    await advance(200);
    change("Dim level", "35");
    fireEvent.click(screen.getByRole("switch", { name: "Pixel shift" }));
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 35, pixel_shift: false }]]);
  });

  it("flushes a pending change when leaving the screen", async () => {
    const { client, unmount } = await render();
    change("Dim level", "50");
    unmount();
    await flush();
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 50 }]]);
  });

  it("toasts when saving fails for another reason", async () => {
    const { client } = await render();
    client.fail("powerSetPolicy", ServiceError.rpc(-32002, "timeout"));
    change("Dim level", "50");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(screen.getByText(/Could not save sleep settings: The keyboard did not answer/)).toBeInTheDocument();
    expect(screen.getByText("Could not save")).toBeInTheDocument();
  });
});

describe("Sleep: validation", () => {
  it.each([
    ["Dim after", "4 s", /Use 5 s to 24 h\./],
    ["Dim after", "100000 s", /Use /],
    ["Turn off after", "", /whole number/],
    ["Stay awake after a touch", "3601 s", /Use /],
    ["Static content limit", "59 s", /Use 1 min to 24 h\./],
  ])("%s = %s is rejected on the field and not sent", async (label, value, msg) => {
    const { client } = await render();
    change(label, value);
    await advance(SLEEP_DEBOUNCE_MS + 1);
    const input = spin(label);
    expect(input).toBeInvalid();
    expect(screen.getAllByRole("alert").some((a) => msg.test(a.textContent ?? ""))).toBe(true);
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0);
  });

  it("dim level slider stays within 1..100", async () => {
    await render();
    const s = screen.getByLabelText("Dim level");
    expect(s).toHaveAttribute("min", "1");
    expect(s).toHaveAttribute("max", "100");
  });

  it("raising Dim after above Turn off after raises Turn off after with it, in the same save", async () => {
    const { client } = await render();
    change("Dim after", "10"); // 10 min > off 5 min
    expect(spin("Turn off after")).toHaveValue("10 min");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_after_s: 600, off_after_s: 600 }]]);
    expect(spin("Turn off after")).toBeValid();
  });

  it("Turn off after cannot be stepped below Dim after", async () => {
    await render();
    const row = within(spin("Turn off after").parentElement!);
    fireEvent.click(row.getByRole("button", { name: "Shorter" }));
    fireEvent.click(row.getByRole("button", { name: "Shorter" }));
    fireEvent.click(row.getByRole("button", { name: "Shorter" }));
    expect(spin("Turn off after")).toHaveValue("2 min"); // Dim after is 2 min
    expect(row.getByRole("button", { name: "Shorter" })).toHaveAttribute("aria-disabled", "true");
  });

  it("a typed Turn off after shorter than Dim after: the hint turns to the error, nothing is sent for either", async () => {
    const { client } = await render();
    change("Turn off after", "1"); // 1 min < dim 2 min
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(spin("Turn off after")).toBeInvalid();
    expect(screen.getByText("Never shorter than the dim time").className).toMatch(/captionError/); // the hint turns to the error colour
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0);
    // Fixing it sends the key.
    change("Turn off after", "15");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ off_after_s: 900 }]]);
    expect(spin("Turn off after")).toBeValid();
  });

  it("off equal to dim is allowed", async () => {
    const { client } = await render();
    change("Turn off after", "2");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ off_after_s: 120 }]]);
  });

  it("an invalid field does not hold back a valid one", async () => {
    const { client } = await render();
    change("Static content limit", "0.5"); // 30 s, below the 1 min minimum
    change("Dim level", "20");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 20 }]]);
  });

  it("maps a server error to the offending field and retries the rest", async () => {
    const { client } = await render();
    client.fail("powerSetPolicy", ServiceError.rpc(-32602, "dim_level out of range", { key: "dim_level" }));
    change("Dim level", "50");
    fireEvent.click(screen.getByRole("switch", { name: "Pixel shift" }));
    await advance(SLEEP_DEBOUNCE_MS + 1);
    const slider = screen.getByLabelText("Dim level");
    expect(slider).toBeInvalid();
    expect(screen.getByText("dim_level out of range")).toBeInTheDocument();
    expect(slider).toHaveValue("50");
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 50, pixel_shift: false }], [{ pixel_shift: false }]]);
    // editing the field clears the server error
    change("Dim level", "45");
    expect(screen.queryByText("dim_level out of range")).not.toBeInTheDocument();
  });

  it("the mock rejects what the service would", async () => {
    const c = new MockServiceClient({ powerState: base() });
    await expect(c.powerSetPolicy({ dim_level: 0 })).rejects.toMatchObject({ code: -32602, data: { key: "dim_level" } });
    await expect(c.powerSetPolicy({ off_after_s: 60 })).rejects.toMatchObject({ data: { key: "off_after_s" } });
  });
});

// ---- the gaps1 additions: rows 6 (brightness), 7 (the shared slot), 9 (Clear ghosting) ----

const withSlots = (over: Partial<PowerState> = {}): PowerState => ({ ...structuredClone(ipcGet.result), ...over }) as unknown as PowerState;
const sharedPolicy = (): PowerState["policy"] => structuredClone(ipcGetSlot.result.policy) as PowerState["policy"];
const STUDIO = { name: "Studio Mac" };
/** This computer on the shared slot, which holds no brightness. */
const g = () => withSlots({ scope: "global", slot: "global" });
const chooseView = async (name: string) => {
  fireEvent.click(screen.getByRole("button", { name: /^View:/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: new RegExp(`^${name}`) }));
  await settle();
};

describe("Sleep: scope", () => {
  it("opens on All computers and sends an edit of the shared value without a scope", async () => {
    const { client } = await render({ powerState: withSlots({ scope: "global", slot: "global", policy: sharedPolicy() }) });
    expect(screen.getByRole("button", { name: "View: All computers" })).toBeInTheDocument();
    expect(screen.queryByText("Show")).not.toBeInTheDocument();
    expect(screen.queryByText(/differs|Overrides all computers|Same as all computers/)).not.toBeInTheDocument();
    change("Dim level", "20");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 20 }]]);
  });

  it("Studio Mac only while it uses the shared value: 'Same as all computers', the first edit sends scope this_computer", async () => {
    const { client } = await render({ powerState: withSlots({ scope: "global", slot: "global", policy: sharedPolicy() }), themeProfile: STUDIO });
    await chooseView("Studio Mac only");
    expect(screen.getAllByText("Same as all computers")).toHaveLength(3);
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0); // a view change applies nothing
    change("Dim level", "20");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 20 }, "this_computer"]]);
    expect(screen.getAllByText("Overrides all computers")).toHaveLength(3);
    change("Dim level", "25");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(lastPolicyCall(client)).toEqual([{ dim_level: 25 }]); // now its own value: a plain edit
  });

  it("'Use all computers' sends {} with scope global", async () => {
    const { client } = await render({ powerState: withSlots(), themeProfile: STUDIO });
    await chooseView("Studio Mac only");
    expect(screen.getAllByText("Overrides all computers")).toHaveLength(3);
    fireEvent.click(screen.getByRole("button", { name: "Use all computers" }));
    await settle();
    expect(client.callsOf("powerSetPolicy")).toEqual([[{}, "global"]]);
    expect(screen.getAllByText("Same as all computers")).toHaveLength(3);
    expect(screen.queryByRole("button", { name: "Use all computers" })).not.toBeInTheDocument();
  });

  it("All computers while this computer has its own: the shared slot is read and written with slot global", async () => {
    const { client } = await render({
      powerState: withSlots(),
      powerOtherSlot: sharedPolicy(),
      themeProfile: STUDIO,
    });
    expect(client.callsOf("powerGet")).toEqual([[], ["global"]]);
    expect(screen.getAllByText("Studio Mac differs")).toHaveLength(3);
    expect(spin("Dim after")).toHaveValue("2 min"); // the shared 120 s, not this computer's 60 s
    expect(slider()).toHaveValue("70");
    change("Dim after", "90 s");
    await advance(SLEEP_DEBOUNCE_MS + 1);
    expect(lastPolicyCall(client)).toEqual([{ dim_after_s: 90 }, undefined, "global"]);
    expect(client.powerState.policy.dim_after_s).toBe(60); // this computer keeps its own
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Show" })));
    await settle();
    expect(screen.getAllByText("Overrides all computers")).toHaveLength(3);
    expect(spin("Dim after")).toHaveValue("1 min");
  });

  it("with a service that reports no slot: the interim line replaces the rows, and nothing is sent with slot", async () => {
    const old = base({ scope: "this_computer" });
    const { client } = await render({ powerState: old, themeProfile: STUDIO });
    expect(screen.getAllByText("Studio Mac uses its own settings, so the shared ones are not shown here.")).toHaveLength(3);
    expect(screen.queryByLabelText("Dim after")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show" })).toBeInTheDocument();
    expect(client.callsOf("powerGet")).toEqual([[]]);
    await act(async () => fireEvent.click(screen.getByRole("button", { name: "Show" })));
    await settle();
    expect(screen.getByLabelText("Dim after")).toBeInTheDocument();
  });

  it("the view is remembered while the app runs", async () => {
    const first = await render({ powerState: withSlots(), themeProfile: STUDIO });
    await chooseView("Studio Mac only");
    first.unmount();
    await render({ powerState: withSlots(), themeProfile: STUDIO });
    expect(screen.getByRole("button", { name: "View: Studio Mac only" })).toBeInTheDocument();
  });

  it("sends a pending edit before the view changes, with the scope it was made under", async () => {
    const { client } = await render({ powerState: withSlots({ scope: "global", slot: "global", policy: sharedPolicy() }), themeProfile: STUDIO });
    change("Dim level", "20");
    await chooseView("Studio Mac only");
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ dim_level: 20 }]]);
  });

  it("a scope switch made elsewhere moves the notes", async () => {
    const { client } = await render({ powerState: withSlots({ scope: "global", slot: "global", policy: sharedPolicy() }), themeProfile: STUDIO });
    expect(screen.queryByText(/differs/)).not.toBeInTheDocument();
    client.powerState.scope = "this_computer";
    client.powerState.slot = "this_computer";
    client.powerOtherSlot = sharedPolicy();
    act(() => client.notify("power", { policy: client.powerState.policy, scope: "this_computer" }));
    await settle();
    expect(screen.getAllByText("Studio Mac differs")).toHaveLength(3);
  });

  it("shows a switch failure and stays on the old values", async () => {
    const { client } = await render({ powerState: withSlots(), themeProfile: STUDIO });
    await chooseView("Studio Mac only");
    client.fail("powerSetPolicy", ServiceError.rpc(-32002, "timeout"));
    fireEvent.click(screen.getByRole("button", { name: "Use all computers" }));
    await settle();
    expect(screen.getByText(/Could not switch: The keyboard did not answer/)).toBeInTheDocument();
    expect(screen.getByText("Could not save")).toBeInTheDocument();
  });
});

describe("Sleep: brightness", () => {
  it("shows the slot's value", async () => {
    await render({ powerState: withSlots({ scope: "global", slot: "global", policy: sharedPolicy() }) });
    const s = slider();
    expect(s).toHaveAttribute("min", "0");
    expect(s).toHaveAttribute("max", "100");
    expect(s).toHaveValue("70");
    expect(screen.getByText("70%")).toBeInTheDocument();
  });

  it("shows the keyboard's own level while the slot's is null, and the first move sets it", async () => {
    const { client } = await render({ powerState: g() }); // brightness null; the device status says 80
    expect(slider()).toHaveValue("80");
    expect(screen.getByText("80%")).toBeInTheDocument();
    change("Brightness", "30");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ brightness: 30 }]]);
    expect(client.callsOf("settingsSet")).toHaveLength(0);
  });

  it("shows a dash with no level to show", async () => {
    await render({ powerState: g(), link: DEMO_WAITING_LINK });
    expect(screen.getByText("—")).toBeInTheDocument();
  });

  it("sends 250 ms after the last change, and at once on release", async () => {
    const { client } = await render({ powerState: g() });
    change("Brightness", "30");
    await advance(BRIGHTNESS_DEBOUNCE_MS - 20);
    change("Brightness", "35");
    await advance(BRIGHTNESS_DEBOUNCE_MS - 20);
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0);
    await advance(30);
    expect(client.callsOf("powerSetPolicy")).toEqual([[{ brightness: 35 }]]);
    change("Brightness", "40");
    fireEvent.pointerUp(slider());
    await settle();
    expect(client.callsOf("powerSetPolicy")).toHaveLength(2);
    expect(lastPolicyCall(client)).toEqual([{ brightness: 40 }]);
  });

  it("an edit of the shared slot sends slot global; the first edit in the own view sends scope", async () => {
    const { client } = await render({ powerState: withSlots(), powerOtherSlot: sharedPolicy() });
    change("Brightness", "60");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(lastPolicyCall(client)).toEqual([{ brightness: 60 }, undefined, "global"]);
  });

  it("an out-of-range answer shows under the slider", async () => {
    const { client } = await render({ powerState: g() });
    client.fail("powerSetPolicy", ServiceError.rpc(ipcBrightnessError.error.code, ipcBrightnessError.error.message, ipcBrightnessError.error.data));
    change("Brightness", "100");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(slider()).toBeInvalid();
    expect(screen.getByText('invalid value for "brightness"')).toBeInTheDocument();
  });

  it("a change made on the keyboard arrives as the power notification and moves the slider", async () => {
    const { client } = await render({ powerState: g() });
    act(() => client.notify("power", { ...ipcNotificationPolicy, scope: "global" })); // the shared slot is in effect here
    expect(slider()).toHaveValue("55");
    expect(screen.getByText("55%")).toBeInTheDocument();
  });

  it("a keyboard notification keeps a brightness edit still waiting to be sent", async () => {
    const { client } = await render({ powerState: g() });
    change("Brightness", "20");
    act(() => client.notify("power", { ...ipcNotificationPolicy, scope: "global" }));
    expect(slider()).toHaveValue("20");
  });

  it("a notification for the slot in effect does not change the shared values the view shows", async () => {
    const { client } = await render({ powerState: withSlots(), powerOtherSlot: sharedPolicy() });
    act(() => client.notify("power", ipcNotificationPolicy));
    expect(slider()).toHaveValue("70");
  });

  it("a failed save says so and keeps the value on the slider", async () => {
    const { client } = await render({ powerState: g() });
    client.fail("powerSetPolicy", ServiceError.rpc(-32002, "timeout"));
    change("Brightness", "10");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(screen.getByText(/Could not save sleep settings: The keyboard did not answer/)).toBeInTheDocument();
    expect(slider()).toHaveValue("10");
  });

  it("a service whose policy has no brightness at all keeps using settings.set", async () => {
    const { client } = await render({ brightness: 64 }); // the pre-gaps1 power fixture: no brightness member
    expect(slider()).toHaveValue("64");
    change("Brightness", "30");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(client.callsOf("settingsSet")).toEqual([["brightness", 30]]);
    expect(client.callsOf("powerSetPolicy")).toHaveLength(0);
    expect(screen.getByText("Saved")).toBeInTheDocument();
  });

  it("a settings.set failure on an old service toasts", async () => {
    const { client } = await render({});
    client.fail("settingsSet", ServiceError.rpc(-32000, "not linked"));
    change("Brightness", "30");
    await advance(BRIGHTNESS_DEBOUNCE_MS + 1);
    expect(screen.getByText(/Could not set brightness: The keyboard is not connected/)).toBeInTheDocument();
  });
});

describe("Sleep: Clear ghosting", () => {
  const button = () => screen.getByRole("button", { name: /^(Clear ghosting|Clearing…)$/ });

  it("is enabled while the screen is on, calls power.refresh and reads Clearing… for 2 s", async () => {
    const { client } = await render({ powerState: withSlots() });
    expect(button()).not.toHaveAttribute("aria-disabled");
    fireEvent.click(button());
    await settle();
    expect(client.callsOf("powerRefresh")).toEqual([[]]);
    expect(client.powerRefreshCount).toBe(1);
    expect(button()).toHaveTextContent("Clearing…");
    await advance(CLEARING_MS + 10);
    expect(button()).toHaveTextContent("Clear ghosting");
    expect(button()).not.toHaveAttribute("aria-disabled");
  });

  it.each(["dim", "off", "ambient"] as const)("is disabled with the tooltip text while the screen is %s", async (state) => {
    const { client } = await render({ powerState: withSlots() });
    act(() => client.notify("power", { display: { state, why: "timer", since_ms: T0 } }));
    expect(button()).toHaveAttribute("aria-disabled", "true");
    expect(button()).toHaveAccessibleDescription("Wake the keyboard first");
    fireEvent.click(button());
    await settle();
    expect(client.callsOf("powerRefresh")).toHaveLength(0);
  });

  it("is disabled with no keyboard linked", async () => {
    await render({ powerState: withSlots({ display: null }), link: DEMO_WAITING_LINK });
    expect(button()).toHaveAttribute("aria-disabled", "true");
    expect(button()).toHaveAccessibleDescription("Wake the keyboard first");
  });

  it("toasts 'Clearing is already running' on busy", async () => {
    const { client } = await render({ powerState: withSlots() });
    client.fail("powerRefresh", ServiceError.rpc(-32001, "device error: busy (3)", { device_code: 3, device_error: "busy", device_msg: "busy" }));
    fireEvent.click(button());
    await settle();
    expect(screen.getByText("Clearing is already running")).toBeInTheDocument();
    expect(button()).not.toHaveAttribute("aria-disabled");
  });

  it("toasts 'Wake the keyboard first' when the screen went dark between the click and the call", async () => {
    const { client } = await render({ powerState: withSlots() });
    const e = ipcRefreshNotOn.error;
    client.fail("powerRefresh", ServiceError.rpc(e.code, e.message, e.data));
    fireEvent.click(button());
    await settle();
    expect(screen.getByRole("alert")).toHaveTextContent("Wake the keyboard first");
  });

  it("a firmware that cannot clear ghosting: the button becomes 'Not available yet'", async () => {
    const { client } = await render({ powerState: withSlots() });
    const e = ipcRefreshOld.error;
    client.fail("powerRefresh", ServiceError.rpc(e.code, e.message));
    fireEvent.click(button());
    await settle();
    expect(button()).toHaveAttribute("aria-disabled", "true");
    expect(button()).toHaveAccessibleDescription("Not available yet");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it.each([
    [-32000, "The keyboard is not connected."],
    [-32002, "The keyboard did not answer in time."],
  ])("toasts 'Could not clear ghosting' for %s", async (code, reason) => {
    const { client } = await render({ powerState: withSlots() });
    client.fail("powerRefresh", ServiceError.rpc(code, "x"));
    fireEvent.click(button());
    await settle();
    expect(screen.getByText(`Could not clear ghosting: ${reason}`)).toBeInTheDocument();
  });

  it("the mock refuses the way the service does", async () => {
    const c = new MockServiceClient({ powerState: withSlots({ display: { state: "dim", why: "timer", since_ms: T0 } }) });
    await expect(c.powerRefresh()).rejects.toMatchObject({ code: -32001, data: { device_msg: "display not on" } });
  });
});

describe("Sleep: live updates", () => {
  it("display notification updates the indicator and reloads history", async () => {
    const { client } = await render();
    const before = client.callsOf("powerHistory").length;
    act(() => client.notify("power", displayNotification));
    expect(screen.getByTestId("display-state")).toHaveTextContent("Dimmed");
    expect(screen.getByText(/idle timer ran out/)).toBeInTheDocument();
    await flush();
    expect(client.callsOf("powerHistory").length).toBe(before + 1);
  });

  it.each([
    ["off", "Off"],
    ["ambient", "Ambient clock"],
    ["on", "On"],
  ])("shows state %s", async (state, label) => {
    const { client } = await render();
    act(() => client.notify("power", { display: { state, why: "touch", since_ms: T0 } }));
    expect(screen.getByTestId("display-state")).toHaveTextContent(label);
  });

  it("user notification updates what the computer reports", async () => {
    const { client } = await render();
    act(() => client.notify("power", userNotification));
    expect(screen.getByTestId("user-state")).toHaveTextContent("Idle for 2 min 1 s");
    act(() => client.notify("power", { user: { state: "locked", idle_s: 0 } }));
    expect(screen.getByTestId("user-state")).toHaveTextContent("Locked");
  });

  it("override notification shows and clears the override", async () => {
    const { client } = await render();
    act(() => client.notify("power", { override: { mode: "awake", until_ms: T0 + 90_000 } }));
    expect(screen.getByText(/Kept awake for another/)).toHaveTextContent("1 min 30 s");
    act(() => client.notify("power", { override: null }));
    expect(screen.getByText(/No override is on/)).toBeInTheDocument();
  });

  it("ignores malformed notifications", async () => {
    const { client } = await render();
    act(() => client.notify("power", null));
    act(() => client.notify("power", {}));
    expect(screen.getByTestId("display-state")).toHaveTextContent("On");
  });

  it("does not touch unsaved edits", async () => {
    const { client } = await render();
    change("Dim level", "55");
    act(() => client.notify("power", displayNotification));
    expect(screen.getByLabelText("Dim level")).toHaveValue("55");
  });
});

describe("Sleep: overrides", () => {
  it("keep awake for 1 hour", async () => {
    const { client } = await render();
    expect(screen.queryByRole("button", { name: "Cancel" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Keep awake for 1 hour" }));
    await settle();
    expect(client.callsOf("powerOverride")).toEqual([["awake", 3600]]);
    expect(screen.getByText(/Kept awake for another/)).toHaveTextContent("1 h");
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
  });

  it("counts down and expires", async () => {
    const { client } = await render();
    fireEvent.click(screen.getByRole("button", { name: "Keep awake for 1 hour" }));
    await settle();
    await advance(61_000);
    expect(screen.getByText(/Kept awake for another/)).toHaveTextContent("58 min 59 s");
    client.powerState.override = null; // the service drops it at the same moment
    const gets = client.callsOf("powerGet").length;
    await advance(3600_000);
    expect(screen.getByText(/No override is on/)).toBeInTheDocument();
    expect(client.callsOf("powerGet").length).toBeGreaterThan(gets);
  });

  it("sleep now", async () => {
    const { client } = await render();
    fireEvent.click(screen.getByRole("button", { name: "Sleep now" }));
    await settle();
    expect(client.callsOf("powerOverride")).toEqual([["sleep"]]);
    expect(screen.getByText(/Asleep until the next touch or activity on the computer/)).toBeInTheDocument();
  });

  it("cancel override", async () => {
    const o = { mode: "awake" as const, until_ms: T0 + 600_000 };
    const { client } = await render({ powerState: base({ override: o }) });
    expect(screen.getByText(/Kept awake for another/)).toHaveTextContent("10 min");
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await settle();
    expect(client.callsOf("powerOverride")).toEqual([["none"]]);
    expect(screen.getByText(/No override is on/)).toBeInTheDocument();
  });

  it("loads an override from the fixture-shaped notification", async () => {
    const { client } = await render();
    act(() => client.notify("power", overrideNotification));
    expect(screen.getByText(/Kept awake for another/)).toBeInTheDocument();
  });

  it("toasts when the override fails and re-enables the buttons", async () => {
    const { client } = await render();
    client.fail("powerOverride", ServiceError.rpc(-32000, "not linked"));
    fireEvent.click(screen.getByRole("button", { name: "Sleep now" }));
    await settle();
    expect(screen.getByText(/Could not change the override: The keyboard is not connected/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Sleep now" })).toBeEnabled();
  });
});

describe("Sleep: history", () => {
  const events = [
    { state: "off", why: "timer", t_ms: T0 - 1000 },
    { state: "dim", why: "timer", t_ms: T0 - 60_000 },
    { state: "on", why: "host_active", t_ms: T0 - 400_000 },
  ];

  it("lists transitions with their reasons, newest first", async () => {
    await render({ powerEvents: events as never });
    const items = within(screen.getByRole("list", { name: "Recent screen changes" })).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("Off");
    expect(items[1]).toHaveTextContent("Dimmed");
    expect(items[2]).toHaveTextContent("You are using the computer");
  });

  it("explains an empty history", async () => {
    await render();
    expect(screen.getByText("No changes recorded yet.")).toBeInTheDocument();
  });

  it("shows a history error without hiding the form", async () => {
    const client = new MockServiceClient({ powerState: base() });
    client.fail("powerHistory", ServiceError.rpc(-32002, "timeout"));
    renderWith(<Sleep />, {}, client);
    await settle();
    expect(screen.getByText(/Could not load history/)).toBeInTheDocument();
    expect(screen.getByLabelText("Dim after")).toBeInTheDocument();
  });

  it("shows unknown reasons as given", async () => {
    await render({ powerEvents: [{ state: "on", why: "something_new", t_ms: T0 }] });
    expect(screen.getByText(/something_new/)).toBeInTheDocument();
  });
});
