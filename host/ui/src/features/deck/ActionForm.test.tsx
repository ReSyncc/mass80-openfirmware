import { act, fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { MockLifecycleClient } from "../../lifecycle/mockLifecycle";
import { lifecycleIn } from "../../lifecycle/states";
import { MockServiceClient } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { ActionEditor, TrustNote } from "./ActionForm";
import { KeyCaps, keyName } from "./KeyCaps";
import { defaultAction } from "./model";
import { actionTypes } from "./testing";
import type { Action } from "./types";

const types = actionTypes();
const pages = [{ id: "main", name: "Main" }, { id: "media", name: "Media" }];

/** An editor that keeps its action and prints it, so a test can read what the form produced. */
function Harness({ start }: { start: Action | null }) {
  const [a, setA] = useState<Action | null>(start);
  return (
    <>
      <ActionEditor action={a} types={types} pages={pages} errors={[]} onChange={setA} />
      <pre data-testid="json">{JSON.stringify(a)}</pre>
      <TrustNote action={a} types={types} computer="Studio Mac" />
    </>
  );
}
const out = () => JSON.parse(screen.getByTestId("json").textContent!) as Action | null;

function show(start: Action | null, client = new MockServiceClient()) {
  renderWith(<Harness start={start} />, {}, client);
  return client;
}

describe("each built-in form round-trips its params", () => {
  it("command: program, arguments, working folder and environment", async () => {
    const client = show(null);
    client.picked.file = "/usr/bin/open";
    client.picked.folder = "/Users/studio/site";
    await userEvent.selectOptions(screen.getByLabelText("Action"), "command");
    expect(out()).toEqual({ type: "command", params: { program: "" } });
    await userEvent.click(screen.getAllByRole("button", { name: "Choose…" })[0]!); // the program's
    expect(out()!.params.program).toBe("/usr/bin/open");
    await userEvent.click(screen.getByRole("button", { name: "Add argument" }));
    await userEvent.type(screen.getByLabelText("Argument 1"), "-a");
    await userEvent.click(screen.getByRole("button", { name: "Add argument" }));
    await userEvent.type(screen.getByLabelText("Argument 2"), "Terminal");
    await userEvent.click(screen.getAllByRole("button", { name: "Choose…" })[1]!);
    expect(out()).toEqual({ type: "command", params: { program: "/usr/bin/open", args: ["-a", "Terminal"], cwd: "/Users/studio/site" } });
    await userEvent.click(screen.getByRole("button", { name: "Add variable" }));
    await userEvent.type(screen.getByLabelText("Environment 1"), "MODE=prod");
    expect(out()!.params.env).toEqual({ MODE: "prod" });
    expect(screen.getByTestId("command-line")).toHaveTextContent("/usr/bin/open -a Terminal");
    await userEvent.click(screen.getByRole("button", { name: "Remove argument 1" }));
    expect(out()!.params.args).toEqual(["Terminal"]);
    await userEvent.click(screen.getByRole("button", { name: "Remove argument 1" }));
    expect(out()!.params).not.toHaveProperty("args");
    await userEvent.click(screen.getByRole("button", { name: "Remove variable 1" }));
    expect(out()!.params).not.toHaveProperty("env");
  });

  it("open: target with Choose file and Choose app", async () => {
    const client = show(defaultAction("open", types));
    await userEvent.type(screen.getByLabelText("Target"), "https://studio.example");
    expect(out()).toEqual({ type: "open", params: { target: "https://studio.example" } });
    expect(screen.getByTestId("trust-note")).toHaveTextContent("Opens https://studio.example on Studio Mac, as you.");
    client.picked.file = "/Users/studio/doc.pdf";
    await userEvent.click(screen.getByRole("button", { name: "Choose file" }));
    expect(out()!.params.target).toBe("/Users/studio/doc.pdf");
    client.picked.folder = "/Applications/Notes.app";
    await userEvent.click(screen.getByRole("button", { name: "Choose app" }));
    expect(out()!.params.target).toBe("/Applications/Notes.app");
  });

  for (const [platform, folder] of [["macos", true], ["windows", false], ["linux", false]] as const) {
    it(`Choose app on ${platform} picks ${folder ? "a folder (an app bundle)" : "a program file"}`, async () => {
      const lifecycle = new MockLifecycleClient({ ...lifecycleIn("running"), app: { ...lifecycleIn("running").app, platform } });
      const client = new MockServiceClient();
      client.picked.file = "/usr/bin/tool";
      client.picked.folder = "/Applications/Notes.app";
      renderWith(<Harness start={defaultAction("open", types)} />, {}, client, lifecycle);
      await act(async () => undefined);
      await userEvent.click(screen.getByRole("button", { name: "Choose app" }));
      expect(client.calls.map((c) => c.method).filter((m) => m.startsWith("pick"))).toEqual([folder ? "pickFolder" : "pickFile"]);
      expect(out()!.params.target).toBe(folder ? "/Applications/Notes.app" : "/usr/bin/tool");
      // macOS starts the picker in /Applications; Windows and Linux leave it to the system
      expect(client.callsOf("pickFolder")).toEqual(folder ? [["/Applications"]] : []);
    });
  }

  it("text: a multi-line field that grows from 3 to 8 lines", async () => {
    show(defaultAction("text", types));
    const f = screen.getByLabelText("Text");
    expect(f).toHaveAttribute("rows", "3");
    fireEvent.change(f, { target: { value: "Best,\nSam" } });
    expect(out()).toEqual({ type: "text", params: { text: "Best,\nSam" } });
    fireEvent.change(f, { target: { value: "1\n2\n3\n4\n5\n6\n7\n8\n9\n10" } });
    expect(f).toHaveAttribute("rows", "8");
    expect(screen.getByTestId("trust-note")).toHaveTextContent("Types this text on Studio Mac, as you.");
  });

  it("page: a select of this computer's pages", async () => {
    show(defaultAction("page", types));
    await userEvent.selectOptions(screen.getByLabelText("Page"), "media");
    expect(out()).toEqual({ type: "page", params: { page: "media" } });
  });

  it("multi: numbered steps with their own selects, reordering, removal and a delay", async () => {
    show(defaultAction("multi", types));
    await userEvent.click(screen.getByRole("button", { name: "Add step" }));
    await userEvent.click(screen.getByRole("button", { name: "Add step" }));
    const steps = within(screen.getByRole("group", { name: "Steps" })).getAllByRole("listitem");
    expect(steps).toHaveLength(2);
    await userEvent.type(within(steps[0]!).getByLabelText("Program"), "/bin/one");
    await userEvent.selectOptions(within(steps[1]!).getByLabelText(/Action/), "open");
    await userEvent.type(within(steps[1]!).getByLabelText("Target"), "/tmp/two");
    // a step cannot hold another multi
    expect(within(within(steps[0]!).getByLabelText(/Action/)).queryByRole("option", { name: "Several steps" })).toBeNull();
    fireEvent.change(screen.getByLabelText(/Delay between steps/), { target: { value: "500" } });
    expect(out()).toEqual({
      type: "multi",
      params: { steps: [{ type: "command", params: { program: "/bin/one" } }, { type: "open", params: { target: "/tmp/two" } }], delay_ms: 500 },
    });
    expect(screen.getByTestId("trust-note").querySelectorAll("ol li")).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Move step 1 up" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "Move step 1 down" }));
    expect(out()!.params.steps).toEqual([{ type: "open", params: { target: "/tmp/two" } }, { type: "command", params: { program: "/bin/one" } }]);
    await userEvent.click(screen.getByRole("button", { name: "Remove step 1" }));
    expect(out()!.params.steps).toEqual([{ type: "command", params: { program: "/bin/one" } }]);
  });

  it("choosing 'Choose an action' is gone once an action is set; changing type replaces the params", async () => {
    show(defaultAction("media", types));
    expect(within(screen.getByLabelText("Action")).queryByRole("option", { name: "Choose an action" })).toBeNull();
    await userEvent.selectOptions(screen.getByLabelText("Action"), "text");
    expect(out()).toEqual({ type: "text", params: { text: "" } });
  });
});

describe("the shortcut recorder", () => {
  const press = (box: HTMLElement, key: string, code: string, type: "keyDown" | "keyUp" = "keyDown") => fireEvent[type](box, { key, code });

  it("records on release after a non-modifier key and stores the keys as text", async () => {
    show(defaultAction("hotkey", types));
    expect(screen.getByText("No shortcut")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Record shortcut" }));
    const box = screen.getByRole("textbox", { name: "Shortcut" });
    expect(box).toHaveFocus();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeInTheDocument();
    expect(within(box).getByText("Press a shortcut")).toBeInTheDocument();
    press(box, "Shift", "ShiftLeft");
    press(box, "Meta", "MetaLeft");
    press(box, "m", "KeyM");
    press(box, "Shift", "ShiftLeft", "keyUp");
    press(box, "Meta", "MetaLeft", "keyUp");
    expect(out()!.params.keys).toEqual([]); // not before every key is released
    press(box, "m", "KeyM", "keyUp");
    expect(out()!.params.keys).toEqual(["shift", "meta", "m"]);
    expect(screen.queryByRole("textbox", { name: "Shortcut" })).toBeNull();
    expect(screen.getByRole("button", { name: "Record shortcut" })).toHaveFocus();
  });

  it("ignores modifiers alone", async () => {
    show(defaultAction("hotkey", types));
    await userEvent.click(screen.getByRole("button", { name: "Record shortcut" }));
    const box = screen.getByRole("textbox", { name: "Shortcut" });
    press(box, "Control", "ControlLeft");
    press(box, "Control", "ControlLeft", "keyUp");
    expect(out()!.params.keys).toEqual([]);
    expect(screen.getByRole("textbox", { name: "Shortcut" })).toBeInTheDocument();
  });

  it("Escape alone and Cancel keep the old shortcut", async () => {
    show({ type: "hotkey", params: { keys: ["ctrl", "q"] } });
    await userEvent.click(screen.getByRole("button", { name: "Record shortcut" }));
    press(screen.getByRole("textbox", { name: "Shortcut" }), "Escape", "Escape");
    expect(screen.queryByRole("textbox", { name: "Shortcut" })).toBeNull();
    expect(out()!.params.keys).toEqual(["ctrl", "q"]);
    await userEvent.click(screen.getByRole("button", { name: "Record shortcut" }));
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(out()!.params.keys).toEqual(["ctrl", "q"]);
  });

  it("a click outside cancels", async () => {
    show({ type: "hotkey", params: { keys: ["ctrl", "q"] } });
    await userEvent.click(screen.getByRole("button", { name: "Record shortcut" }));
    await userEvent.click(document.body);
    expect(screen.queryByRole("textbox", { name: "Shortcut" })).toBeNull();
    await act(async () => undefined);
  });

  it("names keys from the physical code, so Option does not change the letter", () => {
    expect(keyName({ key: "µ", code: "KeyM" })).toEqual({ name: "m", modifier: false });
    expect(keyName({ key: "ArrowLeft", code: "ArrowLeft" })).toEqual({ name: "left", modifier: false });
    expect(keyName({ key: "F5", code: "F5" })).toEqual({ name: "f5", modifier: false });
    expect(keyName({ key: "Alt", code: "AltLeft" })).toEqual({ name: "alt", modifier: true });
    expect(keyName({ key: "Escape", code: "Escape" })).toBeNull();
  });
});

describe("key caps", () => {
  it("draw symbols on macOS and words joined by plus signs elsewhere, named in words", () => {
    const { unmount } = renderWith(<KeyCaps keys={["m", "meta", "shift"]} platform="macos" />);
    expect(screen.getByRole("group", { name: "Shift Command M" })).toHaveTextContent("⇧⌘M");
    unmount();
    const w = renderWith(<KeyCaps keys={["m", "meta", "shift"]} platform="windows" />);
    expect(screen.getByRole("group", { name: "Shift Windows M" })).toHaveTextContent("Shift+Win+M");
    w.unmount();
    renderWith(<KeyCaps keys={["m", "meta", "shift"]} platform="linux" />);
    expect(screen.getByRole("group", { name: "Shift Super M" })).toHaveTextContent("Shift+Super+M");
  });
});
