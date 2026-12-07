import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it, vi } from "vitest";
import artwork from "../../../../../docs/contracts/media/fixtures/ipc_media_artwork.json";
import artworkError from "../../../../../docs/contracts/media/fixtures/ipc_media_artwork_error.json";
import command from "../../../../../docs/contracts/media/fixtures/ipc_media_command.json";
import commandError from "../../../../../docs/contracts/media/fixtures/ipc_media_command_error.json";
import notSupported from "../../../../../docs/contracts/media/fixtures/ipc_media_command_not_supported_error.json";
import get from "../../../../../docs/contracts/media/fixtures/ipc_media_get.json";
import getCan from "../../../../../docs/contracts/media/fixtures/ipc_media_get_can.json";
import getOff from "../../../../../docs/contracts/media/fixtures/ipc_media_get_off.json";
import getTransport from "../../../../../docs/contracts/media/fixtures/ipc_media_get_transport.json";
import getUnavailable from "../../../../../docs/contracts/media/fixtures/ipc_media_get_unavailable.json";
import notification from "../../../../../docs/contracts/media/fixtures/ipc_media_notification.json";
import { ServiceError } from "../../service/errors";
import type { MockOptions } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { resetAppearanceView, ThemeScreen } from "../theme/ThemeScreen";
import feature from "./index";
import { MediaPanel } from "./MediaPanel";
import type { Media } from "./types";

const as = <T,>(v: unknown) => v as T;
const media = (fx: { result: unknown }) => as<Media>(fx.result);
const panel = (opts: MockOptions = {}, computer: string | null = "Studio Mac") =>
  renderWith(<MediaPanel view="global" computer={computer} />, opts);
const wait = (ms = 30) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });
const button = (name: string) => screen.getByRole("button", { name });
/** The contract's story with nothing playing: the service answers `form` absent, `now` null. */
const idle: Media = { ...media(get), form: "absent", why: "nothing_playing", now: null, device: { form: "absent", track: 0 } };

describe("Media panel: the Appearance slot", () => {
  it("contributes to the `appearance` slot at order 300 and reads the `media` topic", () => {
    expect(feature.panels?.map((p) => [p.slot, p.order, p.component])).toEqual([["appearance", 300, MediaPanel]]);
    expect(feature.topics).toContain("media");
  });

  it("renders on the Appearance page after the Theme and Wallpaper panels", async () => {
    resetAppearanceView();
    renderWith(<ThemeScreen />, {});
    await screen.findByRole("heading", { level: 2, name: "Media" });
    const heads = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads.indexOf("Media")).toBeGreaterThan(heads.indexOf("Theme"));
    expect(heads.indexOf("Media")).toBeGreaterThan(heads.indexOf("Wallpaper"));
  });
});

describe("Media panel: playing with artwork (ipc_media_get.json)", () => {
  it("shows the head with the fixed pill, the capability line, the row, the caption and the privacy note", async () => {
    panel({ mediaState: media(get) });
    expect(await screen.findByText("Works here")).toHaveClass("badge", "ok");
    expect(screen.getByRole("heading", { level: 2, name: "Media" })).toBeInTheDocument();
    expect(screen.getByText("Studio Mac only")).toBeInTheDocument();
    expect(screen.getByText("Now playing works on this computer.")).toBeInTheDocument();
    expect(screen.getByText("Weightless")).toBeInTheDocument();
    expect(screen.getByText("Marconi Union")).toBeInTheDocument();
    expect(screen.getByText("These buttons test the controls without the keyboard.")).toBeInTheDocument();
    expect(screen.getByText("Track titles and covers go only to the keyboard, over USB.")).toBeInTheDocument();
  });

  it("says 'This computer only' when the name is unknown", async () => {
    panel({ mediaState: media(get) }, null);
    expect(await screen.findByText("This computer only")).toBeInTheDocument();
  });

  it("asks media.artwork for the cover at 84 once and draws it", async () => {
    const { client, container } = panel({ mediaState: media(get) });
    await waitFor(() => expect(container.querySelector("img")).not.toBeNull());
    expect(client.callsOf("mediaArtwork")).toEqual([["cover", 84]]);
    expect(container.querySelector("img")).toHaveAttribute("src", `data:image/png;base64,${artwork.result.png_base64}`);
  });

  it("keeps the placeholder when the cover request fails (the no_artwork error of the contract)", async () => {
    const { client, container } = panel({ mediaState: media(get) });
    client.fail("mediaArtwork", ServiceError.rpc(artworkError.error.code, artworkError.error.message, artworkError.error.data));
    await screen.findByText("Weightless");
    await wait();
    expect(container.querySelector("img")).toBeNull();
  });

  it("enables the three buttons, Pause while it plays, and sends media.command for each", async () => {
    const user = userEvent.setup();
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    for (const name of ["Previous", "Pause", "Next"]) expect(button(name)).toBeEnabled();
    await user.click(button("Previous"));
    await user.click(button("Pause"));
    await user.click(button("Next"));
    expect(client.callsOf("mediaCommand")).toEqual([["previous"], ["play_pause"], ["next"]]);
    expect(command.params).toEqual({ cmd: "next" });
    expect(command.result).toEqual({});
  });
});

