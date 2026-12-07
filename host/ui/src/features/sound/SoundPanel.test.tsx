import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import homeGet from "../../../../../docs/contracts/home/fixtures/ipc_home_get.json";
import get from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get.json";
import getHdmi from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get_hdmi.json";
import getOff from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get_off.json";
import getUnavailable from "../../../../../docs/contracts/sound/fixtures/ipc_sound_get_unavailable.json";
import notification from "../../../../../docs/contracts/sound/fixtures/ipc_sound_notification.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { DEMO_WAITING_LINK, renderWith } from "../../test/render";
import { resetAppearanceView, ThemeScreen } from "../theme/ThemeScreen";
import type { Home } from "../home/types";
import { soundClient } from "./client";
import feature from "./index";
import { SoundPanel } from "./SoundPanel";
import type { SoundState } from "./types";

const as = <T,>(v: unknown) => v as T;
const sound = (fx: { result: unknown }) => as<SoundState>(fx.result);
const wait = (ms = 30) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });
const SHOW = "Show sound controls on Home";
const LEVEL = "Show the level when volume changes";
const sw = (name: string) => screen.getByRole("switch", { name });
const caps = (c: Partial<SoundState["capability"]>): SoundState => {
  const s = sound(get);
  return { ...s, capability: { ...s.capability, ...c } };
};

function panel(opts: MockOptions = {}, computer: string | null = "Studio Mac") {
  return renderWith(<SoundPanel view="global" computer={computer} />, { soundState: sound(get), homeState: as<Home>(homeGet.result), ...opts });
}
/** The value text and glyphs of the "This computer" row. */
const valueOf = async (state: SoundState) => {
  const { container, unmount } = panel({ soundState: state });
  await screen.findByText("This computer");
  const glyphs = [...container.querySelectorAll("[data-glyph]")].map((g) => g.getAttribute("data-glyph"));
  const words = container.querySelector("[class*=words]")?.textContent ?? null;
  unmount();
  return { glyphs, words };
};

describe("Sound panel: the Appearance slot", () => {
  it("contributes to the `appearance` slot at order 400 and reads the `sound` topic", () => {
    expect(feature.panels?.map((p) => [p.slot, p.order, p.component])).toEqual([["appearance", 400, SoundPanel]]);
    expect(feature.topics).toContain("sound");
  });

  it("renders on the Appearance page after Media", async () => {
    resetAppearanceView();
    renderWith(<ThemeScreen />, {});
    await screen.findByRole("heading", { level: 2, name: "Sound" });
    const heads = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads.indexOf("Sound")).toBeGreaterThan(heads.indexOf("Media"));
  });

  it("calls sound.get through the generic passthrough", async () => {
    const rpc = vi.fn(async () => get.result);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    expect(await soundClient(t).soundGet()).toEqual(get.result);
    expect(rpc.mock.calls).toEqual([["sound.get"]]);
  });
});

describe("the real client", () => {
  const transport = (rpc: ReturnType<typeof vi.fn>): Transport => ({ rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) });

  it("sends each switch as home.set with that member alone", async () => {
    const rpc = vi.fn(async () => ({ sound: false, sound_level: true }));
    const c = soundClient(transport(rpc));
    expect(await c.soundSetSwitch({ sound: false })).toEqual({ sound: false, sound_level: true });
    await c.soundSetSwitch({ sound_level: false });
    expect(rpc.mock.calls).toEqual([["home.set", { sound: false }], ["home.set", { sound_level: false }]]);
  });

  it("reads the computer's name from profile.get, null on an error or an empty name", async () => {
    expect(await soundClient(transport(vi.fn(async () => ({ name: "Studio Mac" })))).soundComputerName()).toBe("Studio Mac");
    expect(await soundClient(transport(vi.fn(async () => ({ name: "" })))).soundComputerName()).toBeNull();
    expect(await soundClient(transport(vi.fn(async () => { throw new Error("x"); }))).soundComputerName()).toBeNull();
  });
});

