import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import add from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add.json";
import addError from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add_error_crop.json";
import addStarter from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add_starter.json";
import get from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get.json";
import getDefault from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get_default.json";
import getSlot from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_get_slot.json";
import image from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_image.json";
import notification from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_notification.json";
import setScope from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_set_scope.json";
import list from "../../../../../docs/contracts/theme/fixtures/ipc_theme_list.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { resetAppearanceView, ThemeScreen } from "../theme/ThemeScreen";
import type { ThemeInfo } from "../theme/types";
import feature from "./index";
import { ImagingPanel } from "./ImagingPanel";
import type { Wallpapers } from "./types";

const as = <T,>(v: unknown) => v as T;
const LAKE = "c3530fdc473fe032";

const panel = (opts: MockOptions = {}, view: "global" | "this_computer" = "global", computer: string | null = "Studio Mac") =>
  renderWith(<ImagingPanel view={view} computer={computer} />, opts);

/** This computer uses its own wallpapers (Contour, Lake, off); the shared slot holds Contour and Lake at an hour. */
const own = (extra: MockOptions = {}): MockOptions => ({
  imagingState: as<Wallpapers>(setScope.result),
  imagingOther: as<Wallpapers>(getSlot.result),
  ...extra,
});

const thumbNames = () =>
  within(screen.getByRole("group", { name: "Wallpapers" }))
    .getAllByRole("button")
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map((b) => b.getAttribute("aria-label"));
const panelClient = (opts: MockOptions = {}) => new MockServiceClient(opts);
const thumb = (name: string) => screen.findByRole("button", { name });
const wait = (ms = 30) => act(async () => { await new Promise((r) => setTimeout(r, ms)); });

describe("Wallpaper panel: the Appearance slot", () => {
  it("contributes to the `appearance` slot at order 100", () => {
    expect(feature.panels?.map((p) => [p.slot, p.order, p.component])).toEqual([["appearance", 100, ImagingPanel]]);
    expect(feature.topics).toContain("imaging");
  });

  it("renders after the Theme panel on the Appearance page", async () => {
    resetAppearanceView();
    renderWith(<ThemeScreen />, { themeList: as<ThemeInfo[]>(list.result.themes) });
    await screen.findByRole("button", { name: "Contour" });
    const heads = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads.indexOf("Wallpaper")).toBe(heads.indexOf("Theme") + 1);
  });
});