describe("Media panel: paused (the media notification of the contract)", () => {
  it("follows the notification: Play replaces Pause and no new cover is fetched", async () => {
    const { client } = panel({ mediaState: media(get) });
    await screen.findByRole("button", { name: "Pause" });
    act(() => client.notify("media", notification));
    expect(await screen.findByRole("button", { name: "Play" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: "Pause" })).toBeNull();
    await wait();
    expect(client.callsOf("mediaArtwork")).toHaveLength(1);
  });

  it("ignores a notification that is not a Media", async () => {
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    act(() => client.notify("media", { nope: true }));
    act(() => client.notify("media", null));
    expect(screen.getByText("Weightless")).toBeInTheDocument();
  });

  it("a notification that arrives before the first answer wins over it", async () => {
    const { client } = panel({ mediaState: media(get) });
    const release = client.hold("mediaGet");
    act(() => client.notify("media", notification));
    release();
    expect(await screen.findByRole("button", { name: "Play" })).toBeInTheDocument();
  });
});

describe("Media panel: nothing playing", () => {
  it("keeps the row with the placeholder, 'Nothing is playing' and the three buttons disabled", async () => {
    const { client, container } = panel({ mediaState: idle });
    expect(await screen.findByText("Nothing is playing")).toBeInTheDocument();
    expect(screen.getByText("Works here")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
    for (const name of ["Previous", "Play", "Next"]) expect(button(name)).toBeDisabled();
    expect(client.callsOf("mediaArtwork")).toEqual([]);
  });

  it("disables the buttons while the keyboard form is absent even though something plays", async () => {
    panel({ mediaState: { ...media(get), form: "absent", why: "locked" } });
    await screen.findByText("Weightless");
    for (const name of ["Previous", "Pause", "Next"]) expect(button(name)).toBeDisabled();
  });

  it("the contract's nothing_playing error reads 'nothing is playing' in the toast", async () => {
    // A press that crosses the state change: the buttons were enabled when it was sent.
    const user = userEvent.setup();
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    client.fail("mediaCommand", ServiceError.rpc(commandError.error.code, commandError.error.message, commandError.error.data));
    await user.click(button("Pause"));
    expect(await screen.findByText("Pause failed: nothing is playing")).toBeInTheDocument();
  });
});

describe("Media panel: no artwork (ipc_media_get_can.json, now.can)", () => {
  it("uses the placeholder and disables the buttons whose command is not in can", async () => {
    const { client, container } = panel({ mediaState: media(getCan) });
    expect(await screen.findByText("Night radio – live")).toBeInTheDocument();
    expect(screen.getByText("Radio Café")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
    expect(client.callsOf("mediaArtwork")).toEqual([]);
    expect(button("Previous")).toBeDisabled();
    expect(button("Pause")).toBeEnabled();
    expect(button("Next")).toBeDisabled();
  });

  it("with `can` absent all three are enabled; with `can` empty none is", async () => {
    const first = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    expect(button("Next")).toBeEnabled();
    first.unmount();
    const m = media(getCan);
    panel({ mediaState: { ...m, now: { ...m.now!, can: [] } } });
    await screen.findByText("Night radio – live");
    for (const name of ["Previous", "Pause", "Next"]) expect(button(name)).toBeDisabled();
  });

  it("a not_supported answer (a press that crossed the state) gives the design's toast", async () => {
    const user = userEvent.setup();
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    client.fail("mediaCommand", ServiceError.rpc(notSupported.error.code, notSupported.error.message, notSupported.error.data));
    await user.click(button("Next"));
    expect(await screen.findByText("Next failed: the player does not allow it")).toBeInTheDocument();
  });
});

describe("Media panel: buttons only (ipc_media_get_transport.json)", () => {
  it("shows the warn pill, the sentence with the message, the placeholder and the app's name alone", async () => {
    const { container } = panel({ mediaState: media(getTransport) });
    expect(await screen.findByText("Buttons only")).toHaveClass("badge", "warn");
    expect(
      screen.getByText("Only the app's name and the buttons work here: macOS refused the now-playing reader; only the app and the buttons work."),
    ).toBeInTheDocument();
    expect(screen.getByText("Spotify")).toBeInTheDocument();
    expect(container.querySelector("img")).toBeNull();
    for (const name of ["Previous", "Play", "Next"]) expect(button(name)).toBeEnabled();
  });
});

describe("Media panel: not available and off", () => {
  it("not available: the off pill and sentence, no row and no caption, the privacy note stays", async () => {
    panel({ mediaState: media(getUnavailable) });
    expect(await screen.findByText("Not available")).toHaveClass("badge", "off");
    expect(screen.getByText(/^Not available on this computer: .+[^.]\.$/)).toBeInTheDocument();
    expect(screen.queryByText("These buttons test the controls without the keyboard.")).toBeNull();
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();
    expect(screen.getByText("Track titles and covers go only to the keyboard, over USB.")).toBeInTheDocument();
  });

  it("off: the Off pill and its sentence, no row", async () => {
    const { client } = panel({ mediaState: media(getOff) });
    expect(await screen.findByText("Off")).toHaveClass("badge", "off");
    expect(screen.getByText("Media is off for this computer. Turn it on in Home screen.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Next" })).toBeNull();
    expect(client.callsOf("mediaArtwork")).toEqual([]);
  });

  it("a notification turns the panel from playing to off and back", async () => {
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    act(() => client.notify("media", getOff.result));
    expect(await screen.findByText("Off")).toBeInTheDocument();
    expect(screen.queryByText("Weightless")).toBeNull();
    act(() => client.notify("media", get.result));
    expect(await screen.findByText("Weightless")).toBeInTheDocument();
  });
});

describe("Media panel: loading and errors", () => {
  it("shows 'Loading…' only after 300 ms, while media.get has not answered", async () => {
    vi.useFakeTimers();
    try {
      const { client } = panel({ mediaState: media(get) });
      client.hold("mediaGet");
      expect(screen.queryByText("Loading…")).toBeNull();
      await act(async () => { await vi.advanceTimersByTimeAsync(350); });
      expect(screen.getByText("Loading…")).toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("level unknown: no pill, 'Loading…' after 300 ms, no row", async () => {
    vi.useFakeTimers();
    try {
      const m = media(get);
      panel({ mediaState: { ...m, capability: { level: "unknown", reason: "off", message: null, source: "macos" }, form: "absent", why: "off", now: null } });
      await act(async () => { await vi.advanceTimersByTimeAsync(10); });
      expect(screen.queryByText("Loading…")).toBeNull();
      await act(async () => { await vi.advanceTimersByTimeAsync(350); });
      expect(screen.getByText("Loading…")).toBeInTheDocument();
      expect(document.querySelector(".badge")).toBeNull();
      expect(screen.queryByRole("button", { name: "Next" })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("media.get failing shows the reason with a Retry that asks again", async () => {
    const user = userEvent.setup();
    const { client } = panel({ mediaState: media(get) });
    client.fail("mediaGet", ServiceError.serviceDown());
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load: The m80d service is not running.");
    await user.click(button("Retry"));
    expect(await screen.findByText("Weightless")).toBeInTheDocument();
    expect(client.callsOf("mediaGet")).toHaveLength(2);
  });

  it.each([
    [-32002, undefined, "no reply"],
    [-32003, { reason: "no_media_remote" }, "not available on this computer"],
    [-32602, { key: "cmd", reason: "refused" }, "the player refused"],
    [-32602, { key: "cmd", reason: "off" }, "media is off"],
  ])("a command error %i raises '<Button> failed: <reason>'", async (code, data, reason) => {
    const user = userEvent.setup();
    const { client } = panel({ mediaState: media(get) });
    await screen.findByText("Weightless");
    client.fail("mediaCommand", ServiceError.rpc(code, "x", data));
    await user.click(button("Pause"));
    expect(await screen.findByText(`Pause failed: ${reason}`)).toBeInTheDocument();
  });

  it("names the button as it was: Play when paused", async () => {
    const user = userEvent.setup();
    const { client } = panel({ mediaState: { ...media(get), now: { ...media(get).now!, playing: false } } });
    await screen.findByText("Weightless");
    client.fail("mediaCommand", ServiceError.rpc(-32002, "x"));
    await user.click(button("Play"));
    expect(await screen.findByText("Play failed: no reply")).toBeInTheDocument();
  });

  it("the fixed pill carries the per-computer tooltip", async () => {
    panel({ mediaState: media(get) });
    const pill = (await screen.findByText("Studio Mac only")).closest("span[tabindex]")!;
    expect(pill).toHaveAccessibleDescription("Home screen settings are always per computer.");
  });
});

describe("no colour literal in the feature", () => {
  it("src/features/media/** outside the tests uses tokens only", () => {
    const dir = __dirname;
    for (const f of readdirSync(dir).filter((n) => !/\.test\.tsx?$/.test(n))) {
      const text = readFileSync(join(dir, f), "utf8");
      expect(text, f).not.toMatch(/#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(|\boklch\(|\bhwb\(/);
    }
  });
});
