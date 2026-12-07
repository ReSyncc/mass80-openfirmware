// Drift check against the service contract (`docs/contracts/files/ipc.md` + `fixtures/ipc_*.json`):
// the UI's client sends exactly the fixtures' params, and the shapes it consumes (list without
// `mtime`, integer `xfer_id`, `transfers` notifications, failed-transfer / RPC errors) are
// rendered and mapped as the contract says.
import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import cancelParams from "../../../../../docs/contracts/files/fixtures/ipc_files_cancel_params.json";
import deleteParams from "../../../../../docs/contracts/files/fixtures/ipc_files_delete_params.json";
import emptyResult from "../../../../../docs/contracts/files/fixtures/ipc_files_empty_result.json";
import errorDevice from "../../../../../docs/contracts/files/fixtures/ipc_files_error_device.json";
import errorIo from "../../../../../docs/contracts/files/fixtures/ipc_files_error_io.json";
import errorNotLinked from "../../../../../docs/contracts/files/fixtures/ipc_files_error_not_linked.json";
import errorUnsupported from "../../../../../docs/contracts/files/fixtures/ipc_files_error_unsupported.json";
import listParams from "../../../../../docs/contracts/files/fixtures/ipc_files_list_params.json";
import listResult from "../../../../../docs/contracts/files/fixtures/ipc_files_list_result.json";
import listTruncated from "../../../../../docs/contracts/files/fixtures/ipc_files_list_truncated_result.json";
import mkdirParams from "../../../../../docs/contracts/files/fixtures/ipc_files_mkdir_params.json";
import pullParams from "../../../../../docs/contracts/files/fixtures/ipc_files_pull_params.json";
import pullResult from "../../../../../docs/contracts/files/fixtures/ipc_files_pull_result.json";
import pushParams from "../../../../../docs/contracts/files/fixtures/ipc_files_push_params.json";
import pushResult from "../../../../../docs/contracts/files/fixtures/ipc_files_push_result.json";
import statParams from "../../../../../docs/contracts/files/fixtures/ipc_files_stat_params.json";
import statResult from "../../../../../docs/contracts/files/fixtures/ipc_files_stat_result.json";
import transfersResult from "../../../../../docs/contracts/files/fixtures/ipc_files_transfers_result.json";
import tCancelled from "../../../../../docs/contracts/files/fixtures/ipc_transfer_cancelled.json";
import tDone from "../../../../../docs/contracts/files/fixtures/ipc_transfer_done.json";
import tFailed from "../../../../../docs/contracts/files/fixtures/ipc_transfer_failed.json";
import tFailedLocal from "../../../../../docs/contracts/files/fixtures/ipc_transfer_failed_local.json";
import tQueued from "../../../../../docs/contracts/files/fixtures/ipc_transfer_queued.json";
import tRunning from "../../../../../docs/contracts/files/fixtures/ipc_transfer_running.json";
import sequence from "../../../../../docs/contracts/files/fixtures/ipc_transfers_sequence_push.json";
import { ServiceError } from "../../service/errors";
import type { Transport } from "../../service/transport";
import { renderWith } from "../../test/render";
import { filesClient } from "./client";
import { Files } from "./Files";
import { describeFilesError, describeTransferError, formatModified } from "./logic";
import type { FilesListResult, Transfer } from "./types";

beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
afterEach(() => vi.useRealTimers());

/** A transport that records `rpc` calls and answers with `answers[method]`. */
function fakeTransport(answers: Record<string, unknown>) {
  const calls: Array<[string, unknown]> = [];
  const t: Transport = {
    rpc: (async (method: string, params?: unknown) => {
      calls.push([method, params]);
      return answers[method];
    }) as Transport["rpc"],
    command: (async () => undefined) as Transport["command"],
  };
  return { calls, client: filesClient(t) };
}

describe("files contract: requests", () => {
  it("sends the fixtures' params and returns the fixtures' results", async () => {
    const f = fakeTransport({
      "files.list": listResult,
      "files.stat": statResult,
      "files.mkdir": emptyResult,
      "files.delete": emptyResult,
      "files.push": pushResult,
      "files.pull": pullResult,
      "files.cancel": emptyResult,
      "files.transfers": transfersResult,
      "files.clear_finished": emptyResult,
    });
    await f.client.filesList(listParams.path, listParams.limit);
    await f.client.filesStat(statParams.path);
    await f.client.filesMkdir(mkdirParams.path);
    await f.client.filesDelete(deleteParams.path, deleteParams.recursive);
    const push = await f.client.filesPush(pushParams.local, pushParams.remote);
    const pull = await f.client.filesPull(pullParams.remote, pullParams.local);
    await f.client.filesCancel(cancelParams.xfer_id);
    const list = await f.client.filesTransfers();
    await f.client.filesClearFinished();
    expect(f.calls).toEqual([
      ["files.list", listParams],
      ["files.stat", statParams],
      ["files.mkdir", mkdirParams],
      ["files.delete", deleteParams],
      ["files.push", pushParams],
      ["files.pull", pullParams],
      ["files.cancel", cancelParams],
      ["files.transfers", undefined],
      ["files.clear_finished", undefined],
    ]);
    expect(Number.isInteger(push.xfer_id)).toBe(true);
    expect(Number.isInteger(pull.xfer_id)).toBe(true);
    expect(list.transfers.map((t) => t.xfer_id)).toEqual([7, 10, 11]);
  });
});

