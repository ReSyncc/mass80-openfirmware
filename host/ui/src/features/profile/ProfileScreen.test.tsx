// Computers page against the profiles contract (`docs/contracts/profiles/ipc.md`, `fixtures/ipc_profile_*.json`),
// the mock client answering with the fixtures' results and the real client sending the fixtures' params.
import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import exportFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_export.json";
import forgetOwnFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_forget_own_error.json";
import forgetFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_forget.json";
import getUnlinkedFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_get_unlinked.json";
import getFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_get.json";
import importErrorFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_import_error.json";
import importFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_import.json";
import notificationFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_notification.json";
import renameFx from "../../../../../docs/contracts/profiles/fixtures/ipc_profile_rename.json";
import { ServiceError } from "../../service/errors";
import { DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import { profileClient } from "./client";
import { ProfileScreen } from "./ProfileScreen";
import { groupedId, nameProblem, sortProfiles } from "./logic";
import type { Profile } from "./types";
import { expectServiceBody } from "../../lifecycle/testing";

const GET = getFx.result as unknown as Profile;
const UNLINKED = getUnlinkedFx.result as unknown as Profile;
const NOTIFICATION = notificationFx as unknown as Profile;
const OWN = GET.host_id;
const STUDIO = "a0a1a2a3a4a5a6a7a8a9aaabacadaeaf";

const withState = (over: Partial<Profile> = {}): Profile => ({ ...structuredClone(GET), ...over });
const nameBox = () => screen.getByRole("textbox", { name: "Name" });

async function page(opts: Parameters<typeof renderWith>[1] = {}, client?: MockServiceClient) {
  const r = renderWith(<ProfileScreen />, { profileState: withState(), ...opts }, client);
  await screen.findByRole("textbox", { name: "Name" });
  return r;
}

describe("Computers page from ipc_profile_get.json", () => {
  it("shows name, sync, last synced, profile id in groups of four and the connection", async () => {
    await page();
    expect(screen.getByRole("heading", { name: "Computers" })).toBeInTheDocument();
    expect(nameBox()).toHaveValue("Work Mac");
    expect(screen.getByText("The keyboard shows this name in its header.")).toBeInTheDocument();
    expect(screen.getByText("In sync")).toBeInTheDocument();
    expect(screen.getByText("Connected now")).toBeInTheDocument();
    expect(screen.getByText("Last synced")).toBeInTheDocument();
    const id = screen.getByText("0001 0203 0405");
    expect(id).toHaveAttribute("title", OWN);
    expect(groupedId(OWN)).toBe("0001 0203 0405");
  });

  it("hides Last synced while last_sync_ms is null", async () => {
    await page({ profileState: withState({ last_sync_ms: null }) });
    expect(screen.queryByText("Last synced")).not.toBeInTheDocument();
  });

  it("works without a keyboard and says so", async () => {
    await page({ link: DEMO_WAITING_LINK, profileState: UNLINKED });
    expect(screen.getByText("Not connected")).toBeInTheDocument();
    expect(screen.getByText("Updates when connected")).toBeInTheDocument();
  });

  it("shows the service-down state", async () => {
    renderWith(<ProfileScreen />, {}, new MockServiceClient({ connected: false }));
    await expectServiceBody(screen);
  });

  it("reports a load error and retries", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.fail("profileGet", ServiceError.rpc(-32002, "timeout"));
    renderWith(<ProfileScreen />, {}, client);
    expect(await screen.findByRole("alert")).toHaveTextContent(/did not answer in time/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("textbox", { name: "Name" })).toHaveValue("Work Mac");
  });
});

