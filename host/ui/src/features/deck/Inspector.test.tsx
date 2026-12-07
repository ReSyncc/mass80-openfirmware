import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { DeckScreen } from "./DeckScreen";
import { fixture, fixtureOptions, getResult, library, pluginTypes, actionTypes } from "./testing";
import type { PageSet } from "./types";

beforeEach(() => {
  window.localStorage.clear();
});

async function open(over: MockOptions = {}) {
  const client = new MockServiceClient(fixtureOptions(over));
  renderWith(<DeckScreen />, {}, client);
  await screen.findByRole("grid", { name: "Main page, 4 by 4" });
  return client;
}
const cell = (id: string) => screen.getByTestId(`cell-${id}`);
const select = (id: string) => userEvent.click(cell(id));
const save = () => userEvent.click(screen.getByRole("button", { name: "Save" }));
const saved = (c: MockServiceClient, id: string) => (c.callsOf("deckSet").at(-1)![0] as PageSet[]).flatMap((p) => p.buttons).find((b) => b.id === id)!;

describe("inspector head and states", () => {
  it("says what to do when nothing is selected, and keeps Duplicate and Remove disabled", async () => {
    await open();
    expect(screen.getByText("Select a button to edit it, or click an empty cell to add one.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Duplicate" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Remove" })).toBeDisabled();
  });

  it("shows the button's name, position, a Not tested pill, and the mark goes after Test", async () => {
    const client = await open();
    await select("mute");
    expect(screen.getByText("Row 1, column 1 · Main")).toBeInTheDocument();
    expect(screen.getByText("Not tested")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    expect(await screen.findByTestId("test-result")).toHaveTextContent("Finished in 12 ms");
    expect(client.callsOf("deckTest")).toEqual([[getResult().pages[0]!.buttons[0]!.action, "mute"]]);
    expect(screen.queryByText("Not tested")).toBeNull();
    // remembered by the app: still tested after selecting something else and back
    await select("term");
    await select("mute");
    expect(screen.queryByText("Not tested")).toBeNull();
  });

  it("marks the button as not tested again when its action changes", async () => {
    await open();
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    await screen.findByTestId("test-result");
    await userEvent.selectOptions(screen.getByLabelText("Action"), "media");
    expect(screen.getByText("Not tested")).toBeInTheDocument();
  });

  it("shows the result box for a failed run with its output, and for a refused one", async () => {
    const failed = fixture("ipc_deck_test_failed").result;
    await open({ deckTestResult: failed });
    await select("term");
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    const box = await screen.findByTestId("test-result");
    expect(box).toHaveTextContent("Failed: exit code 1");
    expect(box).toHaveTextContent("nope");
  });

  it("shows Refused and Still running words", async () => {
    await open({ deckTestResult: { ok: false, result: "refused", detail: "action not available", ms: null, log: "" } });
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    expect(await screen.findByTestId("test-result")).toHaveTextContent("Refused: action not available");
  });

  it("shows Still running for a run past 10 s", async () => {
    await open({ deckTestResult: { ok: true, result: "ok", detail: "still running", ms: null, log: "" } });
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    expect(await screen.findByTestId("test-result")).toHaveTextContent("Still running");
  });

  it("tests a changed action without a button id (the service only takes a stored action with it)", async () => {
    const client = await open();
    await select("mute");
    await userEvent.selectOptions(screen.getByLabelText("Action"), "media");
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    await screen.findByTestId("test-result");
    expect(client.callsOf("deckTest")).toEqual([[{ type: "media", params: { key: "play_pause" } }]]);
  });

  it("Duplicate copies into the next empty cell and focuses Label; Remove leaves at once", async () => {
    await open();
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Duplicate" }));
    expect(screen.getByLabelText("Label")).toHaveValue("Mute copy");
    expect(screen.getByLabelText("Label")).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(screen.queryByTestId("cell-button-1")).toBeNull();
  });
});

describe("colour", () => {
  it("is a radio group of nine named hues; a click writes hue, arrows move and select", async () => {
    const client = await open();
    await select("mute");
    const group = screen.getByRole("radiogroup", { name: "Colour" });
    expect(within(group).getAllByRole("radio").map((r) => r.getAttribute("aria-label"))).toEqual([
      "Neutral", "Red", "Orange", "Yellow", "Green", "Teal", "Blue", "Purple", "Pink",
    ]);
    expect(within(group).getByRole("radio", { name: "Red" })).toBeChecked();
    expect(screen.getByText("Red", { selector: "span" })).toBeInTheDocument();
    await userEvent.click(within(group).getByRole("radio", { name: "Blue" }));
    await userEvent.keyboard("{ArrowRight}");
    expect(within(group).getByRole("radio", { name: "Purple" })).toBeChecked();
    await userEvent.keyboard("{End}");
    expect(within(group).getByRole("radio", { name: "Pink" })).toBeChecked();
    await userEvent.keyboard("{ArrowRight}"); // wraps
    expect(within(group).getByRole("radio", { name: "Neutral" })).toBeChecked();
    await userEvent.click(within(group).getByRole("radio", { name: "Blue" }));
    await save();
    expect(saved(client, "mute").hue).toBe(6);
  });

  it("shows 'Own colours' for explicit bg/fg and 'Use theme colours' removes them", async () => {
    const client = await open();
    await select("lock");
    expect(screen.getByText("Own colours")).toBeInTheDocument();
    expect(within(screen.getByRole("radiogroup", { name: "Colour" })).queryByRole("radio", { checked: true })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Use theme colours" }));
    expect(screen.queryByText("Own colours")).toBeNull();
    await save();
    expect(saved(client, "lock")).toMatchObject({ bg: null, fg: null });
  });

  it("picking a swatch removes bg and fg", async () => {
    const client = await open();
    await select("lock");
    await userEvent.click(screen.getByRole("radio", { name: "Green" }));
    await save();
    expect(saved(client, "lock")).toMatchObject({ bg: null, fg: null, hue: 4 });
  });
});

describe("kind", () => {
  it("is a segmented radio group; Folder swaps Action for Opens (pages other than the first, and New page)", async () => {
    const client = await open();
    await select("term");
    expect(screen.getByRole("radio", { name: "Push" })).toBeChecked();
    await userEvent.click(screen.getByRole("radio", { name: "Folder" }));
    expect(screen.queryByLabelText("Action")).toBeNull();
    expect(screen.queryByRole("button", { name: "Test" })).toBeNull();
    const opens = screen.getByLabelText("Opens");
    expect(within(opens).getAllByRole("option").map((o) => o.textContent)).toEqual(["Choose a page", "Media", "New page"]);
    expect(screen.getByText("Choose the page this folder opens.")).toBeInTheDocument();
    await userEvent.selectOptions(opens, "media");
    await save();
    expect(saved(client, "term")).toMatchObject({ kind: "folder", target: "media", action: null });
  });

  it("New page creates a page and targets it", async () => {
    await open();
    await select("more");
    await userEvent.selectOptions(screen.getByLabelText("Opens"), "__new");
    expect(screen.getByRole("textbox", { name: "Rename" })).toHaveValue("Page 3");
  });

  it("Toggle explains where its state comes from", async () => {
    await open();
    await select("lights");
    expect(screen.getByRole("radio", { name: "Toggle" })).toBeChecked();
    expect(screen.getByText("The keyboard shows on or off as the computer reports it.")).toBeInTheDocument();
  });
});

describe("icon search", () => {
  it("shows the current icon and six suggestions, with the count in the placeholder", async () => {
    const client = await open();
    await select("mute");
    const field = screen.getByRole("searchbox", { name: "Icon" });
    await waitFor(() => expect(field).toHaveAttribute("placeholder", "Search 14 icons or drop an image"));
    const list = screen.getByRole("listbox", { name: "Icons" });
    await waitFor(() => expect(within(list).getAllByRole("option")).toHaveLength(7));
    expect(within(list).getAllByRole("option")[0]).toHaveAttribute("aria-label", "mic off");
    expect(within(list).getAllByRole("option")[0]).toHaveAttribute("aria-selected", "true");
    expect(client.callsOf("deckIconsSearch")[0]).toEqual(["", 7]);
    expect(screen.getByRole("button", { name: "Show all icons" })).toHaveTextContent("Show all");
  });

  it("says 'Search icons or drop an image' before the first answer", async () => {
    const client = new MockServiceClient(fixtureOptions());
    const release = client.hold("deckIconsSearch");
    renderWith(<DeckScreen />, {}, client);
    await screen.findByRole("grid");
    await select("mute");
    expect(screen.getByRole("searchbox", { name: "Icon" })).toHaveAttribute("placeholder", "Search icons or drop an image");
    release();
    await waitFor(() => expect(screen.getByRole("searchbox", { name: "Icon" })).toHaveAttribute("placeholder", "Search 14 icons or drop an image"));
  });

  it("searches after 150 ms with limit 15, draws previews tinted by hue, announces the count, and a pick writes icon_src", async () => {
    const client = await open();
    await select("mute");
    await userEvent.type(screen.getByRole("searchbox", { name: "Icon" }), "vol");
    const option = await screen.findByRole("option", { name: "volume 1" });
    expect(within(screen.getByRole("listbox", { name: "Icons" })).getAllByRole("option")).toHaveLength(2);
    expect(client.callsOf("deckIconsSearch").at(-1)).toEqual(["vol", 15]);
    expect(await screen.findByText("2 icons")).toBeInTheDocument();
    await waitFor(() => expect(option.querySelector('[data-tint="true"]')).not.toBeNull());
    expect(client.callsOf("deckIconsPreview")).toContainEqual(["lib:lucide/volume-1", 40]);
    await userEvent.click(option);
    await save();
    expect(saved(client, "mute").icon_src).toBe("lib:lucide/volume-1");
  });

  it("moves through results with the arrow keys and picks with Enter", async () => {
    const client = await open();
    await select("mute");
    const field = screen.getByRole("searchbox", { name: "Icon" });
    await userEvent.type(field, "vol");
    await screen.findByRole("option", { name: "volume 2" });
    await userEvent.keyboard("{ArrowDown}");
    expect(screen.getByRole("option", { name: "volume 1" })).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}{Enter}");
    await save();
    expect(saved(client, "mute").icon_src).toBe("lib:lucide/volume-2");
  });

  it("says when nothing matches", async () => {
    await open();
    await select("mute");
    await userEvent.type(screen.getByRole("searchbox", { name: "Icon" }), "zzz");
    expect(await screen.findByText("No icon matches “zzz”.")).toBeInTheDocument();
  });

  it("Show all opens a dialog with limit 200 and the 'Showing 200 of N' caption", async () => {
    const big = Array.from({ length: 250 }, (_, i) => ({ id: `lucide/i-${i}`, name: `icon ${i}`, pack: "lucide" }));
    const client = await open({ deckLibrary: big });
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Show all icons" }));
    const dlg = await screen.findByRole("dialog", { name: "All icons" });
    await waitFor(() => expect(within(dlg).getAllByRole("option")).toHaveLength(200));
    expect(client.callsOf("deckIconsSearch").at(-1)).toEqual(["", 200]);
    expect(within(dlg).getByText("Showing 200 of 250. Type to narrow the search.")).toBeInTheDocument();
    await userEvent.type(within(dlg).getByRole("searchbox"), "icon 24");
    await waitFor(() => expect(within(dlg).queryByText(/Showing 200/)).toBeNull());
    await userEvent.click(within(dlg).getByRole("option", { name: "icon 24" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await save();
    expect(saved(client, "mute").icon_src).toBe("lib:lucide/i-24");
  });

  it("Escape closes the dialog", async () => {
    await open();
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Show all icons" }));
    await screen.findByRole("dialog");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("Choose an image in the dialog sets a path icon_src, shown full colour", async () => {
    const client = await open();
    client.picked.file = "/Users/studio/Pictures/logo.png";
    await select("mute");
    await userEvent.click(screen.getByRole("button", { name: "Show all icons" }));
    await userEvent.click(await screen.findByRole("button", { name: "Choose an image" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(client.callsOf("deckIconsPreview")).toContainEqual(["/Users/studio/Pictures/logo.png", 40]);
    await save();
    expect(saved(client, "mute").icon_src).toBe("/Users/studio/Pictures/logo.png");
    const opt = within(screen.getByRole("listbox", { name: "Icons" })).getAllByRole("option")[0]!;
    await waitFor(() => expect(opt.querySelector('[data-tint="false"]')).not.toBeNull());
  });
});

describe("image drop", () => {
  const dropOn = (field: HTMLElement, file: File) =>
    fireEvent.drop(field, { dataTransfer: { files: [file], types: ["Files"] } });
  const fileWithPath = (name: string, path: string) => Object.assign(new File(["x"], name), { path });

  it("shows the drop prompt on drag over", async () => {
    await open();
    await select("mute");
    const field = screen.getByRole("searchbox", { name: "Icon" });
    fireEvent.dragOver(field, { dataTransfer: { files: [], types: ["Files"] } });
    expect(field).toHaveAttribute("placeholder", "Drop the image to use it");
    fireEvent.dragLeave(field);
    expect(field).not.toHaveAttribute("placeholder", "Drop the image to use it");
  });

  it("sets a local path icon_src, which is rendered by the service on Save", async () => {
    const client = await open();
    await select("mute");
    dropOn(screen.getByRole("searchbox", { name: "Icon" }), fileWithPath("cat.png", "/Users/studio/cat.png"));
    await save();
    expect(saved(client, "mute").icon_src).toBe("/Users/studio/cat.png");
  });

  it("refuses a file that is not a PNG, JPEG or SVG, and a file without a usable path", async () => {
    const client = await open();
    await select("mute");
    const field = screen.getByRole("searchbox", { name: "Icon" });
    dropOn(field, fileWithPath("notes.txt", "/Users/studio/notes.txt"));
    expect(await screen.findByText("Use a PNG, JPEG or SVG file.")).toBeInTheDocument();
    dropOn(field, new File(["x"], "cat.png"));
    expect(await screen.findByText("That file is not an image this app can read.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    expect(client.callsOf("deckSet")).toHaveLength(0);
  });
});

describe("action forms", () => {
  it("lists the built-in types in the contract's order", async () => {
    await open();
    await select("mute");
    const opts = within(screen.getByLabelText("Action")).getAllByRole("option").map((o) => o.textContent);
    expect(opts).toEqual(actionTypes().map((t) => t.name));
    expect(opts.slice(0, 3)).toEqual(["Run a command", "Open a file, app or link", "Press a hotkey"]);
  });

  it("hotkey: key caps and the trust note", async () => {
    await open();
    await select("mute");
    expect(screen.getByRole("group", { name: /Shift .*M/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Record shortcut" })).toBeInTheDocument();
    expect(screen.getByTestId("trust-note")).toHaveTextContent(/Presses .*M on Studio Mac, as you\. The keyboard stores only the label and icon; nothing about the action\./);
  });

  it("command: the trust note shows the exact command line and the working folder", async () => {
    await open();
    await select("deploy");
    expect(screen.getByLabelText("Program")).toHaveValue("/Users/studio/bin/deploy.sh");
    expect(screen.getByLabelText("Argument 1")).toHaveValue("--prod");
    expect(screen.getByLabelText(/Working folder/)).toHaveValue("/Users/studio/site");
    const note = screen.getByTestId("trust-note");
    expect(within(note).getByTestId("command-line")).toHaveTextContent("/Users/studio/bin/deploy.sh --prod");
    expect(note).toHaveTextContent("Working folder: /Users/studio/site");
    expect(note).toHaveTextContent("Runs as you. It can do anything you can do on this computer.");
  });

  it("an unset action has no trust note; a page action has none either", async () => {
    await open();
    await userEvent.click(cell("empty:0,2"));
    expect(screen.queryByTestId("trust-note")).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText("Action"), "page");
    expect(screen.queryByTestId("trust-note")).toBeNull();
    expect(within(screen.getByLabelText("Page")).getAllByRole("option").map((o) => o.textContent)).toEqual(["Choose a page", "Main", "Media"]);
  });

  it("a plugin type's form is generated from its schema", async () => {
    const client = await open({ deckActionTypes: pluginTypes() });
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Weather");
    await userEvent.selectOptions(screen.getByLabelText("Action"), "weather.refresh");
    expect(screen.getByText("From weather")).toBeInTheDocument();
    // required has no "(optional)"; the others do
    expect(screen.getByLabelText("City")).toBeInTheDocument();
    expect(screen.getByLabelText("Units (optional)")).toHaveValue("metric");
    expect(screen.getByLabelText("Refresh every (minutes) (optional)")).toHaveAttribute("type", "number");
    expect(screen.getByRole("switch")).not.toBeChecked();
    expect(screen.getByText("Badge on severe weather")).toBeInTheDocument();
    expect(screen.getByText("City is required.")).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("City"), "Oslo");
    await userEvent.selectOptions(screen.getByLabelText("Units (optional)"), "imperial");
    fireEvent.change(screen.getByLabelText("Refresh every (minutes) (optional)"), { target: { value: "30" } });
    await userEvent.click(screen.getByRole("switch"));
    expect(screen.getByTestId("trust-note")).toHaveTextContent("Runs Refresh the weather from the plugin weather on Studio Mac.");
    await save();
    expect(saved(client, "button-1").action).toEqual({
      type: "weather.refresh",
      params: { city: "Oslo", units: "imperial", every_min: 30, alerts: true },
    });
  });

  it("a media key: the select lists the contract's keys and the note names the key", async () => {
    const client = await open();
    await select("mute");
    await userEvent.selectOptions(screen.getByLabelText("Action"), "media");
    await userEvent.selectOptions(screen.getByLabelText("Key"), "volume_up");
    expect(screen.getByTestId("trust-note")).toHaveTextContent("Presses the volume up media key on Studio Mac.");
    await save();
    expect(saved(client, "mute").action).toEqual({ type: "media", params: { key: "volume_up" } });
  });

  it("a folder button shows Opens and no Test", async () => {
    await open();
    await select("more");
    expect(screen.getByLabelText("Opens")).toHaveValue("media");
    expect(screen.queryByRole("button", { name: "Test" })).toBeNull();
    expect(screen.queryByText("Not tested")).toBeNull();
  });

  it("the Test button is disabled while the action is invalid", async () => {
    await open();
    await userEvent.click(cell("empty:0,2"));
    await userEvent.selectOptions(screen.getByLabelText("Action"), "command");
    expect(screen.getByRole("button", { name: "Test" })).toBeDisabled();
    expect(screen.getByText("Choose the program to run.")).toBeInTheDocument();
    await act(async () => undefined);
  });
});

it("has the library fixture the tests rely on", () => {
  expect(library()).toHaveLength(14);
});