describe("files contract: list mtime", () => {
  it("renders entries with an mtime as a date and without one as a dash", async () => {
    const res = listResult as FilesListResult;
    expect(res.entries.every((e) => typeof e.mtime === "number")).toBe(true);
    // the first entry as a device without a timestamp for it reports it (mtime absent)
    const tree = Object.fromEntries(
      res.entries.map((e, i) => [`/${e.name}`, { dir: e.dir, size: e.size, ...(i === 0 ? {} : { mtime: e.mtime }) }]),
    );
    renderWith(<Files />, { fileTree: tree });
    const table = await screen.findByRole("table");
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(res.entries.length);
    const cells = (name: string) => {
      const row = rows.find((r) => r.textContent?.includes(name));
      if (!row) throw new Error(`no row for ${name}`);
      return within(row).getAllByRole("cell").map((c) => c.textContent);
    };
    const [undated, dated] = res.entries;
    if (!undated || !dated) throw new Error("the fixture has at least two entries");
    expect(cells(undated.name)).toContain(formatModified(undefined));
    expect(cells(dated.name)).toContain(formatModified(dated.mtime));
    expect(within(table).getByText("cat.png")).toBeInTheDocument();
  });

  it("formats absent, zero and real mtimes", () => {
    expect(formatModified(undefined)).toBe(formatModified(0));
    expect(formatModified((statResult as { mtime: number }).mtime)).not.toBe(formatModified(undefined));
  });

  it("reports a truncated list", async () => {
    const res = listTruncated as FilesListResult;
    expect(res.truncated).toBe(true);
    const tree = Object.fromEntries(res.entries.map((e) => [`/${e.name}`, { dir: e.dir, size: e.size }]));
    renderWith(<Files />, { fileTree: tree, fileListLimit: res.entries.length - 1 });
    expect(await screen.findByText(/more|truncated|first/i)).toBeInTheDocument();
  });
});

describe("files contract: transfers notifications", () => {
  it("applies the push sequence in order and ends in Done", async () => {
    const { client } = renderWith(<Files />, { fileTree: { "/x.txt": { dir: false, size: 1 } } });
    await screen.findByRole("table");
    for (const line of sequence) {
      expect(line.method).toBe("transfers");
      await act(async () => client.notify(line.method, line.params));
    }
    const list = await screen.findByRole("list", { name: "Transfers" });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(1);
    expect(items[0]).toHaveTextContent("cat.png");
    expect(items[0]).toHaveTextContent("Done");
  });

  it("ignores the retired transfer.progress method", async () => {
    const { client } = renderWith(<Files />, { fileTree: { "/x.txt": { dir: false, size: 1 } } });
    await screen.findByRole("table");
    await act(async () => client.notify("transfer.progress", tRunning));
    expect(screen.queryByRole("list", { name: "Transfers" })).not.toBeInTheDocument();
  });

  it("shows every state fixture", async () => {
    const states = [tQueued, tRunning, tDone, tFailed, tFailedLocal, tCancelled] as Transfer[];
    const { client } = renderWith(<Files />, { fileTree: { "/x.txt": { dir: false, size: 1 } } });
    await screen.findByRole("table");
    for (const [i, t] of states.entries()) await act(async () => client.notify("transfers", { ...t, xfer_id: 100 + i }));
    const items = within(await screen.findByRole("list", { name: "Transfers" })).getAllByRole("listitem");
    expect(items).toHaveLength(states.length);
    for (const t of states) expect(Number.isInteger(t.xfer_id)).toBe(true);
  });

  it("Clear finished calls files.clear_finished and keeps active transfers", async () => {
    const { client } = renderWith(<Files />, { fileTree: { "/x.txt": { dir: false, size: 1 } } });
    await screen.findByRole("table");
    await act(async () => client.notify("transfers", { ...tDone, xfer_id: 1 }));
    await act(async () => client.notify("transfers", { ...tRunning, xfer_id: 2 }));
    await userEvent.click(screen.getByRole("button", { name: "Clear finished" }));
    expect(client.callsOf("filesClearFinished")).toHaveLength(1);
    const items = within(screen.getByRole("list", { name: "Transfers" })).getAllByRole("listitem");
    expect(items).toHaveLength(1);
  });
});

describe("files contract: errors", () => {
  const rpc = (e: { code: number; message: string; data?: unknown }) => ServiceError.rpc(e.code, e.message, e.data);

  it("maps the RPC error fixtures", () => {
    expect(describeFilesError(rpc(errorNotLinked))).toMatch(/No keyboard is linked/);
    expect(describeFilesError(rpc(errorIo))).toMatch(/Problem with the file on this computer/);
    expect(describeFilesError(rpc(errorDevice), "x.png")).toMatch(/not found on the SD card/);
    expect(errorDevice.data.device_code).toBe(4);
    expect(describeFilesError(rpc(errorUnsupported))).not.toBe("");
  });

  it("maps a failed Transfer: device code and JSON-RPC code", () => {
    expect(tFailed.error.code).toBeGreaterThan(0);
    expect(describeTransferError(tFailed as Transfer)).toMatch(/verify/);
    expect(tFailedLocal.error.code).toBe(-32004);
    expect(describeTransferError(tFailedLocal as Transfer)).toMatch(/Problem with the file on this computer/);
    expect(describeTransferError({ ...(tFailed as Transfer), error: { code: -32000, message: "no device is linked" } })).toMatch(
      /No keyboard is linked/,
    );
    expect(describeTransferError({ ...(tFailed as Transfer), error: { code: 6, message: "x" } })).toMatch(/SD card is full/);
  });
});
