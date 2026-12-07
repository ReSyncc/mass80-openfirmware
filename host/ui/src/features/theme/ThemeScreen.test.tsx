import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import deleteBuiltin from "../../../../../docs/contracts/theme/fixtures/ipc_theme_delete_builtin_error.json";
import importFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_import.json";
import list from "../../../../../docs/contracts/theme/fixtures/ipc_theme_list.json";
import notification from "../../../../../docs/contracts/theme/fixtures/ipc_theme_notification.json";
import setFx from "../../../../../docs/contracts/theme/fixtures/ipc_theme_set.json";
import setScopeOnly from "../../../../../docs/contracts/theme/fixtures/ipc_theme_set_scope_only.json";
import validateInvalid from "../../../../../docs/contracts/theme/fixtures/ipc_theme_validate_invalid.json";
import { ServiceError } from "../../service/errors";
import { DEMO_WAITING_LINK, MockServiceClient, type MockOptions } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { ProblemList } from "./Problems";
import { ThemeScreen, resetAppearanceView } from "./ThemeScreen";
import type { Active, ThemeInfo } from "./types";
import { expectServiceBody } from "../../lifecycle/testing";

const themes = list.result.themes as unknown as ThemeInfo[];
const graphiteActive = setScopeOnly.result.active as unknown as Active; // graphite, global
const duskActive = (): Active => ({
  id: "dusk",
  scope: "this_computer",
  theme: structuredClone(themes.find((t) => t.id === "dusk")!.theme!),
});

/** Service state of the fixtures: the list and graphite in effect on the shared slot. */
const shared = (extra: MockOptions = {}): MockOptions => ({ themeList: themes, themeActive: graphiteActive, ...extra });
/** The fixtures' own state: dusk in effect in the "this computer" scope, the shared slot holding graphite. */
const own = (extra: MockOptions = {}): MockOptions => ({
  themeList: themes,
  themeActive: duskActive(),
  themeGlobalId: "graphite",
  themeProfile: { name: "Studio Mac" },
  ...extra,
});

const cardNames = () =>
  within(screen.getByRole("group", { name: "Themes" }))
    .getAllByRole("button", { pressed: undefined })
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map((b) => b.getAttribute("aria-label"));

beforeEach(() => resetAppearanceView());