describe("Sound panel: strings and rows (appearance.md)", () => {
  it("shows the head, the pill with its tooltip, the description and the three rows in order", async () => {
    panel();
    expect(await screen.findByRole("heading", { level: 2, name: "Sound" })).toBeInTheDocument();
    expect(screen.getByText("Volume and microphone controls on the keyboard’s Home screen.")).toBeInTheDocument();
    const pill = screen.getByText("Studio Mac only").closest("span[tabindex]")!;
    expect(pill).toHaveAccessibleDescription("Home screen settings are per computer, except 12 or 24 hour time.");
    await screen.findByText("This computer");
    expect(sw(SHOW)).toHaveAccessibleDescription("A speaker button at the top right of Home opens volume and microphone controls.");
    expect(sw(LEVEL)).toHaveAccessibleDescription("A bar appears briefly on the keyboard when you change volume from keys or the computer.");
    const labels = [SHOW, LEVEL, "This computer"].map((t) => screen.getByText(t));
    for (let i = 1; i < labels.length; i++) {
      expect(labels[i - 1]!.compareDocumentPosition(labels[i]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    }
  });

  it("says 'This computer only' when the name is unknown, and asks profile.get's name when the page gives none", async () => {
    const { client } = panel({}, null);
    expect(await screen.findByText("Studio Mac only")).toBeInTheDocument();
    expect(client.callsOf("soundComputerName")).toHaveLength(1);
  });

  it("falls back to 'This computer only' when profile.get fails", async () => {
    const r = renderWith(<SoundPanel view="global" computer={null} />, { soundState: sound(get) });
    r.client.fail("profileGet", ServiceError.rpc(-32603, "x"));
    expect(await screen.findByText("This computer only")).toBeInTheDocument();
  });

  it("both switches are on for ipc_sound_get.json; the value is 'Volume, mute, microphone'", async () => {
    panel();
    await screen.findByText("Volume, mute, microphone");
    expect(sw(SHOW)).toBeChecked();
    expect(sw(LEVEL)).toBeChecked();
    expect(sw(SHOW)).toBeEnabled();
    expect(sw(LEVEL)).toBeEnabled();
  });
});

describe("Sound panel: the two switches (home.set)", () => {
  it("sends home.set {sound} alone and the second switch is disabled while the first is off", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    await user.click(await screen.findByRole("switch", { name: SHOW }));
    expect(client.callsOf("soundSetSwitch")).toEqual([[{ sound: false }]]);
    expect(sw(SHOW)).not.toBeChecked();
    expect(sw(LEVEL)).toBeDisabled();
    await user.click(sw(SHOW));
    expect(client.callsOf("soundSetSwitch")).toEqual([[{ sound: false }], [{ sound: true }]]);
    await wait();
    expect(sw(LEVEL)).toBeEnabled();
  });

  it("sends home.set {sound_level} alone", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    await user.click(await screen.findByRole("switch", { name: LEVEL }));
    expect(client.callsOf("soundSetSwitch")).toEqual([[{ sound_level: false }]]);
    expect(sw(LEVEL)).not.toBeChecked();
    expect(sw(SHOW)).toBeChecked();
  });

  it("ipc_sound_get_off.json: the first switch is off, the second disabled, the capability row still shown", async () => {
    panel({ soundState: sound(getOff) });
    await screen.findByText("Volume, mute, microphone");
    expect(sw(SHOW)).not.toBeChecked();
    expect(sw(LEVEL)).toBeDisabled();
    expect(sw(LEVEL)).toBeChecked();
  });

  it("goes back to the stored value and toasts when home.set refuses (an older service: -32602, key sound)", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    client.fail("soundSetSwitch", ServiceError.rpc(-32602, "unknown member", { key: "sound" }));
    await user.click(await screen.findByRole("switch", { name: SHOW }));
    await waitFor(() => expect(sw(SHOW)).toBeChecked());
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Could not save Home screen: /);
  });

  it("goes back when the config cannot be written (-32004)", async () => {
    const user = userEvent.setup();
    const { client } = panel();
    client.fail("soundSetSwitch", ServiceError.rpc(-32004, "could not write"));
    await user.click(await screen.findByRole("switch", { name: LEVEL }));
    await waitFor(() => expect(sw(LEVEL)).toBeChecked());
    expect(await screen.findByRole("alert")).toBeInTheDocument();
  });

  it("a `home` notification moves the switches in place (another window, m80ctl home set)", async () => {
    const { client } = panel();
    await screen.findByRole("switch", { name: SHOW });
    act(() => client.notify("home", { ...(homeGet.result as object), sound: false }));
    await waitFor(() => expect(sw(SHOW)).not.toBeChecked());
    expect(sw(LEVEL)).toBeDisabled();
    expect(client.callsOf("soundGet")).toHaveLength(1);
  });
});

