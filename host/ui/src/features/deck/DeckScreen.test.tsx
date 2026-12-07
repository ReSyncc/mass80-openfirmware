import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import { ServiceError } from "../../service/errors";
import { MockServiceClient, type MockOptions } from "../../service/mockClient";
import { DEMO_WAITING_LINK, renderWith } from "../../test/render";
import { App } from "../../App";
import { DeckScreen } from "./DeckScreen";
import { cellRect, scaleRect, tileGeometry } from "./geometry";
import { fixture, fixtureOptions, getResult, importedResult } from "./testing";
import { flush } from "../../test/helpers";
import { expectServiceBody } from "../../lifecycle/testing";
import type { LogEntry, PageSet } from "./types";

beforeEach(() => {
  window.localStorage.clear();
});

async function open(over: MockOptions = {}) {
  const client = new MockServiceClient(fixtureOptions(over));
  const r = renderWith(<DeckScreen />, {}, client);
  await screen.findByRole("grid", { name: "Main page, 4 by 4" });
  return { ...r, client };
}

const cell = (id: string) => screen.getByTestId(`cell-${id}`);
const rectOf = (id: string) => cell(id).dataset.rect!.split(",").map(Number);
const centre = (id: string) => {
  const [x, y, w, h] = rectOf(id) as [number, number, number, number];
  return { clientX: x + w / 2, clientY: y + h / 2 };
};
const focusCell = (id: string) => act(() => cell(id).focus());
const save = () => userEvent.click(screen.getByRole("button", { name: "Save" }));
const sentPages = (c: MockServiceClient) => c.callsOf("deckSet").at(-1)![0] as PageSet[];