describe("Appearance: themes", () => {
  it("lists the built-ins first (graphite, slate, midnight, ember, paper), then user themes, and marks the active one", async () => {
    renderWith(<ThemeScreen />, shared());
    await screen.findByRole("button", { name: "Graphite, dark theme, in use" });
    expect(cardNames()).toEqual([
      "Graphite, dark theme, in use",
      "Slate, dark theme",
      "Midnight, dark theme",
      "Ember, dark theme",
      "Paper, light theme",
      "Dusk, dark theme",
    ]);
    expect(screen.getByRole("button", { name: "Graphite, dark theme, in use" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Paper, light theme" })).toHaveAttribute("aria-pressed", "false");
  });

  it("shows the five built-in names at once while theme.list is loading", async () => {
    const client = new MockServiceClient(shared());
    const release = client.hold("themeList");
    renderWith(<ThemeScreen />, {}, client);
    const busy = await screen.findByRole("list", { name: "Themes" });
    expect(busy).toHaveAttribute("aria-busy", "true");
    for (const n of ["Graphite", "Slate", "Midnight", "Ember", "Paper"]) expect(within(busy).getByText(n)).toBeInTheDocument();
    release();
    await screen.findByRole("button", { name: "Graphite, dark theme, in use" });
  });

  it("choosing a theme calls theme.set {id} and moves the ring", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(client.callsOf("themeSet")).toEqual([[setFx.params]]);
    expect(await screen.findByRole("button", { name: "Paper, light theme, in use" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Graphite, dark theme" })).toHaveAttribute("aria-pressed", "false");
    expect(await screen.findByText("Saved")).toBeInTheDocument();
  });

  it("does not call theme.set for the theme already in effect", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Graphite, dark theme, in use" }));
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("follows a theme notification (active and themes)", async () => {
    // a service before gaps1 row 7: it reports no slots, so the differing view stays the interim form
    const { client } = renderWith(<ThemeScreen />, shared({ themeNoSlots: true }));
    await screen.findByRole("button", { name: "Graphite, dark theme, in use" });
    act(() => client.notify("theme", { active: { ...notification.active, scope: "global" } }));
    expect(await screen.findByRole("button", { name: "Paper, light theme, in use" })).toBeInTheDocument();
    act(() => client.notify("theme", { themes: themes.filter((t) => t.id !== "dusk") }));
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Dusk/ })).toBeNull());
    // the fixture's own notification (this computer's scope) turns the All computers view into the 'differs' form
    act(() => client.notify("theme", notification));
    expect(await screen.findByText(/uses its own settings/)).toBeInTheDocument();
  });

  it("a failed theme.set toasts the reason, keeps the ring and says it could not save", async () => {
    const client = new MockServiceClient(shared());
    client.fail("themeSet", ServiceError.rpc(-32004, "config.toml is read-only"));
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not apply Paper: config.toml is read-only");
    expect(screen.getByText("Could not save")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
  });

  it("moves between cards with the arrow keys, Home and End; focus does not apply anything", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    const first = await screen.findByRole("button", { name: "Graphite, dark theme, in use" });
    first.focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("button", { name: "Slate, dark theme" })).toHaveFocus();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("button", { name: "Dusk, dark theme" })).toHaveFocus();
    await userEvent.keyboard("{Home}");
    expect(first).toHaveFocus();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("a user theme not among the keyboard's first eight reads 'Not on the keyboard'", async () => {
    const ninth: ThemeInfo = { ...structuredClone(themes.find((t) => t.id === "dusk")!), id: "late", name: "Late", on_keyboard: false };
    renderWith(<ThemeScreen />, shared({ themeList: [...themes, ninth] }));
    const card = await screen.findByRole("button", { name: "Late, dark theme" });
    expect(within(card).getByText("Not on the keyboard")).toBeInTheDocument();
    expect(within(await screen.findByRole("button", { name: "Dusk, dark theme" })).queryByText("Not on the keyboard")).toBeNull();
  });

  it("a stored theme that fails today's rules is 'Needs fixing' and shows its problems instead of applying", async () => {
    const broken: ThemeInfo = {
      id: "broken", name: "Broken", scheme: "dark", builtin: false, on_keyboard: false, theme: null,
      errors: validateInvalid.result.errors,
    };
    const { client } = renderWith(<ThemeScreen />, shared({ themeList: [...themes, broken] }));
    const card = await screen.findByRole("button", { name: "Broken, dark theme, needs fixing" });
    expect(within(card).getByText("Needs fixing")).toBeInTheDocument();
    await userEvent.click(card);
    const dialog = await screen.findByRole("dialog", { name: "“Broken” needs fixing" });
    for (const p of validateInvalid.result.errors) expect(within(dialog).getByText(p.message)).toBeInTheDocument();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });
});

describe("Appearance: the shared slot while this computer uses its own (gaps1 row 7)", () => {
  it("reads the slots and rings the shared slot's theme in the All computers view, under 'differs'", async () => {
    const { client } = renderWith(<ThemeScreen />, own());
    expect(await screen.findByText("Studio Mac differs")).toBeInTheDocument();
    expect(screen.queryByText(/uses its own settings/)).toBeNull();
    expect(await screen.findByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument(); // slots.global
    expect(screen.getByRole("button", { name: "Dusk, dark theme" })).toHaveAttribute("aria-pressed", "false"); // this computer's
    expect(screen.getByRole("button", { name: "Show" })).toBeInTheDocument();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("sets the shared slot with theme.set {id, slot: global} and moves the ring; the scope is not switched", async () => {
    const { client } = renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(client.callsOf("themeSet")).toEqual([[{ id: "paper", slot: "global" }]]);
    expect(await screen.findByRole("button", { name: "Paper, light theme, in use" })).toHaveAttribute("aria-pressed", "true");
    expect(await screen.findByText("Saved")).toBeInTheDocument();
    expect(client.themeState.scope).toBe("this_computer");
    expect(client.themeState.slots.this_computer).toBe("dusk");
    expect(screen.getByText("Studio Mac differs")).toBeInTheDocument();
  });

  it("does not call theme.set for the shared slot's own theme", async () => {
    const { client } = renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Graphite, dark theme, in use" }));
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("the Studio Mac only view still rings this computer's theme", async () => {
    renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Show" }));
    expect(await screen.findByRole("button", { name: "Dusk, dark theme, in use" })).toBeInTheDocument();
  });

  it("a failed write to the shared slot toasts and keeps the ring", async () => {
    const client = new MockServiceClient(own());
    client.fail("themeSet", ServiceError.rpc(-32004, "config.toml is read-only"));
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not apply Paper: config.toml is read-only");
    expect(screen.getByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
    expect(screen.getByText("Could not save")).toBeInTheDocument();
  });

  it("while this computer uses the shared slot nothing is sent with slot", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(client.callsOf("themeSet")).toEqual([[setFx.params]]);
  });
});

describe("Appearance: the shared slot while this computer's own was never set (host/docs/ipc/theme.md)", () => {
  const never = () => ({ themeList: themes, themeActive: { ...graphiteActive, scope: "this_computer" as const }, themeOwnNeverSet: true, themeProfile: { name: "Studio Mac" } });

  it("the mock reports this computer's slot as null while never set, with the shared theme in effect", async () => {
    const client = new MockServiceClient(never());
    const got = await client.themeGet();
    expect(got.slots).toEqual({ global: "graphite", this_computer: null });
    expect(got.active).toMatchObject({ id: "graphite", scope: "this_computer" });
  });

  it("after a shared-slot edit the service reports the stored copy, and the theme in effect stays", async () => {
    const client = new MockServiceClient(never());
    const r = await client.themeSet({ id: "paper", slot: "global" });
    expect(r.active).toMatchObject({ id: "graphite", scope: "this_computer" });
    expect((await client.themeGet()).slots).toEqual({ global: "paper", this_computer: "graphite" });
  });

  it("the page keeps the theme in effect: the shared ring moves, this computer's view still rings the copy", async () => {
    const { client } = renderWith(<ThemeScreen />, never());
    await userEvent.click(await screen.findByRole("button", { name: "Paper, light theme" }));
    expect(client.callsOf("themeSet")).toEqual([[{ id: "paper", slot: "global" }]]);
    expect(await screen.findByRole("button", { name: "Paper, light theme, in use" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(await screen.findByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
    expect(client.themeState.slots.this_computer).toBe("graphite");
  });
});

describe("Appearance: scope", () => {
  it("names this computer from themeProfileName(), and 'This computer only' when there is no name", async () => {
    const named = renderWith(<ThemeScreen />, shared({ themeProfile: { name: "Studio Mac" } }));
    await userEvent.click(await screen.findByRole("button", { name: "View: All computers" }));
    expect(screen.getByRole("menuitemradio", { name: /Studio Mac only/ })).toBeInTheDocument();
    named.unmount();

    renderWith(<ThemeScreen />, shared({ themeProfile: {} })); // profile.get answers {} until profiles merges
    await userEvent.click(await screen.findByRole("button", { name: "View: All computers" }));
    expect(screen.getByRole("menuitemradio", { name: /This computer only/ })).toBeInTheDocument();
  });

  it("opens on All computers with the shared theme editable; choosing a view applies nothing", async () => {
    const { client } = renderWith(<ThemeScreen />, shared({ themeProfile: { name: "Studio Mac" } }));
    const pill = await screen.findByRole("button", { name: "View: All computers" });
    expect(pill).toHaveAttribute("aria-haspopup", "menu");
    await userEvent.click(pill);
    expect(screen.getByRole("menuitemradio", { name: /All computers/ })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(screen.getByRole("menuitemradio", { name: /Studio Mac only/ }));
    expect(await screen.findByRole("button", { name: "View: Studio Mac only" })).toBeInTheDocument();
    // The Wallpaper panel (imaging) carries the same note; this checks the Theme panel's.
    expect(within(screen.getByRole("region", { name: "Theme" })).getByText("Same as all computers")).toBeInTheDocument();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("the first edit in the 'Studio Mac only' view gives this computer its own theme (theme.set {id, scope})", async () => {
    const { client } = renderWith(<ThemeScreen />, shared({ themeProfile: { name: "Studio Mac" } }));
    await userEvent.click(await screen.findByRole("button", { name: "View: All computers" }));
    await userEvent.click(screen.getByRole("menuitemradio", { name: /Studio Mac only/ }));
    await userEvent.click(screen.getByRole("button", { name: "Paper, light theme" }));
    expect(client.callsOf("themeSet")).toEqual([[{ ...setFx.params, scope: "this_computer" }]]);
    expect(await screen.findByText("Overrides all computers")).toBeInTheDocument();
  });

  it("with a service that reports no slots, All computers shows 'differs' and the interim line; Show switches the view", async () => {
    const { client } = renderWith(<ThemeScreen />, own({ themeNoSlots: true }));
    expect(await screen.findByText("Studio Mac differs")).toBeInTheDocument();
    expect(screen.getByText("Studio Mac uses its own settings, so the shared ones are not shown here.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Graphite/ })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(await screen.findByRole("button", { name: "View: Studio Mac only" })).toBeInTheDocument();
    expect(screen.getByText("Overrides all computers")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Dusk, dark theme, in use" })).toBeInTheDocument();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("'Use all computers' calls theme.set {scope: global} and the page then reads 'Same as all computers'", async () => {
    const { client } = renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Show" }));
    await userEvent.click(screen.getByRole("button", { name: "Use all computers" }));
    expect(client.callsOf("themeSet")).toEqual([[setScopeOnly.params]]);
    expect(await within(screen.getByRole("region", { name: "Theme" })).findByText("Same as all computers")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
  });

  it("remembers the view while the app runs", async () => {
    const first = renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Show" }));
    first.unmount();
    renderWith(<ThemeScreen />, own());
    expect(await screen.findByRole("button", { name: "View: Studio Mac only" })).toBeInTheDocument();
  });
});

describe("Appearance: export, delete, import", () => {
  it("offers Export on built-ins and Delete only on user themes", async () => {
    renderWith(<ThemeScreen />, shared());
    await screen.findByRole("button", { name: "Export Graphite" });
    for (const n of ["Graphite", "Slate", "Midnight", "Ember", "Paper"]) {
      expect(screen.getByRole("button", { name: `Export ${n}` })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: `Delete ${n}` })).toBeNull();
    }
    expect(screen.getByRole("button", { name: "Export Dusk" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete Dusk" })).toBeInTheDocument();
  });

  it("exports into the chosen folder as <id>.json", async () => {
    const client = new MockServiceClient(shared());
    client.picked.folder = "/Users/me/Themes";
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Export Slate" }));
    await waitFor(() => expect(client.callsOf("themeExport")).toEqual([["slate", "/Users/me/Themes/slate.json"]]));
    expect(await screen.findByText("Exported Slate")).toBeInTheDocument();
  });

  it("does not export when the folder chooser is cancelled", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Export Slate" }));
    expect(client.callsOf("themeExport")).toHaveLength(0);
  });

  it("deletes a user theme after confirmation (theme.delete) and the active theme falls back to graphite", async () => {
    const { client } = renderWith(<ThemeScreen />, own());
    await userEvent.click(await screen.findByRole("button", { name: "Show" }));
    await userEvent.click(screen.getByRole("button", { name: "Delete Dusk" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete “Dusk”?" });
    expect(client.callsOf("themeDelete")).toHaveLength(0);
    await userEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(client.callsOf("themeDelete")).toEqual([["dusk"]]));
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Dusk/ })).toBeNull());
    expect(await screen.findByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
  });

  it("cancelling the delete confirmation deletes nothing", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Delete Dusk" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(client.callsOf("themeDelete")).toHaveLength(0);
  });

  it("shows the service's reason when a delete is refused (built-in fixture error)", async () => {
    const client = new MockServiceClient(shared());
    const e = deleteBuiltin.error;
    client.fail("themeDelete", ServiceError.rpc(e.code, e.message, e.data));
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Delete Dusk" }));
    await userEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Delete" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(`Could not delete Dusk: ${e.message}`);
  });

  it("imports a file: the card appears after the last user theme and is not applied", async () => {
    const client = new MockServiceClient(shared());
    client.picked.file = "/home/me/themes/tide.json";
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    expect(await screen.findByText("Imported tide")).toBeInTheDocument();
    expect(client.callsOf("themeImport")).toEqual([["/home/me/themes/tide.json"]]);
    expect(cardNames().slice(-2)).toEqual(["Dusk, dark theme", "tide, dark theme"]);
    expect(screen.getByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
    expect(client.callsOf("themeSet")).toHaveLength(0);
  });

  it("does nothing when the file chooser is cancelled", async () => {
    const { client } = renderWith(<ThemeScreen />, shared());
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    expect(client.callsOf("themeImport")).toHaveLength(0);
  });

  it("a rejected import opens the Problems dialog with every problem's message and keys", async () => {
    const client = new MockServiceClient(shared());
    client.picked.file = "/home/me/themes/my-graphite.json";
    client.fail("themeImport", ServiceError.rpc(-32602, "theme failed validation", { key: "path", errors: validateInvalid.result.errors }));
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    const dialog = await screen.findByRole("dialog", { name: "Cannot import “my-graphite.json”" });
    expect(within(dialog).getByText("3 problems")).toBeInTheDocument();
    for (const p of validateInvalid.result.errors) {
      expect(within(dialog).getByText(p.message)).toBeInTheDocument();
      expect(within(dialog).getAllByText(`Colours: ${p.keys.join(", ")}`).length).toBeGreaterThan(0);
    }
    await userEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("an id already stored asks to replace, then imports with replace: true", async () => {
    const client = new MockServiceClient(shared());
    client.picked.file = importFx.params.path;
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    const dialog = await screen.findByRole("dialog", { name: "Replace “dusk”?" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Replace" }));
    await waitFor(() => expect(client.callsOf("themeImport")).toHaveLength(2));
    expect(client.callsOf("themeImport")).toEqual([[importFx.params.path], [importFx.params.path, true]]);
    expect(await screen.findByText("Imported dusk")).toBeInTheDocument();
  });

  it("a built-in id cannot be replaced: the second refusal is shown as a problem", async () => {
    const client = new MockServiceClient(shared());
    client.picked.file = "/home/me/graphite.json";
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    await userEvent.click(within(await screen.findByRole("dialog", { name: "Replace “graphite”?" })).getByRole("button", { name: "Replace" }));
    const dialog = await screen.findByRole("dialog", { name: "Cannot import “graphite.json”" });
    expect(within(dialog).getByText('theme "graphite" already exists')).toBeInTheDocument();
  });

  it("an unreadable file toasts 'Could not read'", async () => {
    const client = new MockServiceClient(shared());
    client.picked.file = "/home/me/gone.json";
    client.fail("themeImport", ServiceError.rpc(-32004, "No such file"));
    renderWith(<ThemeScreen />, {}, client);
    await userEvent.click(await screen.findByRole("button", { name: "Import theme" }));
    expect(await screen.findByText("Could not read “gone.json”")).toBeInTheDocument();
  });
});

describe("Appearance: service states", () => {
  it("service down: the service-down state, no scope control", async () => {
    renderWith(<ThemeScreen />, shared({ connected: false }));
    await expectServiceBody(screen);
    expect(screen.queryByRole("button", { name: /^View:/ })).toBeNull();
  });

  it("works without a keyboard and says it gets the theme on connecting", async () => {
    renderWith(<ThemeScreen />, shared({ link: DEMO_WAITING_LINK }));
    expect(await screen.findByRole("button", { name: "Paper, light theme" })).toBeInTheDocument();
    expect(screen.getByText("The keyboard is not connected. It gets the theme when it connects.")).toBeInTheDocument();
  });

  it("reports a failed load and retries", async () => {
    const client = new MockServiceClient(shared());
    client.fail("themeList", ServiceError.rpc(-32002, "timeout"));
    renderWith(<ThemeScreen />, {}, client);
    expect(await screen.findByRole("alert")).toHaveTextContent(/did not answer in time/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("button", { name: "Graphite, dark theme, in use" })).toBeInTheDocument();
  });
});

describe("ProblemList", () => {
  it("shows every problem's message and keys from ipc_theme_validate_invalid.json", () => {
    const { errors } = validateInvalid.result;
    renderWith(<ProblemList problems={errors} />);
    expect(screen.getByText("3 problems")).toBeInTheDocument();
    for (const p of errors) {
      expect(screen.getByText(p.message)).toBeInTheDocument();
      expect(screen.getAllByText(`Colours: ${p.keys.join(", ")}`).length).toBeGreaterThan(0);
    }
  });

  it("a structural problem without keys shows only its message", () => {
    renderWith(<ProblemList problems={[{ rule: "source", keys: [], message: "not valid JSON" }]} />);
    expect(screen.getByText("1 problem")).toBeInTheDocument();
    expect(screen.getByText("not valid JSON")).toBeInTheDocument();
    expect(screen.queryByText(/Colours:/)).toBeNull();
  });
});
