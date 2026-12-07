// Rename and move (gaps1 row 24; README "Row 24", design/screens/desktop/files.md).
import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import cases from "../../../../../docs/contracts/gaps1/fixtures/files_rename_cases.json";
import existsError from "../../../../../docs/contracts/gaps1/fixtures/ipc_files_rename_exists_error.json";
import okFx from "../../../../../docs/contracts/gaps1/fixtures/ipc_files_rename.json";
import paramsError from "../../../../../docs/contracts/gaps1/fixtures/ipc_files_rename_params_error.json";
import { ServiceError } from "../../service/errors";
import { DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import { filesClient } from "./client";
import { Files } from "./Files";
import { describeRenameError, validateName } from "./logic";
import type { MockFileNode } from "./mock";

const TREE: Record<string, MockFileNode> = {
  "/pictures": { dir: true, size: 0, mtime: 1_700_000_000 },
  "/pictures/desk.jpg": { dir: false, size: 2048, mtime: 1_700_000_100 },
  "/pictures/Lamp.png": { dir: false, size: 512, mtime: 1_700_000_200 },
  "/wallpapers": { dir: true, size: 0, mtime: 1_700_000_300 },
  "/notes.txt": { dir: false, size: 12, mtime: 1_699_000_000 },
};
const setup = (extra = {}) => renderWith(<Files />, { fileTree: TREE, ...extra });
const names = () =>
  within(screen.getByRole("table"))
    .getAllByRole("row")
    .slice(1)
    .map((r) => within(r).getByRole("rowheader").textContent!.replace(/^[^\w.]+/u, "").trim());
const input = (name: string) => screen.getByLabelText(`New name for ${name}`);

beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
afterEach(() => vi.useRealTimers());

/** A DataTransfer stand-in for jsdom. */
const dt = () => ({ setData: vi.fn(), getData: vi.fn(), effectAllowed: "", dropEffect: "" });
const drag = (from: Element, to: Element) => {
  const data = dt();
  fireEvent.dragStart(from, { dataTransfer: data });
  fireEvent.dragOver(to, { dataTransfer: data });
  fireEvent.drop(to, { dataTransfer: data });
  fireEvent.dragEnd(from, { dataTransfer: data });
};
const row = (name: string) => screen.getByText(name, { selector: "th *, th" }).closest("tr")!;

describe("Files: rename", () => {
  it("renames inline: the row's name becomes a field, Enter sends files.rename, the listing refreshes", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    expect(input("notes.txt")).toHaveValue("notes.txt");
    expect(input("notes.txt")).toHaveFocus();
    await userEvent.clear(input("notes.txt"));
    await userEvent.type(input("notes.txt"), "todo.txt{Enter}");
    expect(client.callsOf("filesRename")).toEqual([["/notes.txt", "/todo.txt"]]);
    expect(await screen.findByText("Renamed notes.txt to todo.txt.")).toBeInTheDocument();
    await vi.waitFor(() => expect(names()).toContain("todo.txt"));
    expect(names()).not.toContain("notes.txt");
    expect(screen.queryByLabelText("New name for notes.txt")).not.toBeInTheDocument();
  });

  it("renames in the folder being shown", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder pictures" }));
    await screen.findByText("desk.jpg");
    await userEvent.click(screen.getByRole("button", { name: "Rename desk.jpg" }));
    await userEvent.clear(input("desk.jpg"));
    await userEvent.type(input("desk.jpg"), "table.jpg{Enter}");
    expect(client.callsOf("filesRename")).toEqual([["/pictures/desk.jpg", "/pictures/table.jpg"]]);
  });

  it("says 'That name is taken.' before sending when the name exists here, case ignored", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder pictures" }));
    await screen.findByText("desk.jpg");
    await userEvent.click(screen.getByRole("button", { name: "Rename desk.jpg" }));
    await userEvent.clear(input("desk.jpg"));
    await userEvent.type(input("desk.jpg"), "LAMP.PNG{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("That name is taken.");
    expect(input("desk.jpg")).toBeInvalid();
    expect(client.callsOf("filesRename")).toHaveLength(0);
    await userEvent.type(input("desk.jpg"), "x"); // typing clears the message
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says it too when the device answers `to: already exists` (a name made since the listing), and keeps the field", async () => {
    const { client } = setup();
    const e = existsError.error;
    client.fail("filesRename", ServiceError.rpc(e.code, e.message, e.data));
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    await userEvent.clear(input("notes.txt"));
    await userEvent.type(input("notes.txt"), "other.txt{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("That name is taken.");
    expect(input("notes.txt")).toHaveValue("other.txt");
    expect(screen.queryByText(/Renamed/)).not.toBeInTheDocument();
  });

  it("a change of case only is allowed", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder pictures" }));
    await screen.findByText("Lamp.png");
    await userEvent.click(screen.getByRole("button", { name: "Rename Lamp.png" }));
    await userEvent.clear(input("Lamp.png"));
    await userEvent.type(input("Lamp.png"), "lamp.png{Enter}");
    expect(client.callsOf("filesRename")).toEqual([["/pictures/Lamp.png", "/pictures/lamp.png"]]);
  });

  it.each([
    ["", "Enter a name."],
    ["a/b", 'Use a name without these characters: / \\ * : < > | " ?'],
    ["what?", 'Use a name without these characters: / \\ * : < > | " ?'],
    ["old.", "A name cannot end with a dot or a space."],
    ["x".repeat(201), "Use a shorter name."],
  ])("refuses %j before sending: %s", async (value, message) => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    await userEvent.clear(input("notes.txt"));
    if (value) {
      await userEvent.click(input("notes.txt"));
      await userEvent.paste(value);
    }
    await userEvent.keyboard("{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent(message);
    expect(client.callsOf("filesRename")).toHaveLength(0);
  });

  it("Escape and an unchanged name cancel without a call", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    await userEvent.type(input("notes.txt"), "x{Escape}");
    expect(screen.queryByLabelText("New name for notes.txt")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Rename notes.txt" }));
    await userEvent.keyboard("{Enter}");
    expect(screen.queryByLabelText("New name for notes.txt")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Rename notes.txt" }));
    fireEvent.blur(input("notes.txt"));
    expect(screen.queryByLabelText("New name for notes.txt")).not.toBeInTheDocument();
    expect(client.callsOf("filesRename")).toHaveLength(0);
  });

  it("shows a refused path, a missing item and an old firmware in words", async () => {
    const { client } = setup();
    const e = paramsError.error;
    client.fail("filesRename", ServiceError.rpc(e.code, e.message, e.data));
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    await userEvent.clear(input("notes.txt"));
    await userEvent.type(input("notes.txt"), "a.txt{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent('Use a name without these characters: / \\ * : < > | " ?');

    client.fail("filesRename", ServiceError.rpc(-32001, "device error", { device_code: 4, device_error: "not found", device_msg: "not found" }));
    await userEvent.type(input("notes.txt"), "{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(/was not found on the SD card/);

    client.fail("filesRename", ServiceError.rpc(-32003, "the keyboard's firmware cannot rename"));
    await userEvent.type(input("notes.txt"), "{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("The keyboard's firmware cannot rename or move files yet.");

    client.fail("filesRename", ServiceError.rpc(-32000, "not linked"));
    await userEvent.type(input("notes.txt"), "{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(/No keyboard is linked/);
  });

  it("is not offered with no keyboard linked (no listing)", async () => {
    setup({ link: DEMO_WAITING_LINK });
    expect(await screen.findByText("No keyboard found")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Rename/ })).not.toBeInTheDocument();
  });

  it("keeps the field disabled while the call runs", async () => {
    const { client } = setup();
    const release = client.hold("filesRename");
    await userEvent.click(await screen.findByRole("button", { name: "Rename notes.txt" }));
    await userEvent.clear(input("notes.txt"));
    await userEvent.type(input("notes.txt"), "todo.txt{Enter}");
    await flush();
    expect(input("notes.txt")).toBeDisabled();
    release();
    await flush();
    expect(await screen.findByText("Renamed notes.txt to todo.txt.")).toBeInTheDocument();
  });
});

describe("Files: move by drag and drop", () => {
  it("drops a row onto a folder row: files.rename into that folder, the item leaves the listing", async () => {
    const { client } = setup();
    await screen.findByRole("button", { name: "Open folder pictures" });
    drag(row("notes.txt"), row("wallpapers"));
    await flush();
    expect(client.callsOf("filesRename")).toEqual([["/notes.txt", "/wallpapers/notes.txt"]]);
    expect(await screen.findByText("Moved notes.txt to /wallpapers.")).toBeInTheDocument();
    await vi.waitFor(() => expect(names()).not.toContain("notes.txt"));
  });

  it("moves a folder too, and a row onto a breadcrumb crumb (a parent and the SD card)", async () => {
    const { client } = setup({ fileTree: { ...TREE, "/pictures/old": { dir: true, size: 0 }, "/pictures/old/a.txt": { dir: false, size: 1 } } });
    await userEvent.click(await screen.findByRole("button", { name: "Open folder pictures" }));
    await screen.findByText("desk.jpg");
    drag(row("old"), row("desk.jpg")); // onto a file row: nothing
    await flush();
    expect(client.callsOf("filesRename")).toHaveLength(0);
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    drag(row("desk.jpg"), within(nav).getByRole("button", { name: "SD card" }));
    await flush();
    expect(client.callsOf("filesRename")).toEqual([["/pictures/desk.jpg", "/desk.jpg"]]);
    expect(await screen.findByText("Moved desk.jpg to the SD card.")).toBeInTheDocument();
    await userEvent.click(within(nav).getByRole("button", { name: "SD card" }));
    await screen.findByText("notes.txt");
    drag(row("pictures"), row("wallpapers"));
    await flush();
    expect(client.callsOf("filesRename").at(-1)).toEqual(["/pictures", "/wallpapers/pictures"]);
  });

  it("does nothing for the same folder, the item's own row or the current crumb", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder pictures" }));
    await screen.findByText("desk.jpg");
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    drag(row("desk.jpg"), within(nav).getByText("pictures")); // the current crumb is no target
    await flush();
    expect(client.callsOf("filesRename")).toHaveLength(0);
  });

  it("a folder is not a target for itself", async () => {
    const { client } = setup();
    await screen.findByRole("button", { name: "Open folder pictures" });
    drag(row("pictures"), row("pictures"));
    await flush();
    expect(client.callsOf("filesRename")).toHaveLength(0);
  });

  it("marks the folder under the pointer as the drop target", async () => {
    setup();
    await screen.findByRole("button", { name: "Open folder pictures" });
    const data = dt();
    fireEvent.dragStart(row("notes.txt"), { dataTransfer: data });
    fireEvent.dragOver(row("wallpapers"), { dataTransfer: data });
    expect(row("wallpapers").className).toMatch(/dropOver/);
    fireEvent.dragLeave(row("wallpapers"), { dataTransfer: data });
    expect(row("wallpapers").className).not.toMatch(/dropOver/);
  });

  it("a name taken in the target folder toasts the reason and leaves everything where it was", async () => {
    const { client } = setup({ fileTree: { ...TREE, "/wallpapers/notes.txt": { dir: false, size: 1 } } });
    await screen.findByRole("button", { name: "Open folder pictures" });
    drag(row("notes.txt"), row("wallpapers"));
    await flush();
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not move notes.txt: something with that name is already in that folder.");
    expect(client.fileTree.has("/notes.txt")).toBe(true);
    expect(names()).toContain("notes.txt");
  });

  it("an old firmware, a lost keyboard and a timeout toast their reasons", async () => {
    const { client } = setup();
    await screen.findByRole("button", { name: "Open folder pictures" });
    client.fail("filesRename", ServiceError.rpc(-32003, "cannot"));
    drag(row("notes.txt"), row("wallpapers"));
    expect(await screen.findByText("Could not move notes.txt: The keyboard's firmware cannot rename or move files yet.")).toBeInTheDocument();
    client.fail("filesRename", ServiceError.rpc(-32000, "not linked"));
    drag(row("notes.txt"), row("wallpapers"));
    expect(await screen.findByText(/Could not move notes.txt: No keyboard is linked/)).toBeInTheDocument();
    client.fail("filesRename", ServiceError.rpc(-32002, "timeout"));
    drag(row("notes.txt"), row("wallpapers"));
    expect(await screen.findByText(/Could not move notes.txt: The keyboard did not answer in time/)).toBeInTheDocument();
  });

  it("a folder cannot move into itself (the device's answer is put in words)", () => {
    expect(describeRenameError(ServiceError.rpc(-32001, "x", { device_code: 2, device_msg: "to: inside from" }), "a")).toBe("A folder cannot move into itself.");
    expect(describeRenameError(ServiceError.rpc(-32001, "x", { device_code: 4, device_msg: "parent directory does not exist" }), "a")).toMatch(/no longer on the SD card/);
  });
});

describe("the service refuses the reserved directory and the root itself", () => {
  it.each([
    ["from", "from: reserved path", "The keyboard manages that name."],
    ["to", "to: reserved path", "The keyboard manages that name."],
    ["from", "from: cannot rename the root", "The SD card itself cannot be renamed or moved."],
    ["to", "to: cannot rename the root", "The SD card itself cannot be renamed or moved."],
  ])("-32602 key %s, %s", (key, message, words) => {
    expect(describeRenameError(ServiceError.rpc(-32602, message, { key }), "a")).toBe(words);
  });

  it("the device's own ERR 5 is no longer put in words of its own, it falls to the general text", () => {
    expect(describeRenameError(ServiceError.rpc(-32001, "x", { device_code: 5, device_msg: "reserved path" }), "a")).toBe("The keyboard denied access to that item.");
  });

  it("a bad character in `to` still reads as the characters message", () => {
    const fx = JSON.parse(JSON.stringify({ code: -32602, message: 'to: path contains a character FAT does not allow ("?")', data: { key: "to" } }));
    expect(describeRenameError(ServiceError.rpc(fx.code, fx.message, fx.data), "a")).toBe('Use a name without these characters: / \\ * : < > | " ?');
  });

  it("the mock answers as the service does, and the page shows the words", () => {
    const m = new MockServiceClient({ fileTree: { "/a": { dir: false, size: 1 } } });
    return Promise.all([
      expect(m.filesRename("/a", "/m80tmp/x")).rejects.toMatchObject({ code: -32602, message: "to: reserved path", data: { key: "to" } }),
      expect(m.filesRename("/", "/b")).rejects.toMatchObject({ code: -32602, message: "from: cannot rename the root", data: { key: "from" } }),
    ]);
  });
});

describe("files.rename on the wire and in the mock", () => {
  it("the client sends the fixture's params", async () => {
    const rpc = vi.fn(async () => ({}));
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    expect(await filesClient(t).filesRename(okFx.params.from, okFx.params.to)).toEqual(okFx.result);
    expect(rpc.mock.calls).toEqual([["files.rename", okFx.params]]);
  });

  // every case of the contract's table (the same table the firmware, the emulator and m80d run)
  it.each(cases.cases)("the mock follows the case table: $name", async (c) => {
    const m = new MockServiceClient({
      fileTree: Object.fromEntries(cases.before.map((p) => [p.replace(/\/$/, ""), { dir: p.endsWith("/"), size: 0 } satisfies MockFileNode]).filter(([p]) => p !== "")),
    });
    const attempt = m.filesRename(c.from, c.to);
    if (c.result === "ok") {
      await expect(attempt).resolves.toEqual({});
      const after = [...m.fileTree.keys()].sort();
      const want = c.after.map((p) => p.replace(/\/$/, "")).filter((p) => p !== "").sort();
      expect(after).toEqual(want);
      return;
    }
    const r = c.result as { code: number; msg?: string; msg_prefix?: string };
    await expect(attempt).rejects.toSatisfy((e: ServiceError) => {
      // The table is the device's; the service refuses the root and the reserved directory itself, with the device's words ("to: reserved path").
      if (e.code === -32602) return (r.msg_prefix !== undefined && e.message.startsWith(r.msg_prefix)) || (r.code === 5 && /^(from|to): /.test(e.message) && e.message.endsWith(`: ${r.msg}`));
      const d = e.data as { device_code: number; device_msg: string };
      return d.device_code === r.code && d.device_msg === r.msg;
    });
  });

  it("validateName: the item being renamed does not clash with itself", () => {
    const entries = [{ name: "Lamp.png", size: 1, dir: false }, { name: "desk.jpg", size: 1, dir: false }];
    expect(validateName("lamp.png", entries, "Lamp.png")).toBeNull();
    expect(validateName("DESK.jpg", entries, "Lamp.png")).toBe("That name is taken.");
  });
});