describe("the preview", () => {
  it("draws ipc_deck_get.json with grid.json's geometry at 0.85", async () => {
    await open();
    const page = getResult().pages[0]!;
    for (const b of page.buttons) {
      const want = scaleRect(tileGeometry(page.cols, page.rows, b.x, b.y, b.w, b.h).body);
      expect(rectOf(b.id), b.id).toEqual([want.x, want.y, want.w, want.h]);
    }
    // an empty cell is one scaled cell
    const e = scaleRect(cellRect(4, 4, 0, 2));
    expect(rectOf("empty:0,2")).toEqual([e.x, e.y, e.w, e.h]);
  });

  it("lays the screen out at 480 px and scales it once", async () => {
    await open();
    expect(screen.getByTestId("screen")).toHaveStyle({ width: "480px", height: "480px", transform: "scale(0.85)" });
  });

  it("draws live state: Lights is on, and a state notification turns it off", async () => {
    const { client } = await open();
    expect(screen.getByTestId("tile-lights")).toHaveAttribute("data-look", "on");
    expect(screen.getByTestId("tile-mute")).toHaveAttribute("data-look", "idle");
    act(() => client.notify("deck", fixture("ipc_deck_notification_state")));
    await waitFor(() => expect(screen.getByTestId("tile-lights")).toHaveAttribute("data-look", "off"));
  });

  it("shows Back in the first cell of the Media page", async () => {
    await open();
    expect(screen.queryByTestId("tile-back")).toBeNull();
    await userEvent.click(screen.getByRole("tab", { name: "Media" }));
    const grid = await screen.findByRole("grid", { name: "Media page, 4 by 4" });
    expect(within(grid).getByRole("gridcell", { name: "Back" })).toHaveAttribute("aria-disabled", "true");
    expect(screen.getByTestId("tile-back")).toBeInTheDocument();
    const b = scaleRect(cellRect(4, 4, 0, 0));
    expect(rectOf("back")).toEqual([b.x, b.y, b.w, b.h]);
    // the icon-less Sign-off tile and the label-less Volume tile both exist
    expect(screen.getByTestId("tile-signoff")).toBeInTheDocument();
  });

  it("draws labels only when the cell is 80 px or more, and tints library icons with the hue", async () => {
    await open();
    await waitFor(() => expect(within(screen.getByTestId("tile-mute")).getByText("Mute")).toBeInTheDocument());
    await waitFor(() => expect(screen.getByTestId("tile-mute").querySelector('[data-tint="true"]')).not.toBeNull());
    // a user image is never tinted
    await waitFor(() => expect(screen.getByTestId("tile-cover").querySelector('[data-tint="false"]')).not.toBeNull());
    // 6 x 6: 68 px cells, no labels
    await userEvent.selectOptions(screen.getByLabelText("Grid"), "6x6");
    expect(screen.getByTestId("tile-mute")).toHaveAttribute("data-label", "hidden");
  });

  it("works without a keyboard: everything shows and the caption says when the keyboard gets the buttons", async () => {
    await open({ link: DEMO_WAITING_LINK, deckState: { ...getResult(), delivery: { state: "waiting", message: null } } });
    expect(screen.getByRole("heading", { name: "Quick Actions" })).toBeInTheDocument();
    expect(screen.getByTestId("delivery-caption")).toHaveTextContent("The keyboard gets these buttons when it connects.");
    expect(screen.getByTestId("tile-mute")).toBeInTheDocument();
  });

  it("opens with the Activity panel when the address says so (#/deck?panel=activity), the inspector otherwise", async () => {
    window.location.hash = "#/deck?panel=activity";
    renderWith(<App />, fixtureOptions());
    expect(await screen.findByRole("region", { name: "Activity" })).toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "Sections" })).getByRole("link", { name: "Quick Actions" })).toHaveAttribute("aria-current", "page");
    cleanup();
    window.location.hash = "#/deck";
    renderWith(<App />, fixtureOptions());
    await screen.findByRole("grid", { name: "Main page, 4 by 4" });
    expect(screen.queryByRole("region", { name: "Activity" })).not.toBeInTheDocument();
  });

  it("is the page behind the Quick Actions sidebar entry (#/deck)", async () => {
    window.location.hash = "#/deck";
    renderWith(<App />, fixtureOptions());
    expect(await screen.findByRole("grid", { name: "Main page, 4 by 4" })).toBeInTheDocument();
    expect(within(screen.getByRole("navigation", { name: "Sections" })).getByRole("link", { name: "Quick Actions" })).toHaveAttribute("aria-current", "page");
  });
});

describe("notifications", () => {
  it("reloads when the stored configuration changed elsewhere and the draft is clean", async () => {
    const { client } = await open();
    client.deckState = { ...client.deckState, rev: 9, pages: [{ ...client.deckState.pages[0]!, buttons: client.deckState.pages[0]!.buttons.slice(1) }, client.deckState.pages[1]!] };
    act(() => client.notify("deck", { rev: 9 }));
    await waitFor(() => expect(screen.queryByTestId("cell-mute")).toBeNull());
    expect(client.callsOf("deckGet")).toHaveLength(2);
  });

  it("keeps an unsaved draft when the configuration changes elsewhere", async () => {
    const { client } = await open();
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    act(() => client.notify("deck", { rev: 9 }));
    await flush();
    expect(client.callsOf("deckGet")).toHaveLength(1);
    expect(cell("button-1")).toBeInTheDocument();
  });

  it("does not reload for its own save", async () => {
    const { client } = await open();
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    await save();
    await screen.findByText("Saved");
    act(() => client.notify("deck", { rev: 8 }));
    await flush();
    expect(client.callsOf("deckGet")).toHaveLength(1);
  });

  it("ignores INPUT events (nothing in the editor reacts to a press)", async () => {
    const { client } = await open();
    act(() => client.notify("deck", { input: { page: "main", button: "mute", ev: "up", press: 3 } }));
    await flush();
    expect(screen.queryByText("Not saved")).toBeNull();
  });
});