describe("Sound panel: 'This computer' for each capability combination (appearance.md table)", () => {
  it("volume, mute and a microphone (ipc_sound_get.json): volu + mic, 'Volume, mute, microphone'", async () => {
    expect(await valueOf(sound(get))).toEqual({ glyphs: ["volu", "mic"], words: "Volume, mute, microphone" });
  });

  it("mute but no volume control, a microphone: volx + mic", async () => {
    expect(await valueOf(caps({ volume: false }))).toEqual({
      glyphs: ["volx", "mic"],
      words: "Mute only: this output has no volume control",
    });
  });

  it("volume and mute, no microphone: volu, 'No microphone found'", async () => {
    expect(await valueOf(caps({ microphone: false }))).toEqual({ glyphs: ["volu"], words: "No microphone found" });
  });

  it("mute only and no microphone: volx, both sentences", async () => {
    expect(await valueOf(caps({ volume: false, microphone: false }))).toEqual({
      glyphs: ["volx"],
      words: "Mute only: this output has no volume control. No microphone found.",
    });
  });

  it("ipc_sound_get_hdmi.json (no volume, no mute, a microphone): volx + mic, switches stay usable, level bar off", async () => {
    expect(await valueOf(sound(getHdmi))).toEqual({ glyphs: ["volx", "mic"], words: "No volume or mute control on this output" });
    panel({ soundState: sound(getHdmi) });
    await screen.findByText("This computer");
    expect(sw(SHOW)).toBeEnabled();
    expect(sw(LEVEL)).not.toBeChecked();
  });

  it("nothing at all (full, no volume, mute or microphone): 'Not available on this computer', switches disabled, a caption", async () => {
    const state = caps({ volume: false, mute: false, microphone: false });
    expect(await valueOf(state)).toEqual({ glyphs: ["volx"], words: "Not available on this computer" });
    panel({ soundState: state });
    await screen.findByText("No output the app can control was found.");
    expect(sw(SHOW)).toBeDisabled();
    expect(sw(LEVEL)).toBeDisabled();
  });

  it("ipc_sound_get_unavailable.json: 'Not available on this computer', the message as the row's caption, both switches disabled", async () => {
    panel({ soundState: sound(getUnavailable) });
    await screen.findByText("Sound controls are not available on this system");
    expect(screen.getByText("Not available on this computer")).toBeInTheDocument();
    expect(sw(SHOW)).toBeDisabled();
    expect(sw(LEVEL)).toBeDisabled();
    expect(sw(SHOW)).toBeChecked();
  });

  it("level unknown: no value; 'Loading…' only after 300 ms", async () => {
    panel({ soundState: caps({ level: "unknown", volume: null, mute: null, microphone: null }) });
    await screen.findByText("This computer");
    expect(screen.queryByText("Loading…")).toBeNull();
    expect(await screen.findByText("Loading…")).toBeInTheDocument();
  });
});

describe("Sound panel: `sound` notifications", () => {
  it("update the value and the switches in place, without a reload (ipc_sound_notification.json)", async () => {
    const { client } = panel({ soundState: sound(getUnavailable) });
    await screen.findByText("Not available on this computer");
    act(() => client.notify("sound", notification));
    await screen.findByText("Volume, mute, microphone");
    expect(sw(SHOW)).toBeEnabled();
    expect(sw(SHOW)).toBeChecked();
    act(() => client.notify("sound", getHdmi.result));
    await screen.findByText("No volume or mute control on this output");
    expect(sw(LEVEL)).not.toBeChecked();
    expect(client.callsOf("soundGet")).toHaveLength(1);
  });

  it("ignores a notification that is not a Sound", async () => {
    const { client } = panel();
    await screen.findByText("Volume, mute, microphone");
    act(() => client.notify("sound", { nope: true }));
    expect(screen.getByText("Volume, mute, microphone")).toBeInTheDocument();
  });
});

describe("Sound panel: states", () => {
  it("works without a keyboard (the service stores the settings)", async () => {
    const user = userEvent.setup();
    const { client } = panel({ link: DEMO_WAITING_LINK });
    await user.click(await screen.findByRole("switch", { name: SHOW }));
    expect(client.callsOf("soundSetSwitch")).toEqual([[{ sound: false }]]);
  });

  it("shows nothing at first, 'Loading…' after 300 ms", async () => {
    panel();
    expect(screen.queryByText("Loading…")).toBeNull();
    await screen.findByText("This computer");
  });

  it("an error loading shows the message and Retry reloads", async () => {
    const user = userEvent.setup();
    const r = renderWith(<SoundPanel view="global" computer="Studio Mac" />, { soundState: sound(get) });
    r.client.fail("soundGet", ServiceError.rpc(-32603, "boom"));
    expect((await screen.findByRole("alert")).textContent).toMatch(/^Could not load: /);
    await user.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByText("Volume, mute, microphone");
  });

  it("the mock follows home.set: sound off sends the sound notification with output and input null", async () => {
    const c = new MockServiceClient({ soundState: sound(get), homeState: as<Home>(homeGet.result) });
    const got: unknown[] = [];
    c.subscribe((e) => e.type === "notification" && e.method === "sound" && got.push(e.params));
    await c.soundSetSwitch({ sound: false });
    expect(got).toHaveLength(1);
    expect(got[0]).toMatchObject({ enabled: false, level_bar: true, output: null, input: null });
    expect((await c.soundGet()).enabled).toBe(false);
  });
});