describe("Wallpaper panel: thumbnails", () => {
  it("lists the thumbnails in list order, each image from imaging.image at size 128, the first current", async () => {
    const { client } = panel();
    await thumb("Contour");
    expect(thumbNames()).toEqual(["Contour", "Lake at dusk"]);
    expect(screen.getByRole("button", { name: "Contour" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Lake at dusk" })).toHaveAttribute("aria-pressed", "false");
    await waitFor(() => expect(client.callsOf("imagingImage")).toHaveLength(2));
    expect(client.callsOf("imagingImage")).toEqual([["contour", 128], [LAKE, 128]]);
    const img = screen.getByRole("button", { name: "Contour" }).querySelector("img")!;
    expect(img).toHaveAttribute("src", `data:image/png;base64,${image.result.png_base64}`);
    expect(screen.getByText("PNG or JPEG. Pictures are cropped to 480 × 480 and darkened so the clock stays readable.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add image" })).toBeInTheDocument();
  });

  it("shows the Processing fill for an add in flight, then the picture", async () => {
    const { client } = panel();
    await thumb("Contour");
    const release = client.hold("imagingAdd");
    await userEvent.click(screen.getByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Orbit/ }));
    const fill = await screen.findByRole("img", { name: "Adding Orbit" });
    expect(fill).toHaveAttribute("aria-busy", "true");
    expect(thumbNames()).toEqual(["Contour", "Lake at dusk"]);
    release();
    await thumb("Orbit");
    expect(screen.queryByRole("img", { name: "Adding Orbit" })).toBeNull();
  });

  it("keeps a slot's Processing fill while its image is not there, and shows a missing picture so", async () => {
    const state = structuredClone(get.result);
    state.wallpapers[1] = { ...state.wallpapers[1]!, missing: true } as never;
    const { client } = panel({ imagingState: as<Wallpapers>(state) });
    const lake = await thumb("Lake at dusk, missing");
    expect(lake).toHaveAttribute("title", "Missing");
    expect(lake.querySelector("img")).toBeNull();
    await wait();
    expect(client.callsOf("imagingImage").map((a) => a[0])).toEqual(["contour"]);
  });

  it("with `default` true the list reads as the theme's default: its starter alone, rotation off", async () => {
    panel({ imagingState: as<Wallpapers>(getDefault.result) });
    await thumb("Orbit");
    expect(thumbNames()).toEqual(["Orbit"]);
    expect(screen.getByRole("button", { name: /^Rotate/ })).toHaveTextContent("Off");
  });

  it("with no wallpaper says so and keeps the Add image tile", async () => {
    panel({ imagingState: as<Wallpapers>({ ...get.result, wallpapers: [], rotate_s: 0 }) });
    expect(await screen.findByText(/No wallpaper/)).toBeInTheDocument();
    expect(thumbNames()).toEqual([]);
    expect(screen.getByRole("button", { name: "Add image" })).toBeInTheDocument();
  });

  it("shows Loading… only after 300 ms, and a retry when imaging.get fails", async () => {
    const client = panelClient();
    const release = client.hold("imagingGet");
    const first = renderWith(<ImagingPanel view="global" computer={null} />, {}, client);
    await wait(50);
    expect(screen.queryByText("Loading…")).toBeNull();
    await wait(300);
    expect(screen.getByText("Loading…")).toBeInTheDocument();
    release();
    await thumb("Contour");
    first.unmount();

    const bad = panelClient();
    bad.fail("imagingGet", ServiceError.rpc(-32004, "the store could not be read"));
    renderWith(<ImagingPanel view="global" computer={null} />, {}, bad);
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not load/);
    expect(screen.queryByRole("button", { name: /^Rotate/ })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect((await screen.findAllByRole("button", { name: "Contour" })).length).toBeGreaterThan(0);
  });

  it("follows `imaging` notifications without a reload, and takes an unchanged one", async () => {
    const { client } = panel();
    await thumb("Contour");
    act(() => client.notify("imaging", notification));
    await waitFor(() => expect(thumbNames()).toEqual(["Lake at dusk", "Contour"]));
    expect(screen.getByRole("button", { name: /^Rotate/ })).toHaveTextContent("Every 10 minutes");
    act(() => client.notify("imaging", notification)); // the same list again: the one a first subscription sends
    expect(thumbNames()).toEqual(["Lake at dusk", "Contour"]);
    expect(client.callsOf("imagingGet")).toHaveLength(1);
    act(() => client.notify("imaging", { nonsense: true }));
    expect(thumbNames()).toEqual(["Lake at dusk", "Contour"]);
  });
});