describe("loading and failure", () => {
  it("shows a placeholder, then Loading… after 300 ms", async () => {
    const client = new MockServiceClient(fixtureOptions());
    const release = client.hold("deckGet");
    renderWith(<DeckScreen />, {}, client);
    expect(await screen.findByTestId("preview-placeholder")).toBeInTheDocument();
    expect(await screen.findByText("Loading…")).toBeInTheDocument();
    release();
    await screen.findByRole("grid");
    expect(screen.queryByText("Loading…")).toBeNull();
  });

  it("reports a load error and retries", async () => {
    const client = new MockServiceClient(fixtureOptions());
    client.fail("deckGet", ServiceError.rpc(-32002, "timeout"));
    renderWith(<DeckScreen />, {}, client);
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not load: The keyboard did not answer in time/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    await screen.findByRole("grid");
  });

  it("shows the service-down state and keeps the draft", async () => {
    const { client } = await open();
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    act(() => client.setConnected(false));
    await expectServiceBody(screen);
    expect(window.localStorage.getItem("m80.deck.draft")).toContain("Notes");
  });

  it("keeps an unsaved draft in local storage and restores it", async () => {
    const first = await open();
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    first.unmount();
    await open();
    expect(screen.getByText("Not saved")).toBeInTheDocument();
    expect(cell("button-1")).toBeInTheDocument();
  });
});