describe("Sync pill", () => {
  it("follows synced, syncing, active_on_device and the link state", async () => {
    // linked, synced, the keyboard shows this profile
    const a = await page();
    expect(screen.getByText("In sync")).toBeInTheDocument();
    // a sync is running (the notification fixture: synced false, syncing true)
    act(() => a.client.notify("profile", NOTIFICATION));
    expect(await screen.findByText("Syncing…")).toBeInTheDocument();
    // synced false, not syncing: not in sync, with the tooltip
    act(() => a.client.notify("profile", { ...NOTIFICATION, syncing: false }));
    const warn = await screen.findByText("Not in sync");
    expect(warn).toHaveAttribute("title", "The keyboard has an older copy. It updates by itself.");
    // synced true but the keyboard shows no profile of ours
    act(() => a.client.notify("profile", { ...GET, active_on_device: { host_id: STUDIO, rev: null, source: "cache" } }));
    expect(await screen.findByText("Not in sync")).toBeInTheDocument();
    act(() => a.client.notify("profile", { ...GET, active_on_device: null }));
    expect(await screen.findByText("Not in sync")).toBeInTheDocument();
  });

  it("shows Updates when connected whatever synced says, when not linked", async () => {
    await page({ link: DEMO_WAITING_LINK, profileState: withState({ synced: true, syncing: true }) });
    expect(screen.getByText("Updates when connected")).toBeInTheDocument();
  });

  it("updates on a profile notification (name, sync)", async () => {
    const { client } = await page();
    act(() => client.notify("profile", { ...GET, name: "Renamed Elsewhere" }));
    await waitFor(() => expect(nameBox()).toHaveValue("Renamed Elsewhere"));
  });
});

describe("Name", () => {
  it("renames on Enter and trims (ipc_profile_rename.json)", async () => {
    const { client } = await page({ profileState: withState({ name: "Other" }) });
    const box = nameBox();
    await userEvent.clear(box);
    await userEvent.type(box, `${renameFx.params.name}{Enter}`);
    await waitFor(() => expect(client.callsOf("profileRename")).toEqual([["Work Mac"]]));
    await waitFor(() => expect(screen.getByText("The keyboard shows this name in its header.")).toBeInTheDocument());
    expect(nameBox()).toHaveValue(renameFx.result.name);
  });

  it("renames on blur, once", async () => {
    const { client } = await page();
    const box = nameBox();
    await userEvent.clear(box);
    await userEvent.type(box, "Studio Mac");
    await userEvent.tab();
    await waitFor(() => expect(client.callsOf("profileRename")).toEqual([["Studio Mac"]]));
    expect(client.callsOf("profileRename")).toHaveLength(1);
  });

  it("shows Saving… while the call runs", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    const release = client.hold("profileRename");
    renderWith(<ProfileScreen />, {}, client);
    const box = await screen.findByRole("textbox", { name: "Name" });
    await userEvent.type(box, "2{Enter}");
    expect(await screen.findByText("Saving…")).toBeInTheDocument();
    release();
    expect(await screen.findByText("The keyboard shows this name in its header.")).toBeInTheDocument();
  });

  it("restores the old name on Escape and sends nothing", async () => {
    const { client } = await page();
    await userEvent.type(nameBox(), "xyz{Escape}");
    expect(nameBox()).toHaveValue("Work Mac");
    expect(client.callsOf("profileRename")).toHaveLength(0);
  });

  it("does not send an unchanged name", async () => {
    const { client } = await page();
    await userEvent.type(nameBox(), "{Enter}");
    expect(client.callsOf("profileRename")).toHaveLength(0);
  });

  it("refuses an empty name before sending", async () => {
    const { client } = await page();
    await waitFor(() => expect(nameBox()).toHaveValue("Work Mac")); // the state fills the box after it first shows
    await userEvent.clear(nameBox());
    await userEvent.tab();
    expect(await screen.findByText("Give this computer a name.")).toBeInTheDocument();
    expect(client.callsOf("profileRename")).toHaveLength(0);
    expect(nameProblem("   ")).toBe("Give this computer a name.");
  });

  it("refuses a name over 48 bytes before sending", async () => {
    const { client } = await page();
    await waitFor(() => expect(nameBox()).toHaveValue("Work Mac"));
    await userEvent.clear(nameBox());
    await userEvent.type(nameBox(), `${"é".repeat(25)}{Enter}`); // 50 bytes
    expect(await screen.findByText("Use a shorter name.")).toBeInTheDocument();
    expect(client.callsOf("profileRename")).toHaveLength(0);
    expect(nameProblem("a".repeat(48))).toBeNull();
    expect(nameProblem("a".repeat(49))).toBe("Use a shorter name.");
  });

  it("shows the service's reason when the rename fails and keeps the field", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.fail("profileRename", ServiceError.rpc(-32004, "config.toml is read-only"));
    renderWith(<ProfileScreen />, {}, client);
    const box = await screen.findByRole("textbox", { name: "Name" });
    await userEvent.type(box, "2{Enter}");
    expect(await screen.findByText(/Could not rename: .*config\.toml is read-only/)).toBeInTheDocument();
    expect(nameBox()).toHaveAttribute("aria-invalid", "true");
  });

  it("sends the name the way the contract says", async () => {
    const rpc = vi.fn(async () => renameFx.result);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    expect(await profileClient(t).profileRename(renameFx.params.name)).toEqual(renameFx.result);
    expect(rpc.mock.calls).toEqual([["profile.rename", renameFx.params]]);
  });
});

