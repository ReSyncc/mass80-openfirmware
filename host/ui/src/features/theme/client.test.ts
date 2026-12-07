import { describe, expect, it, vi } from "vitest";
import deleteFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_delete.json";
import exportFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_export.json";
import getFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_get.json";
import importFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_import.json";
import setFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_set.json";
import setScopeOnly from "../../../../../docs/contracts/theme/fixtures/ipc_theme_set_scope_only.json";
import validateOk from "../../../../../docs/contracts/theme/fixtures/ipc_theme_validate_ok.json";
import getSlotFx from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_get_slot.json";
import saveFx from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_save.json";
import saveExists from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_save_exists_error.json";
import saveInvalid from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_save_invalid_error.json";
import saveReplace from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_save_replace.json";
import setSlotFx from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_set_slot.json";
import setSlotError from "../../../../../docs/contracts/gaps1/fixtures/ipc_theme_set_slot_error.json";
import { MockServiceClient } from "../../service/mockClient";
import { ServiceError } from "../../service/errors";
import type { Transport } from "../../service/transport";
import { profileNameOf, themeClient } from "./client";

function transport(answer: unknown = {}) {
  const rpc = vi.fn(async () => answer);
  const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
  return { t, rpc };
}

describe("themeClient sends the fixtures' params through the generic passthrough", () => {
  it("theme.list and theme.get (without and with an id)", async () => {
    const { t, rpc } = transport({ themes: [] });
    await themeClient(t).themeList();
    await themeClient(t).themeGet();
    await themeClient(t).themeGet("paper");
    expect(rpc.mock.calls).toEqual([["theme.list"], ["theme.get"], ["theme.get", { id: "paper" }]]);
    expect(getFx.params).toEqual({});
  });

  it("theme.set {id} and theme.set {scope}", async () => {
    const { t, rpc } = transport();
    await themeClient(t).themeSet(setFx.params as { id: string });
    await themeClient(t).themeSet(setScopeOnly.params as { scope: "global" });
    expect(rpc.mock.calls).toEqual([
      ["theme.set", setFx.params],
      ["theme.set", setScopeOnly.params],
    ]);
  });

  it("theme.import (with and without replace), export, delete and validate", async () => {
    const { t, rpc } = transport();
    const c = themeClient(t);
    await c.themeImport(importFx.params.path, importFx.params.replace);
    await c.themeImport("/a/b.json");
    await c.themeExport(exportFx.params.id, exportFx.params.path);
    await c.themeDelete(deleteFx.params.id);
    await c.themeValidate(validateOk.params.source);
    expect(rpc.mock.calls).toEqual([
      ["theme.import", importFx.params],
      ["theme.import", { path: "/a/b.json" }],
      ["theme.export", exportFx.params],
      ["theme.delete", deleteFx.params],
      ["theme.validate", validateOk.params],
    ]);
  });
});

describe("themeProfileName()", () => {
  it("reads the name from profile.get", async () => {
    const { t, rpc } = transport({ host_id: "ab", name: "Studio Mac", rev: "00" });
    expect(await themeClient(t).themeProfileName()).toBe("Studio Mac");
    expect(rpc.mock.calls).toEqual([["profile.get"]]);
  });

  it("is null while profile.get answers {} (the scaffold), for a blank name and when the call fails", async () => {
    expect(await themeClient(transport({}).t).themeProfileName()).toBeNull();
    expect(await themeClient(transport({ name: "  " }).t).themeProfileName()).toBeNull();
    expect(profileNameOf(null)).toBeNull();
    expect(profileNameOf({ name: 3 })).toBeNull();
    const failing: Transport = {
      rpc: () => Promise.reject(ServiceError.rpc(-32601, "method not found")),
      command: () => Promise.reject(new Error("unused")),
    };
    expect(await themeClient(failing).themeProfileName()).toBeNull();
  });
});