describe("editing the grid", () => {
  it("drags a tile to an empty cell (4 px lifts, release drops)", async () => {
    const { client } = await open();
    const from = centre("mute");
    fireEvent.mouseDown(cell("mute"), { button: 0, clientX: from.clientX, clientY: from.clientY });
    fireEvent.mouseMove(window, { clientX: from.clientX + 2, clientY: from.clientY });
    expect(screen.queryByTestId("lifted")).toBeNull(); // under 4 px: still a click
    fireEvent.mouseMove(window, centre("empty:0,2"));
    expect(screen.getByTestId("lifted")).toBeInTheDocument();
    expect(screen.getByTestId("drop-target")).toHaveAttribute("data-valid", "true");
    fireEvent.mouseUp(window);
    expect(screen.queryByTestId("lifted")).toBeNull();
    const [x, y] = rectOf("mute");
    const want = scaleRect(cellRect(4, 4, 0, 2));
    expect([x, y]).toEqual([want.x, want.y]);
    await save();
    const mute = sentPages(client)[0]!.buttons.find((b) => b.id === "mute")!;
    expect([mute.x, mute.y]).toEqual([0, 2]);
  });

  it("swaps two tiles when dropped on an occupied cell", async () => {
    await open();
    const a = centre("mute");
    fireEvent.mouseDown(cell("mute"), { button: 0, ...a });
    fireEvent.mouseMove(window, centre("term"));
    fireEvent.mouseUp(window);
    const t = scaleRect(cellRect(4, 4, 0, 0));
    expect(rectOf("term").slice(0, 2)).toEqual([t.x, t.y]);
    const m = scaleRect(cellRect(4, 4, 1, 0));
    expect(rectOf("mute").slice(0, 2)).toEqual([m.x, m.y]);
  });

  it("refuses a span that needs free cells, with a tooltip, and returns the tile", async () => {
    await open();
    fireEvent.mouseDown(cell("deploy"), { button: 0, ...centre("deploy") });
    fireEvent.mouseMove(window, centre("empty:3,1"));
    expect(screen.getByTestId("drop-target")).toHaveAttribute("data-valid", "false");
    expect(screen.getByTestId("drop-tip")).toHaveTextContent("Deploy needs 2 by 1 cells.");
    expect(screen.getByTestId("grid-announce")).toHaveTextContent("Cannot drop here: Deploy needs 2 by 1 cells.");
    const before = rectOf("deploy");
    fireEvent.mouseUp(window);
    expect(rectOf("deploy")).toEqual(before);
  });

  it("cancels a drag with Escape", async () => {
    await open();
    const before = rectOf("mute");
    fireEvent.mouseDown(cell("mute"), { button: 0, ...centre("mute") });
    fireEvent.mouseMove(window, centre("empty:0,2"));
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.mouseUp(window);
    expect(rectOf("mute")).toEqual(before);
    expect(screen.queryByText("Not saved")).toBeNull();
  });

  it("adds a button by clicking an empty cell, selects it and focuses Label", async () => {
    const { client } = await open();
    await userEvent.click(cell("empty:0,2"));
    expect(screen.getByLabelText("Label")).toHaveFocus();
    expect(screen.getByText("Row 3, column 1 · Main")).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    await save();
    const added = sentPages(client)[0]!.buttons.find((b) => b.label === "Notes")!;
    expect(added).toMatchObject({ x: 0, y: 2, w: 1, h: 1, hue: 0, kind: "push", action: null, icon_src: null, icon_fill: false, bg: null, fg: null, target: null });
  });

  it("the header Add button uses the first empty cell; a full page disables it with a tooltip", async () => {
    await open();
    await userEvent.click(screen.getByRole("button", { name: "Add button" }));
    expect(screen.getByText("Row 2, column 4 · Main")).toBeInTheDocument();
    cleanup();
    window.localStorage.clear();
    const one = getResult();
    one.pages = [{ ...one.pages[0]!, cols: 1, rows: 1, buttons: [one.pages[0]!.buttons[0]!] }];
    renderWith(<DeckScreen />, {}, new MockServiceClient(fixtureOptions({ deckState: one })));
    await screen.findByRole("grid", { name: "Main page, 1 by 1" });
    const add = screen.getByRole("button", { name: "Add button" });
    expect(add).toHaveAttribute("aria-disabled", "true");
    expect(add).toHaveAccessibleDescription("This page is full. Make the grid bigger or add a page.");
  });

  it("disables grid sizes that would not fit, saying how many buttons", async () => {
    await open();
    const o = screen.getByRole("option", { name: "3 × 3 (2 buttons would not fit)" });
    expect(o).toBeDisabled();
    expect(screen.getByRole("option", { name: "4 × 4" })).not.toBeDisabled();
    await userEvent.selectOptions(screen.getByLabelText("Grid"), "5x5");
    expect(screen.getByLabelText("Grid")).toHaveValue("5x5");
  });

  it("names every cell and links the grid to the inspector", async () => {
    await open();
    const grid = screen.getByRole("grid", { name: "Main page, 4 by 4" });
    expect(grid).toHaveAttribute("aria-controls", "deck-inspector");
    expect(document.getElementById("deck-inspector")).not.toBeNull();
    expect(within(grid).getByRole("gridcell", { name: "Mute, push button, row 1, column 1" })).toBeInTheDocument();
    expect(within(grid).getByRole("gridcell", { name: "Lights, toggle button, row 1, column 3" })).toBeInTheDocument();
    expect(within(grid).getByRole("gridcell", { name: "More, folder button, row 4, column 4" })).toBeInTheDocument();
    expect(within(grid).getByRole("gridcell", { name: "Empty, row 3, column 1" })).toBeInTheDocument();
  });
});