describe("On the keyboard", () => {
  const third = { host_id: "c0".repeat(16), name: "Old Desktop", rev: "00".repeat(8), bytes: 2_202_009, last_used: 1794000000 };
  const state = () => {
    const s = withState();
    s.device_profiles = [s.device_profiles[1]!, third, s.device_profiles[0]!]; // own last
    return s;
  };

  it("lists this computer first, then by last_used, newest first", async () => {
    await page({ profileState: state() });
    const items = within(screen.getByRole("list", { name: "Profiles on the keyboard" })).getAllByRole("listitem");
    expect(items.map((li) => li.querySelector("span")?.textContent)).toEqual(["Work Mac", "Studio Mac", "Old Desktop"]);
    expect(within(items[0]!).getByText("In use")).toBeInTheDocument();
    expect(within(items[0]!).getByText(/^This computer · used now · /)).toBeInTheDocument();
    expect(within(items[1]!).getByText(/^Last used .* · 131 B$/)).toBeInTheDocument();
    expect(within(items[0]!).queryByRole("button", { name: /Forget/ })).not.toBeInTheDocument();
    expect(sortProfiles(state().device_profiles, OWN).map((d) => d.name)).toEqual(["Work Mac", "Studio Mac", "Old Desktop"]);
  });

  it("forgets after the confirmation (ipc_profile_forget.json) and the row leaves", async () => {
    const { client } = await page({ profileState: state() });
    await userEvent.click(screen.getByRole("button", { name: "Forget Studio Mac" }));
    const dlg = screen.getByRole("dialog");
    expect(within(dlg).getByRole("heading", { name: "Forget “Studio Mac”?" })).toBeInTheDocument();
    expect(client.callsOf("profileForgetOnDevice")).toHaveLength(0);
    await userEvent.click(within(dlg).getByRole("button", { name: "Forget" }));
    await waitFor(() => expect(client.callsOf("profileForgetOnDevice")).toEqual([[forgetFx.params.host_id]]));
    expect(await screen.findByText("Forgot Studio Mac")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Forget Studio Mac" })).not.toBeInTheDocument());
  });

  it("does nothing when the confirmation is cancelled", async () => {
    const { client } = await page({ profileState: state() });
    await userEvent.click(screen.getByRole("button", { name: "Forget Studio Mac" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(client.callsOf("profileForgetOnDevice")).toHaveLength(0);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows a failure as a toast and keeps the row", async () => {
    const client = new MockServiceClient({ profileState: state() });
    client.fail("profileForgetOnDevice", ServiceError.rpc(-32001, "not cached", { device_code: 4 }));
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Forget Studio Mac" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Forget" }));
    expect(await screen.findByText(/Could not forget Studio Mac/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Forget Studio Mac" })).toBeInTheDocument();
  });

  it("without a keyboard shows the last list with Forget disabled", async () => {
    await page({ link: DEMO_WAITING_LINK, profileState: state() });
    expect(screen.getByText("As the keyboard reported it last.")).toBeInTheDocument();
    const btn = screen.getByRole("button", { name: "Forget Studio Mac" });
    expect(btn).toBeDisabled();
    expect(btn).toHaveAttribute("title", "Connect the keyboard to forget a profile.");
    expect(screen.getByText("Studio Mac")).toBeInTheDocument();
  });

  it("the contract refuses forgetting the own id", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    const err = await client.profileForgetOnDevice(forgetOwnFx.params.host_id).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ServiceError);
    expect((err as ServiceError).data).toEqual(forgetOwnFx.error.data);
  });

  it("sends forget the way the contract says", async () => {
    const rpc = vi.fn(async () => forgetFx.result);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    await profileClient(t).profileForgetOnDevice(forgetFx.params.host_id);
    expect(rpc.mock.calls).toEqual([["profile.forget_on_device", forgetFx.params]]);
  });
});

describe("Export and import", () => {
  it("exports through the save dialog (default name) and toasts the folder", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.save = exportFx.params.path;
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Export profile" }));
    await waitFor(() => expect(client.callsOf("profileExport")).toEqual([[exportFx.params.path]]));
    expect(client.callsOf("profilePickSavePath")).toEqual([["Work Mac.m80profile"]]);
    expect(await screen.findByText("Exported the Work Mac profile to Downloads")).toBeInTheDocument();
  });

  it("sends nothing when the save dialog is cancelled", async () => {
    const { client } = await page();
    await userEvent.click(screen.getByRole("button", { name: "Export profile" }));
    await waitFor(() => expect(client.callsOf("profilePickSavePath")).toHaveLength(1));
    expect(client.callsOf("profileExport")).toHaveLength(0);
  });

  it("shows an export failure", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.save = exportFx.params.path;
    client.fail("profileExport", ServiceError.rpc(-32004, "disk full"));
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Export profile" }));
    expect(await screen.findByText(/Could not export: .*disk full/)).toBeInTheDocument();
  });

  it("confirms the replacement, then imports with replace true (ipc_profile_import.json)", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.file = importFx.params.path;
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import profile" }));
    const dlg = await screen.findByRole("dialog");
    expect(within(dlg).getByRole("heading", { name: "Replace the Work Mac profile?" })).toBeInTheDocument();
    expect(client.callsOf("profileImport")).toHaveLength(0);
    await userEvent.click(within(dlg).getByRole("button", { name: "Replace" }));
    await waitFor(() => expect(client.callsOf("profileImport")).toEqual([[importFx.params.path]]));
    expect(await screen.findByText("Imported the profile from “Work Mac.m80profile”")).toBeInTheDocument();
  });

  it("does not import when the confirmation is cancelled", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.file = importFx.params.path;
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import profile" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(client.callsOf("profileImport")).toHaveLength(0);
  });

  it("says a file that is not a profile is not a MASS80 profile", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.file = "/Users/me/Downloads/notes.txt";
    client.fail("profileImport", ServiceError.rpc(-32602, "not a profile", { key: "path", reason: "not_a_profile" }));
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import profile" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Replace" }));
    expect(await screen.findByText("“notes.txt” is not a MASS80 profile.")).toBeInTheDocument();
  });

  it("lists the parts a provider refused", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    client.profilePicked.file = importFx.params.path;
    client.fail(
      "profileImport",
      ServiceError.rpc(-32602, "part refused", { key: "path", reason: "part", errors: [{ part: "theme", message: "bad colour" }] }),
    );
    renderWith(<ProfileScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import profile" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Replace" }));
    expect(await screen.findByText(/Could not import: theme: bad colour/)).toBeInTheDocument();
  });

  it("sends export and import the way the contract says (replace is always true)", async () => {
    const rpc = vi.fn(async (m: string) => (m === "profile.export" ? exportFx.result : importFx.result));
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    const c = profileClient(t);
    await c.profileExport(exportFx.params.path);
    await c.profileImport(importFx.params.path);
    expect(rpc.mock.calls).toEqual([
      ["profile.export", exportFx.params],
      ["profile.import", importFx.params],
    ]);
    expect(importErrorFx.params.replace).toBe(false); // never sent by the client
  });
});