describe("Wallpaper panel: Add image", () => {
  it("lists the starters with the pictures already added disabled and marked Added", async () => {
    panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    const menu = await screen.findByRole("menu", { name: "Add image" });
    expect(within(menu).getByRole("menuitem", { name: /Choose a picture…/ })).toHaveTextContent("PNG or JPEG");
    expect(within(menu).getByText("Starters")).toBeInTheDocument();
    const items = within(menu).getAllByRole("menuitem").map((i) => i.textContent);
    expect(items.slice(1)).toEqual(["Contour" + "Added", "Phase", "Orbit", "Tide", "Fold", "Lanes"]);
    expect(within(menu).getByRole("menuitem", { name: /Contour/ })).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByRole("button", { name: "Add image" })).toHaveAttribute("aria-expanded", "true");
  });

  it("a starter sends imaging.add {starter}", async () => {
    const { client } = panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Orbit/ }));
    expect(client.callsOf("imagingAdd")).toEqual([[addStarter.params]]);
    await thumb("Orbit");
    expect(thumbNames()).toEqual(["Contour", "Lake at dusk", "Orbit"]);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("choosing a picture opens the chooser, inspects it, and shows the crop dialog over the preview", async () => {
    const { client } = panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    const dialog = await screen.findByRole("dialog", { name: "Add picture" });
    expect(client.callsOf("imagingPickPicture")).toEqual([[]]);
    expect(client.callsOf("imagingInspect")).toEqual([["/Users/me/Pictures/field.jpg"]]);
    expect(within(dialog).getByRole("group", { name: "Crop frame for field.jpg" })).toBeInTheDocument();
    expect(within(dialog).getByRole("img", { name: /Preview of Home/ })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(client.callsOf("imagingAdd")).toEqual([]);
  });

  it("Add picture sends imaging.add {path, crop} in source pixels (the contract's example)", async () => {
    const { client } = panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Add picture" }));
    expect(client.callsOf("imagingAdd")).toEqual([[add.params]]);
    expect(await thumb("Field")).toBeInTheDocument();
    expect(thumbNames()).toEqual(["Contour", "Lake at dusk", "Field"]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("zooming with the wheel and moving with the keys changes the crop, which stays inside the picture", async () => {
    const { client } = panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    const frame = within(await screen.findByRole("dialog")).getByRole("group", { name: /Crop frame/ });
    fireEvent.wheel(frame, { deltaY: -400 }); // zoom in
    for (let i = 0; i < 40; i++) fireEvent.keyDown(frame, { key: "ArrowLeft" }); // the square runs into the left edge
    await userEvent.click(screen.getByRole("button", { name: "Add picture" }));
    const crop = (client.callsOf("imagingAdd")[0]![0] as { crop: { x: number; y: number; size: number } }).crop;
    expect(crop.size).toBeLessThan(3024);
    expect(crop.size).toBeGreaterThan(0);
    expect(crop.x).toBe(0);
    expect(crop.x + crop.size).toBeLessThanOrEqual(4032);
    expect(crop.y + crop.size).toBeLessThanOrEqual(3024);
  });

  it("dragging the frame moves the square and never takes it outside the picture", async () => {
    const { client } = panel();
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    const frame = within(await screen.findByRole("dialog")).getByRole("group", { name: /Crop frame/ });
    fireEvent.wheel(frame, { deltaY: -300 });
    fireEvent.pointerDown(frame, { pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.pointerMove(frame, { pointerId: 1, clientX: 100000, clientY: 100000 }); // the picture dragged far right and down
    fireEvent.pointerUp(frame, { pointerId: 1 });
    await userEvent.click(screen.getByRole("button", { name: "Add picture" }));
    const crop = (client.callsOf("imagingAdd")[0]![0] as { crop: { x: number; y: number; size: number } }).crop;
    expect(crop.x).toBe(0);
    expect(crop.y).toBe(0);
  });

  it("a picture that is not a PNG or JPEG shows the design's toast", async () => {
    const { client } = panel();
    client.imagingPicked = "/Users/me/Pictures/scan.tiff";
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    expect(await screen.findByText("Could not add “scan.tiff”: it is not a PNG or JPEG picture")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("refusals of the add show as toasts: unsupported, too_large, corrupt, full, unreadable, a crop outside", async () => {
    const cases: [ServiceError, string][] = [
      [ServiceError.rpc(-32602, "x", { key: "path", reason: "too_large" }), "Could not add “field.jpg”: it is too large"],
      [ServiceError.rpc(-32602, "x", { key: "path", reason: "corrupt" }), "Could not add “field.jpg”: the file is damaged"],
      [ServiceError.rpc(-32602, "x", { key: "wallpapers", reason: "full" }), "Could not add “field.jpg”: a wallpaper list holds at most 64 pictures"],
      [ServiceError.rpc(-32004, "unreadable"), "Could not read “field.jpg”"],
      [ServiceError.rpc(addError.error.code, addError.error.message, addError.error.data), "Could not add “field.jpg”: the crop square leaves the picture (4032 x 3024)"],
    ];
    for (const [err, text] of cases) {
      const { client, unmount } = panel();
      client.fail("imagingAdd", err);
      await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
      await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
      await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Add picture" }));
      expect(await screen.findByText(text)).toBeInTheDocument();
      await waitFor(() => expect(screen.queryByRole("img", { name: /Adding/ })).toBeNull());
      expect(thumbNames()).toEqual(["Contour", "Lake at dusk"]);
      unmount();
    }
  });

  it("cancelling the chooser does nothing", async () => {
    const { client } = panel({ imagingPicked: null });
    await userEvent.click(await screen.findByRole("button", { name: "Add image" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Choose a picture…/ }));
    await wait();
    expect(client.callsOf("imagingInspect")).toEqual([]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Escape closes the menu and returns focus to the tile; the keys move through the starters", async () => {
    panel();
    const tile = await screen.findByRole("button", { name: "Add image" });
    tile.focus();
    await userEvent.keyboard("{Enter}");
    const menu = await screen.findByRole("menu", { name: "Add image" });
    expect(within(menu).getByRole("menuitem", { name: /Choose a picture…/ })).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    expect(within(menu).getByRole("menuitem", { name: /Phase/ })).toHaveFocus(); // Contour is disabled and skipped
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(tile).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}"); // Down on Add image opens its menu
    expect(await screen.findByRole("menu", { name: "Add image" })).toBeInTheDocument();
  });
});

describe("Wallpaper panel: the thumbnail menu", () => {
  const open = async (name: string) => {
    fireEvent.contextMenu(await thumb(name));
    return screen.findByRole("menu", { name: `${name} menu` });
  };

  it("a right click offers Use as wallpaper, Move left, Move right and Remove", async () => {
    panel();
    const menu = await open("Lake at dusk");
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Use as wallpaper", "Move left", "Move right", "Remove"]);
    expect(within(menu).getByRole("menuitem", { name: "Move right" })).toHaveAttribute("aria-disabled", "true"); // last
  });

  it("the Menu key opens it from a focused thumbnail", async () => {
    panel();
    (await thumb("Contour")).focus();
    await userEvent.keyboard("{ContextMenu}");
    expect(await screen.findByRole("menu", { name: "Contour menu" })).toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Contour" })).toHaveFocus();
  });

  it("Use as wallpaper sends imaging.set with that id first (a click on the thumbnail does the same)", async () => {
    const { client } = panel();
    await userEvent.click(within(await open("Lake at dusk")).getByRole("menuitem", { name: "Use as wallpaper" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ wallpapers: [LAKE, "contour"] }]]);
    await waitFor(() => expect(thumbNames()).toEqual(["Lake at dusk", "Contour"]));
    expect(screen.getByRole("button", { name: "Lake at dusk" })).toHaveAttribute("aria-pressed", "true");
    await userEvent.click(screen.getByRole("button", { name: "Contour" }));
    expect(client.callsOf("imagingSet")[1]).toEqual([{ wallpapers: ["contour", LAKE] }]);
  });

  it("Move left and Move right send the swapped order", async () => {
    const { client } = panel();
    await userEvent.click(within(await open("Lake at dusk")).getByRole("menuitem", { name: "Move left" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ wallpapers: [LAKE, "contour"] }]]);
    await waitFor(() => expect(thumbNames()).toEqual(["Lake at dusk", "Contour"]));
    await userEvent.click(within(await open("Lake at dusk")).getByRole("menuitem", { name: "Move right" }));
    expect(client.callsOf("imagingSet")[1]).toEqual([{ wallpapers: ["contour", LAKE] }]);
  });

  it("Remove sends imaging.remove and says Removed <name>; removing the last one leaves none", async () => {
    const { client } = panel();
    await userEvent.click(within(await open("Lake at dusk")).getByRole("menuitem", { name: "Remove" }));
    expect(client.callsOf("imagingRemove")).toEqual([[{ id: LAKE }]]);
    expect(await screen.findByText("Removed Lake at dusk")).toBeInTheDocument();
    await waitFor(() => expect(thumbNames()).toEqual(["Contour"]));
    await userEvent.click(within(await open("Contour")).getByRole("menuitem", { name: "Remove" }));
    expect(await screen.findByText(/No wallpaper/)).toBeInTheDocument();
  });

  it("a refused edit toasts the reason and leaves the list", async () => {
    const { client } = panel();
    client.fail("imagingRemove", ServiceError.rpc(-32004, "config.toml could not be written"));
    await userEvent.click(within(await open("Lake at dusk")).getByRole("menuitem", { name: "Remove" }));
    expect(await screen.findByText(/Could not remove Lake at dusk/)).toBeInTheDocument();
    expect(thumbNames()).toEqual(["Contour", "Lake at dusk"]);
  });
});

describe("Wallpaper panel: Rotate", () => {
  it.each([
    ["Off", 0],
    ["Every 10 minutes", 600],
    ["Every hour", 3600],
    ["Every day", 86400],
  ])("%s sends imaging.set {rotate_s: %i}", async (label, seconds) => {
    // Start from a value that differs from the one chosen (the select sends nothing for the current value).
    const start = seconds === 600 ? 0 : 600;
    const { client } = panel({ imagingState: as<Wallpapers>({ ...get.result, rotate_s: start }) });
    await userEvent.click(await screen.findByRole("button", { name: /^Rotate/ }));
    const list$ = await screen.findByRole("listbox", { name: "Rotate" });
    expect(within(list$).getAllByRole("option").map((o) => o.textContent)).toEqual(["Off", "Every 10 minutes", "Every hour", "Every day"]);
    await userEvent.click(within(list$).getByRole("option", { name: label }));
    expect(client.callsOf("imagingSet")).toEqual([[{ rotate_s: seconds }]]);
    await waitFor(() => expect(screen.getByRole("button", { name: /^Rotate/ })).toHaveTextContent(label));
  });

  it("marks the current option, and reads a value set elsewhere in its own unit", async () => {
    panel({ imagingState: as<Wallpapers>({ ...get.result, rotate_s: 7200 }) });
    const button = await screen.findByRole("button", { name: /^Rotate/ });
    expect(button).toHaveTextContent("Every 2 hours");
    await userEvent.click(button);
    expect(within(await screen.findByRole("listbox")).getAllByRole("option").filter((o) => o.getAttribute("aria-selected") === "true")).toEqual([]);
    await userEvent.keyboard("{Escape}");
    expect(button).toHaveFocus();
  });
});

describe("Wallpaper panel: scope (design/patterns/scope.md)", () => {
  it("All computers while this computer uses the shared value: edits send no scope or slot, no note", async () => {
    const { client } = panel();
    fireEvent.contextMenu(await thumb("Lake at dusk"));
    await userEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: "Move left" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ wallpapers: [LAKE, "contour"] }]]);
    expect(screen.queryByText(/differs|Overrides|Same as all/i)).toBeNull();
  });

  it("<Computer> only while the computer uses the shared value: the note, and the first edit sends scope this_computer", async () => {
    const { client } = panel({}, "this_computer");
    await thumb("Contour");
    expect(screen.getByText("Same as all computers")).toBeInTheDocument();
    await userEvent.click(await screen.findByRole("button", { name: /^Rotate/ }));
    await userEvent.click(await screen.findByRole("option", { name: "Every day" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ rotate_s: 86400, scope: "this_computer" }]]);
    // Now this computer has its own: a notification carries the scope, and the next edit sends neither.
    await waitFor(() => expect(screen.getByText("Overrides all computers")).toBeInTheDocument());
    await userEvent.click(screen.getByRole("button", { name: /^Rotate/ }));
    await userEvent.click(await screen.findByRole("option", { name: "Every hour" }));
    expect(client.callsOf("imagingSet")[1]).toEqual([{ rotate_s: 3600 }]);
  });

  it("<Computer> only while it uses its own: Overrides all computers, edits send neither scope nor slot", async () => {
    const { client } = panel(own(), "this_computer");
    await thumb("Contour");
    expect(screen.getByText("Overrides all computers")).toBeInTheDocument();
    expect(client.callsOf("imagingGet")).toEqual([[], ["global"]]);
    fireEvent.contextMenu(screen.getByRole("button", { name: "Lake at dusk" }));
    await userEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: "Move left" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ wallpapers: [LAKE, "contour"] }]]);
  });

  it("All computers while this computer uses its own: shows and edits the shared slot (`slot: global`) under 'differs'", async () => {
    const { client } = panel(own(), "global");
    await thumb("Contour");
    expect(screen.getByText("Studio Mac differs")).toBeInTheDocument();
    expect(client.callsOf("imagingGet")).toEqual([[], ["global"]]);
    expect(screen.getByRole("button", { name: /^Rotate/ })).toHaveTextContent("Every hour"); // the shared slot's interval
    await userEvent.click(screen.getByRole("button", { name: /^Rotate/ }));
    await userEvent.click(await screen.findByRole("option", { name: "Every day" }));
    expect(client.callsOf("imagingSet")).toEqual([[{ rotate_s: 86400, slot: "global" }]]);
    await waitFor(() => expect(screen.getByRole("button", { name: /^Rotate/ })).toHaveTextContent("Every day"));
    expect(screen.getByText("Studio Mac differs")).toBeInTheDocument(); // still its own: the scope did not change
    const m = client.imagingSim;
    expect(m.scope).toBe("this_computer");
  });

  it("sends `slot` only when the service reported it: an older service gets the interim line", async () => {
    const { client } = panel(own({ imagingNoSlot: true }), "global");
    expect(await screen.findByText("Studio Mac uses its own settings, so the shared ones are not shown here.")).toBeInTheDocument();
    expect(client.callsOf("imagingGet")).toEqual([[]]);
    expect(screen.queryByRole("group", { name: "Wallpapers" })).toBeNull();
  });

  it("the head note names this computer, or 'This computer' with no name", async () => {
    panel(own(), "global", null);
    expect(await screen.findByText("This computer differs")).toBeInTheDocument();
  });

  it("a scope change made elsewhere arrives as a notification and moves the notes", async () => {
    const { client } = panel({}, "this_computer");
    expect(await screen.findByText("Same as all computers")).toBeInTheDocument();
    act(() => client.notify("imaging", setScope.result));
    expect(await screen.findByText("Overrides all computers")).toBeInTheDocument();
  });
});

describe("no colour literal in the feature", () => {
  it("src/features/imaging/** outside the tests uses tokens only", () => {
    const dir = __dirname;
    for (const f of readdirSync(dir).filter((n) => !/\.test\.tsx?$/.test(n))) {
      const text = readFileSync(join(dir, f), "utf8");
      expect(text, f).not.toMatch(/#[0-9a-fA-F]{3,8}\b|\brgba?\(|\bhsla?\(|\boklch\(|\bhwb\(/);
    }
  });
});
