import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ServiceError } from "../../service/errors";
import { DEMO_DEVICE_LINK, DEMO_WAITING_LINK } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { Files } from "./Files";
import { describeFilesError, sortEntries } from "./logic";
import type { MockFileNode } from "./mock";
import { expectServiceBody } from "../../lifecycle/testing";

const TREE: Record<string, MockFileNode> = {
  "/zeta": { dir: true, size: 0, mtime: 1_700_000_000 },
  "/alpha": { dir: true, size: 0, mtime: 1_700_000_100 },
  "/alpha/inner.txt": { dir: false, size: 10, mtime: 1_700_000_200 },
  "/alpha/deep": { dir: true, size: 0, mtime: 1_700_000_300 },
  "/empty": { dir: true, size: 0, mtime: 1_700_000_400 },
  "/b.txt": { dir: false, size: 312, mtime: 1_699_000_000 },
  "/a.bin": { dir: false, size: 1_572_864, mtime: 1_701_000_000 },
  "/c.dat": { dir: false, size: 20, mtime: 1_700_500_000 },
};

const dev = (code: number, msg = "x") => ServiceError.rpc(-32001, "device error", { device_code: code, device_error: "e", device_msg: msg });

const setup = (extra = {}) => renderWith(<Files />, { fileTree: TREE, ...extra });

/** Entry names in table order (the row header's text without the icon / "Open folder" label). */
const names = () =>
  within(screen.getByRole("table"))
    .getAllByRole("row")
    .slice(1)
    .map((r) => within(r).getByRole("rowheader").textContent!.replace(/^[^\w.]+/u, "").trim());

beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
afterEach(() => vi.useRealTimers());

describe("Files: states", () => {
  it("shows service-down state", async () => {
    setup({ connected: false });
    await expectServiceBody(screen);
  });

  it("shows no-device state without listing", async () => {
    const { client } = setup({ link: DEMO_WAITING_LINK });
    expect(await screen.findByText("No keyboard found")).toBeInTheDocument();
    expect(client.callsOf("filesList")).toHaveLength(0);
  });

  it("explains missing firmware support", async () => {
    const { client } = setup({ link: { ...DEMO_DEVICE_LINK, device: { ...DEMO_DEVICE_LINK.device!, caps: [] } } });
    expect(await screen.findByText(/does not support file transfer/)).toBeInTheDocument();
    expect(client.callsOf("filesList")).toHaveLength(0);
  });
});

describe("Files: browsing", () => {
  it("lists the root with folders first and readable sizes", async () => {
    setup();
    const table = await screen.findByRole("table");
    expect(within(table).getByText("1.6 MB")).toBeInTheDocument();
    expect(within(table).getByText("312 B")).toBeInTheDocument();
    expect(names()).toEqual(["alpha", "empty", "zeta", "a.bin", "b.txt", "c.dat"]);
  });

  it("opens folders, shows a breadcrumb and navigates back", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder alpha" }));
    expect(await screen.findByText("inner.txt")).toBeInTheDocument();
    expect(client.callsOf("filesList").at(-1)).toEqual(["/alpha", 500]);
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(nav).getByText("alpha")).toHaveAttribute("aria-current", "page");
    await userEvent.click(screen.getByRole("button", { name: "Open folder deep" }));
    await screen.findByText("This folder is empty.");
    await userEvent.click(within(nav).getByRole("button", { name: "alpha" }));
    expect(await screen.findByText("inner.txt")).toBeInTheDocument();
    await userEvent.click(within(nav).getByRole("button", { name: "SD card" }));
    expect(await screen.findByText("b.txt")).toBeInTheDocument();
  });

  it("sorts by name, size and modified; folders stay first", async () => {
    setup();
    await screen.findByRole("table");
    await userEvent.click(screen.getByRole("button", { name: /^Name/ }));
    expect(names()).toEqual(["zeta", "empty", "alpha", "c.dat", "b.txt", "a.bin"]);
    expect(screen.getByRole("columnheader", { name: /Name/ })).toHaveAttribute("aria-sort", "descending");
    await userEvent.click(screen.getByRole("button", { name: /^Size/ }));
    expect(names().slice(3)).toEqual(["c.dat", "b.txt", "a.bin"]);
    await userEvent.click(screen.getByRole("button", { name: /^Size/ }));
    expect(names().slice(3)).toEqual(["a.bin", "b.txt", "c.dat"]);
    await userEvent.click(screen.getByRole("button", { name: /^Modified/ }));
    expect(names()).toEqual(["zeta", "alpha", "empty", "b.txt", "c.dat", "a.bin"]);
  });

  it("sortEntries orders numerically and puts folders first", () => {
    const e = (name: string, dir = false) => ({ name, dir, size: 0 });
    expect(sortEntries([e("f10"), e("f2"), e("z", true)], "name", "asc").map((x) => x.name)).toEqual(["z", "f2", "f10"]);
  });

  it("refreshes the listing", async () => {
    const { client } = setup();
    await screen.findByRole("table");
    client.fileTree.set("/new.txt", { dir: false, size: 1 });
    await userEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("new.txt")).toBeInTheDocument();
  });

  it("says when a listing is truncated", async () => {
    setup({ fileListLimit: 3 });
    expect(await screen.findByText(/Showing the first 3 items/)).toBeInTheDocument();
  });

  it("shows an empty folder", async () => {
    setup({ fileTree: {} });
    expect(await screen.findByText("This folder is empty.")).toBeInTheDocument();
  });
});