describe("gaps1 rows 7 and 40 on the wire", () => {
  it("theme.get {slot} and theme.set {id, slot}", async () => {
    const { t, rpc } = transport();
    await themeClient(t).themeGetSlot("global");
    await themeClient(t).themeSet(setSlotFx.params as { id: string; slot: "global" });
    expect(rpc.mock.calls).toEqual([
      ["theme.get", getSlotFx.params],
      ["theme.set", setSlotFx.params],
    ]);
  });

  it("theme.save sends the source inline, with replace only when asked", async () => {
    const { t, rpc } = transport({ id: "tide" });
    const c = themeClient(t);
    expect(await c.themeSave(saveFx.params.source)).toEqual({ id: "tide" });
    await c.themeSave(saveReplace.params.source, saveReplace.params.replace);
    await c.themeSave(saveReplace.params.source, false);
    expect(rpc.mock.calls).toEqual([
      ["theme.save", { source: saveFx.params.source }],
      ["theme.save", saveReplace.params],
      ["theme.save", { source: saveReplace.params.source }],
    ]);
    expect("replace" in saveFx.params).toBe(false);
  });
});

describe("the mock answers like the contract", () => {
  it("theme.save stores a user theme, refuses a built-in id, an existing id without replace, an invalid source and a big one", async () => {
    const m = new MockServiceClient();
    expect(await m.themeSave(saveFx.params.source)).toEqual(saveFx.result);
    const listed = (await m.themeList()).themes.find((x) => x.id === "tide");
    expect(listed).toMatchObject({ builtin: false, name: "Tide" });
    await expect(m.themeSave(saveFx.params.source)).rejects.toMatchObject({ code: -32602, data: { key: "id" } });
    expect(await m.themeSave(saveFx.params.source, true)).toEqual({ id: "tide" });
    await expect(m.themeSave({ ...saveExists.params.source, id: "graphite" })).rejects.toMatchObject({ data: { key: "id" } });
    await expect(m.themeSave({ pad: "x".repeat(70_000) })).rejects.toMatchObject({ data: { key: "source" } });
    m.themeValidateResult = { valid: false, errors: saveInvalid.error.data.errors, theme: null };
    await expect(m.themeSave(saveInvalid.params.source)).rejects.toMatchObject({
      code: -32602,
      data: { key: "source", errors: saveInvalid.error.data.errors },
    });
  });

  it("theme.get reports slots, theme.get {slot} reads a slot without switching, theme.set {slot} writes one", async () => {
    const m = new MockServiceClient({ themeActive: { ...(await new MockServiceClient().themeGet()).active, scope: "this_computer" }, themeGlobalId: "paper" });
    expect((await m.themeGet()).slots).toEqual({ global: "paper", this_computer: "graphite" });
    expect((await m.themeGetSlot("global")).id).toBe("paper");
    expect(m.themeState.scope).toBe("this_computer");
    await m.themeSet(setSlotFx.params as { id: string; slot: "global" });
    expect(m.themeState.slots.global).toBe(setSlotFx.params.id);
    expect(m.themeState.scope).toBe("this_computer");
  });

  it("refuses scope with slot, a slot without id, and any slot from a service without slots", async () => {
    const m = new MockServiceClient();
    await expect(m.themeSet(setSlotError.params as { id: string; scope: "global"; slot: "global" })).rejects.toMatchObject({ data: { key: "slot" } });
    // a slot without an id: the faulty param is the id (host/docs/ipc/theme.md "Errors")
    await expect(m.themeSet({ slot: "global" })).rejects.toMatchObject({ code: -32602, data: { key: "id" } });
    await expect(m.themeSet({ slot: "this_computer" })).rejects.toMatchObject({ code: -32602, data: { key: "id" } });
    const old = new MockServiceClient({ themeNoSlots: true });
    expect((await old.themeGet()).slots).toBeUndefined();
    await expect(old.themeGetSlot("global")).rejects.toMatchObject({ data: { key: "slot" } });
    await expect(old.themeSet({ id: "paper", slot: "global" })).rejects.toMatchObject({ data: { key: "slot" } });
  });
});