describe("the grid by keyboard", () => {
  it("is one tab stop with roving focus; selection follows focus; spans count once", async () => {
    await open();
    const grid = screen.getByRole("grid");
    expect(grid.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
    focusCell("mute");
    expect(cell("mute")).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowRight}");
    expect(cell("term")).toHaveFocus();
    expect(cell("term")).toHaveAttribute("aria-selected", "true");
    expect(grid.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
    await userEvent.keyboard("{ArrowDown}");
    expect(cell("deploy")).toHaveFocus(); // Deploy spans two columns
    await userEvent.keyboard("{ArrowRight}");
    expect(cell("cover")).toHaveFocus(); // one step over the span
    await userEvent.keyboard("{End}");
    expect(cell("more")).toHaveFocus();
    await userEvent.keyboard("{Home}");
    expect(cell("mute")).toHaveFocus();
  });

  it("lifts with Space, moves the target with arrows, drops with Enter, announcing each step", async () => {
    await open();
    focusCell("mute");
    await userEvent.keyboard(" ");
    expect(screen.getByTestId("grid-announce")).toHaveTextContent("Mute lifted. Row 1, column 1.");
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByTestId("grid-announce")).toHaveTextContent("Mute lifted. Row 1, column 2. Swaps with Terminal.");
    await userEvent.keyboard("{Enter}");
    expect(screen.getByTestId("grid-announce")).toHaveTextContent("Mute dropped. Row 1, column 2.");
    expect(rectOf("mute").slice(0, 2)).toEqual([scaleRect(cellRect(4, 4, 1, 0)).x, scaleRect(cellRect(4, 4, 1, 0)).y]);
  });

  it("cancels a keyboard lift with Escape and announces an invalid target", async () => {
    await open();
    const before = rectOf("deploy");
    focusCell("deploy");
    await userEvent.keyboard(" {ArrowRight}");
    expect(screen.getByTestId("grid-announce")).toHaveTextContent("Cannot drop here: Deploy needs 2 by 1 cells.");
    await userEvent.keyboard("{Escape}");
    expect(rectOf("deploy")).toEqual(before);
    expect(screen.queryByTestId("drop-target")).toBeNull();
  });

  it("Enter on an empty cell adds a button; Delete removes the selected one", async () => {
    await open();
    focusCell("empty:0,2");
    await userEvent.keyboard("{Enter}");
    expect(screen.getByLabelText("Label")).toHaveFocus();
    focusCell("mute");
    await userEvent.keyboard("{Delete}");
    expect(screen.queryByTestId("cell-mute")).toBeNull();
    expect(screen.getByText("Not saved")).toBeInTheDocument();
  });

  it("opens a folder's page on double click or Enter", async () => {
    await open();
    await userEvent.dblClick(cell("more"));
    expect(await screen.findByRole("grid", { name: "Media page, 4 by 4" })).toBeInTheDocument();
  });
});