describe("Files: new folder", () => {
  it("creates a folder in the current folder and refreshes", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder alpha" }));
    await screen.findByText("inner.txt");
    await userEvent.click(screen.getByRole("button", { name: "New folder" }));
    await userEvent.type(screen.getByLabelText("Folder name"), "music{Enter}");
    expect(client.callsOf("filesMkdir")).toEqual([["/alpha/music"]]);
    expect(await screen.findByRole("button", { name: "Open folder music" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Folder name")).not.toBeInTheDocument();
  });

  it("rejects empty, slashed and duplicate names", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "New folder" }));
    await userEvent.click(screen.getByRole("button", { name: "Create" }));
    expect(screen.getByText("Enter a folder name.")).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("Folder name"), "a/b{Enter}");
    expect(screen.getByText('Use a name without these characters: / \\ * : < > | " ?')).toBeInTheDocument();
    await userEvent.clear(screen.getByLabelText("Folder name"));
    await userEvent.type(screen.getByLabelText("Folder name"), "ALPHA{Enter}");
    expect(screen.getByText("That name is taken.")).toBeInTheDocument();
    expect(client.callsOf("filesMkdir")).toHaveLength(0);
  });

  it("rejects a name that ends with a dot or a space, and one that is too long", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "New folder" }));
    await userEvent.type(screen.getByLabelText("Folder name"), "pics.{Enter}");
    expect(screen.getByText("A name cannot end with a dot or a space.")).toBeInTheDocument();
    await userEvent.clear(screen.getByLabelText("Folder name"));
    await userEvent.type(screen.getByLabelText("Folder name"), "{Enter}");
    await userEvent.click(screen.getByLabelText("Folder name"));
    await userEvent.paste("x".repeat(201));
    await userEvent.keyboard("{Enter}");
    expect(screen.getByText("Use a shorter name.")).toBeInTheDocument();
    expect(client.callsOf("filesMkdir")).toHaveLength(0);
  });

  it("shows a device error from mkdir", async () => {
    const { client } = setup();
    client.fail("filesMkdir", dev(6));
    await userEvent.click(await screen.findByRole("button", { name: "New folder" }));
    await userEvent.type(screen.getByLabelText("Folder name"), "x{Enter}");
    expect(await screen.findByText(/SD card is full/)).toBeInTheDocument();
  });
});