describe("What is shared", () => {
  it("shows the scope of theme and sleep, and the fixed and unavailable rows", async () => {
    const { client } = await page({
      profileThemeScopeState: "this_computer",
      powerState: { ...new MockServiceClient().powerState, scope: "global" },
    });
    const theme = await screen.findByRole("radiogroup", { name: "Theme applies to" });
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "This computer" })).toBeChecked());
    const sleep = screen.getByRole("radiogroup", { name: "Sleep applies to" });
    await waitFor(() => expect(within(sleep).getByRole("radio", { name: "All computers" })).toBeChecked());
    expect(client.callsOf("powerGet").length).toBeGreaterThan(0);
    for (const name of ["Wallpaper", "Brightness"]) {
      const g = screen.getByRole("radiogroup", { name: `${name} applies to` });
      for (const r of within(g).getAllByRole("radio")) {
        // the shared control keeps a refused segment a tab stop with its reason as a tooltip (aria-disabled, not `disabled`)
        expect(r).toHaveAttribute("aria-disabled", "true");
        expect(r).toHaveAccessibleDescription("Not available yet");
        expect(r).not.toBeChecked();
      }
    }
    expect(screen.getByText("Always per computer")).toBeInTheDocument();
    expect(screen.getByText("Turned on per computer")).toBeInTheDocument();
    expect(screen.getByText(/Choose This computer to give Work Mac its own\./)).toBeInTheDocument();
  });

  it("switches the theme scope with theme.set via profileSetThemeScope", async () => {
    const { client } = await page();
    const theme = await screen.findByRole("radiogroup", { name: "Theme applies to" });
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "All computers" })).toBeChecked());
    await userEvent.click(within(theme).getByRole("radio", { name: "This computer" }));
    await waitFor(() => expect(client.callsOf("profileSetThemeScope")).toEqual([["this_computer"]]));
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "This computer" })).toBeChecked());
  });

  it("switches the sleep scope with power.set_policy {policy: {}, scope}", async () => {
    const { client } = await page();
    const sleep = await screen.findByRole("radiogroup", { name: "Sleep applies to" });
    await waitFor(() => expect(within(sleep).getByRole("radio", { name: "This computer" })).toBeEnabled());
    await userEvent.click(within(sleep).getByRole("radio", { name: "This computer" }));
    await waitFor(() => expect(client.callsOf("powerSetPolicy")).toEqual([[{}, "this_computer"]]));
  });

  it("disables the control while the call runs", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    renderWith(<ProfileScreen />, {}, client);
    const theme = await screen.findByRole("radiogroup", { name: "Theme applies to" });
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "This computer" })).toBeEnabled());
    const release = client.hold("profileSetThemeScope");
    await userEvent.click(within(theme).getByRole("radio", { name: "This computer" }));
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "All computers" })).toBeDisabled());
    release();
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "All computers" })).toBeEnabled());
  });

  it("toasts a failure and the control returns", async () => {
    const client = new MockServiceClient({ profileState: withState() });
    renderWith(<ProfileScreen />, {}, client);
    const theme = await screen.findByRole("radiogroup", { name: "Theme applies to" });
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "This computer" })).toBeEnabled());
    client.fail("profileSetThemeScope", ServiceError.rpc(-32004, "cannot save"));
    await userEvent.click(within(theme).getByRole("radio", { name: "This computer" }));
    expect(await screen.findByText(/Could not change theme: .*cannot save/)).toBeInTheDocument();
    await waitFor(() => expect(within(theme).getByRole("radio", { name: "This computer" })).toBeEnabled());
    expect(within(theme).getByRole("radio", { name: "All computers" })).toBeChecked();
  });

  it("reads and switches theme scope through theme.get / theme.set", async () => {
    const rpc = vi.fn(async () => ({ active: { id: "graphite", scope: "this_computer" } }));
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    const c = profileClient(t);
    expect(await c.profileThemeScope()).toBe("this_computer");
    await c.profileSetThemeScope("global");
    expect(rpc.mock.calls).toEqual([["theme.get"], ["theme.set", { scope: "global" }]]);
  });
});

describe("Loading", () => {
  it("draws the panels and says Loading… after 300 ms", async () => {
    vi.useFakeTimers();
    try {
      const client = new MockServiceClient({ profileState: withState() });
      client.hold("profileGet");
      renderWith(<ProfileScreen />, {}, client);
      await flush(12);
      expect(screen.getByRole("heading", { name: "This computer" })).toBeInTheDocument();
      expect(screen.queryByText("Loading…")).not.toBeInTheDocument();
      await act(async () => {
        vi.advanceTimersByTime(300);
      });
      expect(screen.getAllByText("Loading…").length).toBeGreaterThan(0);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("profile.get passthrough", () => {
  it("calls profile.get through the generic passthrough", async () => {
    const rpc = vi.fn(async () => getFx.result);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    expect(await profileClient(t).profileGet()).toEqual(getFx.result);
    expect(rpc.mock.calls).toEqual([["profile.get"]]);
  });
});