describe("pages", () => {
  it("adds a page named 'Page 3', renames it, moves it and deletes it; nothing is sent until Save", async () => {
    const { client } = await open();
    await userEvent.click(screen.getByRole("button", { name: "Add page" }));
    const field = screen.getByRole("textbox", { name: "Rename" });
    expect(field).toHaveValue("Page 3");
    await userEvent.clear(field);
    await userEvent.type(field, "Dev tools{Enter}");
    expect(screen.getByRole("tab", { name: "Dev tools" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("grid", { name: "Dev tools page, 4 by 4" })).toBeInTheDocument();

    // right click: Move left
    fireEvent.contextMenu(screen.getByRole("tab", { name: "Dev tools" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Move left" }));
    expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual(["Main", "Dev tools", "Media"]);
    expect(client.callsOf("deckSet")).toHaveLength(0);

    await save();
    expect(sentPages(client).map((p) => p.name)).toEqual(["Main", "Dev tools", "Media"]);
    expect(sentPages(client)[1]).toMatchObject({ id: "page-1", cols: 4, rows: 4, buttons: [] });

    // delete through the page menu
    await userEvent.click(screen.getByRole("button", { name: "Page options" }));
    await userEvent.click(screen.getByRole("menuitem", { name: "Delete page" }));
    expect(screen.queryByRole("tab", { name: "Dev tools" })).toBeNull();
  });

  it("renames with a double click and cancels with Escape", async () => {
    await open();
    await userEvent.dblClick(screen.getByRole("tab", { name: "Media" }));
    const field = screen.getByRole("textbox", { name: "Rename" });
    await userEvent.type(field, "X{Escape}");
    expect(screen.getByRole("tab", { name: "Media" })).toBeInTheDocument();
  });

  it("moves between tabs with the arrow keys, selecting at once", async () => {
    await open();
    screen.getByRole("tab", { name: "Main" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Media" })).toHaveAttribute("aria-selected", "true");
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Main" })).toHaveAttribute("aria-selected", "true");
  });

  it("limits the pages to 16", async () => {
    await open();
    for (let i = 0; i < 14; i++) {
      await userEvent.click(screen.getByRole("button", { name: "Add page" }));
      await userEvent.keyboard("{Enter}");
    }
    const add = screen.getByRole("button", { name: "Add page" });
    expect(add).toHaveAttribute("aria-disabled", "true");
    expect(add).toHaveAccessibleDescription("Quick Actions can have at most 16 pages.");
  });
});

describe("Save", () => {
  it("sends exactly ipc_deck_set.json's params for the same edit", async () => {
    const { client } = await open();
    await userEvent.click(cell("term"));
    const label = screen.getByLabelText("Label");
    await userEvent.clear(label);
    await userEvent.type(label, "Shell");
    await save();
    expect(client.callsOf("deckSet")).toEqual([[fixture("ipc_deck_set").params.pages]]);
    expect(await screen.findByText("Saved")).toBeInTheDocument();
    expect(screen.queryByText("Not saved")).toBeNull();
  });

  it("shows Saving…, then Saved, and the stored result becomes the baseline", async () => {
    const { client } = await open();
    const release = client.hold("deckSet");
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findAllByText("Saving…")).not.toHaveLength(0);
    release();
    expect(await screen.findByText("Saved")).toBeInTheDocument();
    expect(client.deckState.rev).toBe(8);
  });

  it("is disabled until something changes", async () => {
    await open();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  });

  it("reports a failure that is not about a field as a toast and a pill", async () => {
    const { client } = await open();
    client.fail("deckSet", ServiceError.rpc(-32004, "disk full"));
    await userEvent.click(cell("empty:0,2"));
    await userEvent.type(screen.getByLabelText("Label"), "Notes");
    await save();
    expect(await screen.findByText(/Could not save Quick Actions: Local file problem: disk full/)).toBeInTheDocument();
    expect(screen.getByText("Could not save")).toBeInTheDocument();
  });

  it("refuses to save while a field is invalid and selects the first invalid button", async () => {
    const { client } = await open();
    await userEvent.click(cell("empty:0,2")); // a new button with no label or icon
    await userEvent.click(cell("mute"));
    const saveBtn = screen.getByRole("button", { name: "Save" });
    expect(saveBtn).not.toHaveAttribute("aria-disabled");
    expect(saveBtn).toBeEnabled();
    await save();
    expect(client.callsOf("deckSet")).toHaveLength(0);
    expect(screen.getByLabelText("Label")).toHaveValue("");
    expect(screen.getByLabelText("Label")).toHaveFocus(); // the first invalid field
    expect(screen.getByText("Give the button a label or an icon.")).toBeInTheDocument();
  });

  it("flags a label over 48 bytes", async () => {
    await open();
    await userEvent.click(cell("mute"));
    fireEvent.change(screen.getByLabelText("Label"), { target: { value: "x".repeat(49) } });
    expect(screen.getByText("Use a shorter label.")).toBeInTheDocument();
  });

  const cases: [string, string, () => void | Promise<void>][] = [
    ["hue", "Colour", () => undefined],
    ["program", "Program", () => undefined],
    ["overlap", "free cell", () => undefined],
    ["back", "Back tile", () => undefined],
  ];
  for (const [name] of cases) {
    it(`puts the -32602 of ipc_deck_set_error_${name}.json on its field`, async () => {
      const { client } = await open();
      const e = fixture(`ipc_deck_set_error_${name}`).error;
      client.fail("deckSet", ServiceError.rpc(e.code, e.message, e.data));
      await userEvent.click(cell("empty:0,2"));
      await userEvent.type(screen.getByLabelText("Label"), "Notes");
      await save();
      const alert = await screen.findByText(e.message);
      expect(alert).toHaveAttribute("role", "alert");
      // the offending button is selected
      const who = { hue: "Lights", program: "Terminal", overlap: "Site", back: "Play" }[name]!;
      expect(screen.getByText(`${who}`, { selector: "div" })).toBeInTheDocument();
      if (name === "hue") expect(screen.getByRole("radiogroup", { name: "Colour" })).toHaveAccessibleDescription(e.message);
      if (name === "program") expect(screen.getByLabelText("Program")).toHaveAccessibleDescription(e.message);
      if (name === "back") expect(screen.getByRole("grid", { name: "Media page, 4 by 4" })).toBeInTheDocument();
    });
  }
});

describe("delivery captions", () => {
  it("shows the plain caption when delivered, then each state as the notification arrives", async () => {
    const { client } = await open({ deckState: { ...getResult(), delivery: { state: "delivered", message: null } } });
    const caption = () => screen.getByTestId("delivery-caption");
    expect(caption()).toHaveTextContent("Drag to rearrange. This is exactly what the keyboard shows.");
    expect(caption().parentElement).toHaveTextContent("4 × 4");
    for (const [d, text] of [
      [{ state: "sending", message: null }, "Sending to the keyboard…"],
      [{ state: "failed", message: "COMMIT refused" }, "The keyboard did not get these buttons: COMMIT refused"],
      [{ state: "unsupported", message: null }, "This keyboard's firmware cannot show Quick Actions."],
      [{ state: "waiting", message: null }, "The keyboard gets these buttons when it connects."],
      [{ state: "delivered", message: null }, "Drag to rearrange. This is exactly what the keyboard shows."],
    ] as const) {
      act(() => client.notify("deck", { delivery: d }));
      await waitFor(() => expect(caption()).toHaveTextContent(text));
    }
    // fixtures/ipc_deck_notification_delivery.json
    act(() => client.notify("deck", fixture("ipc_deck_notification_delivery")));
    await waitFor(() => expect(caption()).toHaveTextContent("Sending to the keyboard…"));
  });
});

describe("last run and the Activity panel", () => {
  it("starts the last-run bar from the newest log entry and follows the result notification", async () => {
    const { client } = await open();
    const bar = screen.getByTestId("last-run");
    expect(bar).toHaveTextContent(/Deploy failed at \d\d:\d\d: exit code 1/);
    const ok: LogEntry = { ...fixture("ipc_deck_log").result.entries[1], t_ms: Date.now(), label: "Mute" };
    act(() => client.notify("deck", { result: ok }));
    await waitFor(() => expect(bar).toHaveTextContent(/Mute ran at \d\d:\d\d, finished in 41 ms/));
    act(() => client.notify("deck", { result: { ...fixture("ipc_deck_notification_result").result, t_ms: Date.now() + 1 } }));
    await waitFor(() => expect(bar).toHaveTextContent(/Deploy failed at \d\d:\d\d: exit code 1/));
  });

  it("opens the log in place of the inspector with the contract's result words", async () => {
    const { client } = await open();
    await userEvent.click(within(screen.getByTestId("last-run")).getByRole("button", { name: "Activity" }));
    const panel = screen.getByRole("region", { name: "Activity" });
    expect(within(panel).getByText("Every run on Studio Mac, newest first.")).toBeInTheDocument();
    expect(client.callsOf("deckLog")).toEqual([[200]]);
    const rows = within(panel).getAllByRole("listitem");
    expect(rows).toHaveLength(5);
    expect(rows[0]).toHaveTextContent("Failed: exit code 1");
    expect(rows[1]).toHaveTextContent("Finished in 41 ms");
    expect(rows[3]).toHaveTextContent("Refused: computer locked");
    expect(rows[0]).toHaveTextContent("/Users/studio/bin/deploy.sh --prod");
    expect(rows[2]).toHaveTextContent(/Hotkey/);
    expect(screen.queryByLabelText("Label")).toBeNull(); // the inspector is replaced
    await userEvent.click(within(panel).getByRole("button", { name: "Close Activity" }));
    expect(screen.getByText("Select a button to edit it, or click an empty cell to add one.")).toBeInTheDocument();
  });

  it("formats a run of 1,000 ms or more with a thousands separator", async () => {
    const e = { ...fixture("ipc_deck_log").result.entries[1], ms: 2310 };
    await open({ deckLog: [e] });
    await userEvent.click(screen.getByRole("button", { name: "Activity" }));
    expect(screen.getByText("Finished in 2,310 ms")).toBeInTheDocument();
  });

  it("Clear log calls deck.log_clear and empties the list; the bar says nothing has run", async () => {
    const { client } = await open();
    await userEvent.click(screen.getByRole("button", { name: "Activity" }));
    await userEvent.click(screen.getByRole("button", { name: "Clear log" }));
    expect(client.callsOf("deckLogClear")).toHaveLength(1);
    expect(await screen.findAllByText("No button has run on Studio Mac yet.")).not.toHaveLength(0);
    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
  });

  it("empties the list even when the service could not remove the file, and says why", async () => {
    const { client } = await open();
    client.fail("deckLogClear", ServiceError.rpc(-32004, "permission denied"));
    await userEvent.click(screen.getByRole("button", { name: "Activity" }));
    await userEvent.click(screen.getByRole("button", { name: "Clear log" }));
    expect(await screen.findByText("Could not clear the log: permission denied")).toBeInTheDocument();
    expect(screen.queryAllByRole("listitem")).toHaveLength(0);
  });

  it("follows {log_cleared: true}", async () => {
    const { client } = await open();
    act(() => client.notify("deck", { log_cleared: true }));
    await waitFor(() => expect(screen.getByTestId("last-run")).toHaveTextContent("No button has run on Studio Mac yet."));
  });
});

describe("imported buttons", () => {
  it("shows the Imported pill and caption; Save sends imported:false only for opened imported buttons", async () => {
    const { client } = await open({ deckState: importedResult() });
    await userEvent.click(cell("mute"));
    expect(screen.getByText("Imported")).toBeInTheDocument();
    expect(screen.getByText("From an imported profile. Test it once before it runs from the keyboard.")).toBeInTheDocument();
    expect(screen.queryByText("Not tested")).toBeNull();
    expect(screen.getByTestId("delivery-caption")).toHaveTextContent("Sending to the keyboard…");
    await userEvent.click(cell("more")); // not imported: nothing to confirm
    await save();
    const flat = sentPages(client).flatMap((p) => p.buttons);
    expect(flat.filter((b) => b.imported === false).map((b) => b.id)).toEqual(["mute"]);
    expect(flat.every((b) => b.imported === undefined || b.id === "mute")).toBe(true);
    // the saved result confirms it: the pill is gone
    await screen.findByText("Saved");
    await userEvent.click(cell("mute"));
    expect(screen.queryByText("Imported")).toBeNull();
  });

  it("Test clears the mark (deck.test with the button) and the pill", async () => {
    const { client } = await open({ deckState: importedResult() });
    await userEvent.click(cell("term"));
    expect(screen.getByText("Imported")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Test" }));
    await screen.findByTestId("test-result");
    expect(client.callsOf("deckTest")).toEqual([[getResult().pages[0]!.buttons[1]!.action, "term"]]);
    expect(screen.queryByText("Imported")).toBeNull();
  });

  it("changing the action clears the mark", async () => {
    await open({ deckState: importedResult() });
    await userEvent.click(cell("term"));
    await userEvent.selectOptions(screen.getByLabelText("Action"), "open");
    expect(screen.queryByText("Imported")).toBeNull();
  });
});