describe("Files: upload", () => {
  it("queues every picked file into the current folder and shows progress, speed and completion", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/one.bin", "/Users/me/two.bin"];
    client.fileLocalSizes["/Users/me/one.bin"] = 4096;
    client.fileLocalSizes["/Users/me/two.bin"] = 2048;
    await userEvent.click(await screen.findByRole("button", { name: "Open folder zeta" }));
    await screen.findByText("This folder is empty.");
    await userEvent.click(screen.getByRole("button", { name: "Upload…" }));
    await vi.waitFor(() => expect(client.callsOf("filesPush")).toHaveLength(2));
    expect(client.callsOf("filesPush")).toEqual([
      ["/Users/me/one.bin", "/zeta/one.bin"],
      ["/Users/me/two.bin", "/zeta/two.bin"],
    ]);
    const items = () => within(screen.getByRole("list", { name: "Transfers" })).getAllByRole("listitem");
    await vi.waitFor(() => expect(items()).toHaveLength(2));
    const first = () => items().find((i) => i.textContent!.includes("one.bin"))!;
    const second = () => items().find((i) => i.textContent!.includes("two.bin"))!;
    expect(within(second()).getByText("Queued")).toBeInTheDocument();

    await act(async () => { client.fileTransferUpdate(1, { state: "running", bytes: 0 }); });
    await act(async () => { vi.advanceTimersByTime(1000); });
    await act(async () => { client.fileTransferUpdate(1, { bytes: 2048 }); });
    const bar = within(first()).getByRole("progressbar");
    expect(bar).toHaveAttribute("value", "2048");
    expect(bar).toHaveAttribute("max", "4096");
    expect(first()).toHaveTextContent("2 KB of 4 KB");
    expect(first()).toHaveTextContent("2 KB/s");

    await act(async () => { client.fileTransferComplete(1); });
    expect(await screen.findByRole("button", { name: "Download one.bin" })).toBeInTheDocument();
    expect(within(first()).getByText("Done")).toBeInTheDocument();
  });

  it("does nothing when the picker is cancelled", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    expect(client.callsOf("filesPickUploads")).toHaveLength(1);
    expect(client.callsOf("filesPush")).toHaveLength(0);
  });

  it("reports a file that could not be queued and still queues the rest", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/bad", "/Users/me/ok"];
    client.fail("filesPush", ServiceError.rpc(-32004, "No such file or directory"));
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    expect(await screen.findByText(/Could not queue bad: Problem with the file on this computer/)).toBeInTheDocument();
    await vi.waitFor(() => expect(client.callsOf("filesPush")).toHaveLength(2));
  });

  it("shows a failed transfer with a mapped error", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/big.bin"];
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    await screen.findByRole("list", { name: "Transfers" });
    await act(async () => { client.fileTransferUpdate(1, { state: "failed", error: { code: 6, message: "no space" } }); });
    expect((await screen.findAllByText(/SD card is full/)).length).toBeGreaterThan(0);
    expect(screen.getByText("Failed")).toBeInTheDocument();
  });

  it("shows transfers already known to the service", async () => {
    const client = new (await import("../../service/mockClient")).MockServiceClient({ fileTree: TREE });
    client.fileTransfers.push({ xfer_id: 7, dir: "pull", local: "/tmp/x", remote: "/b.txt", bytes: 100, total: 312, state: "running" });
    renderWith(<Files />, {}, client);
    const list = await screen.findByRole("list", { name: "Transfers" });
    expect(within(list).getByText("b.txt")).toBeInTheDocument();
    expect(list).toHaveTextContent("100 B of 312 B");
  });
});

describe("Files: download, cancel, clear", () => {
  it("downloads a file to the chosen path", async () => {
    const { client } = setup();
    client.filePicked.save = "/Users/me/Downloads/b.txt";
    await userEvent.click(await screen.findByRole("button", { name: "Download b.txt" }));
    expect(client.callsOf("filesPickSavePath")).toEqual([["b.txt"]]);
    await vi.waitFor(() => expect(client.callsOf("filesPull")).toEqual([["/b.txt", "/Users/me/Downloads/b.txt"]]));
    await act(async () => { client.fileTransferComplete(1); });
    expect(await screen.findByText("Downloaded b.txt.")).toBeInTheDocument();
  });

  it("does not offer download for folders and skips a cancelled save dialog", async () => {
    const { client } = setup();
    await screen.findByRole("table");
    expect(screen.queryByRole("button", { name: "Download alpha" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Download b.txt" }));
    expect(client.callsOf("filesPull")).toHaveLength(0);
  });

  it("cancels a running transfer", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/one.bin"];
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    await screen.findByRole("list", { name: "Transfers" });
    await act(async () => { client.fileTransferUpdate(1, { state: "running", bytes: 10 }); });
    await userEvent.click(screen.getByRole("button", { name: "Cancel upload of one.bin" }));
    expect(client.callsOf("filesCancel")).toEqual([[1]]);
    expect(await screen.findByText("Cancelled")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Cancel upload/ })).not.toBeInTheDocument();
  });

  it("clears finished transfers but keeps active ones", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/one.bin", "/Users/me/two.bin"];
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    const list = await screen.findByRole("list", { name: "Transfers" });
    await vi.waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(2));
    expect(screen.getByRole("button", { name: "Clear finished" })).toBeDisabled();
    await act(async () => { client.fileTransferComplete(1); });
    await userEvent.click(screen.getByRole("button", { name: "Clear finished" }));
    const items = within(screen.getByRole("list", { name: "Transfers" })).getAllByRole("listitem");
    expect(items).toHaveLength(1);
    expect(items[0]).toHaveTextContent("two.bin");
  });
});

describe("Files: delete", () => {
  it("confirms by name before deleting a file", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Delete b.txt" }));
    const dlg = screen.getByRole("dialog");
    expect(within(dlg).getByRole("heading")).toHaveTextContent("Delete “b.txt”?");
    expect(client.callsOf("filesDelete")).toHaveLength(0);
    await userEvent.click(within(dlg).getByRole("button", { name: "Delete" }));
    await vi.waitFor(() => expect(client.callsOf("filesDelete")).toEqual([["/b.txt"]]));
    await vi.waitFor(() => expect(screen.queryByText("b.txt")).not.toBeInTheDocument());
  });

  it("cancel deletes nothing", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Delete b.txt" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(client.callsOf("filesDelete")).toHaveLength(0);
  });

  it("deletes an empty folder without recursion", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Delete empty" }));
    const dlg = screen.getByRole("dialog");
    expect(dlg).toHaveTextContent("empty folder");
    expect(dlg).not.toHaveTextContent("also deletes");
    await userEvent.click(within(dlg).getByRole("button", { name: "Delete" }));
    await vi.waitFor(() => expect(client.callsOf("filesDelete")).toEqual([["/empty"]]));
  });

  it("warns for a non-empty folder and deletes recursively", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Delete alpha" }));
    const dlg = screen.getByRole("dialog");
    expect(dlg).toHaveTextContent("is not empty");
    expect(dlg).toHaveTextContent("everything inside it");
    await userEvent.click(within(dlg).getByRole("button", { name: "Delete" }));
    await vi.waitFor(() => expect(client.callsOf("filesDelete")).toEqual([["/alpha", true]]));
    await vi.waitFor(() => expect(screen.queryByRole("button", { name: "Open folder alpha" })).not.toBeInTheDocument());
  });

  it("reports a delete failure", async () => {
    const { client } = setup();
    client.fail("filesDelete", dev(5));
    await userEvent.click(await screen.findByRole("button", { name: "Delete b.txt" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Delete" }));
    expect(await screen.findByText(/Could not delete b.txt: The keyboard denied access/)).toBeInTheDocument();
  });

  it("Escape closes the dialog", async () => {
    setup();
    await userEvent.click(await screen.findByRole("button", { name: "Delete b.txt" }));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});

describe("Files: errors", () => {
  it("not found on a folder offers a way back", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Open folder alpha" }));
    await screen.findByText("inner.txt");
    client.fileTree.delete("/alpha");
    await userEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/"alpha" was not found on the SD card/);
    await userEvent.click(screen.getByRole("button", { name: "Go to the top folder" }));
    expect(await screen.findByText("b.txt")).toBeInTheDocument();
  });

  it("SD card missing at the root", async () => {
    const { client } = setup();
    client.fail("filesList", dev(4));
    expect(await screen.findByRole("alert")).toHaveTextContent(/No SD card was found/);
  });

  it("maps device and local errors to clear messages", () => {
    expect(describeFilesError(dev(4), "x.txt")).toMatch(/"x.txt" was not found/);
    expect(describeFilesError(dev(5))).toMatch(/denied access/);
    expect(describeFilesError(dev(6))).toMatch(/SD card is full/);
    expect(describeFilesError(dev(3))).toMatch(/busy with another transfer/);
    expect(describeFilesError(dev(7, "sd card not mounted"))).toMatch(/No SD card/);
    expect(describeFilesError(ServiceError.rpc(-32004, "Permission denied"))).toBe("Problem with the file on this computer: Permission denied");
    expect(describeFilesError(ServiceError.rpc(-32000, "not linked"))).toMatch(/No keyboard is linked/);
    expect(describeFilesError(ServiceError.rpc(-32006, "lost"))).toMatch(/connection to the keyboard was lost/);
  });

  it("shows busy and retries", async () => {
    const { client } = setup();
    client.fail("filesList", dev(3));
    expect(await screen.findByRole("alert")).toHaveTextContent(/busy with another transfer/);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("b.txt")).toBeInTheDocument();
  });

  it("shows busy when queueing an upload", async () => {
    const { client } = setup();
    client.filePicked.uploads = ["/Users/me/one.bin"];
    client.fail("filesPush", dev(3));
    await userEvent.click(await screen.findByRole("button", { name: "Upload…" }));
    expect(await screen.findByText(/busy with another transfer/)).toBeInTheDocument();
  });
});
