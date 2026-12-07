import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import ipcPlugins from "../../../../../docs/contracts/gaps1/fixtures/ipc_plugins_list.json";
import { ServiceError } from "../../service/errors";
import { DEMO_DEVICE_LINK, DEMO_WAITING_LINK, MockServiceClient } from "../../service/mockClient";
import { renderWith } from "../../test/render";
import { DEMO_PLUGINS } from "./mock";
import { Plugins } from "./Plugins";
import { expectServiceBody } from "../../lifecycle/testing";

const setup = (extra = {}) => renderWith(<Plugins />, { plugins: DEMO_PLUGINS, ...extra });

describe("Plugins", () => {
  it("shows service-down state", async () => {
    setup({ connected: false });
    await expectServiceBody(screen);
  });

  it("shows no-device state", async () => {
    setup({ link: DEMO_WAITING_LINK });
    expect(await screen.findByText("No keyboard found")).toBeInTheDocument();
  });

  it("explains missing firmware support", async () => {
    setup({ link: { ...DEMO_DEVICE_LINK, device: { ...DEMO_DEVICE_LINK.device!, caps: ["stats"] } } });
    expect(await screen.findByText(/does not support plugins/)).toBeInTheDocument();
  });

  it("lists plugins with their state", async () => {
    setup();
    const list = await screen.findByRole("list", { name: "Plugins" });
    const items = within(list).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(within(items[0]!).getByText("Big Clock")).toBeInTheDocument();
    expect(within(items[0]!).getByText("Enabled")).toBeInTheDocument();
    expect(within(items[0]!).getByText("Running")).toBeInTheDocument();
    expect(within(items[1]!).getByText("Disabled")).toBeInTheDocument();
    expect(within(items[1]!).getByText("Host part not running")).toBeInTheDocument();
  });

  describe("the description line (gaps1 row 18)", () => {
    const fx = ipcPlugins.result.plugins as unknown as typeof DEMO_PLUGINS;

    it("shows the manifest's description under the name, and leaves the line out when it is null", async () => {
      setup({ plugins: fx });
      const items = within(await screen.findByRole("list", { name: "Plugins" })).getAllByRole("listitem");
      expect(within(items[0]!).getByText("A large clock with the date, for across the room.")).toBeInTheDocument();
      // the line sits between the name and the id
      const text = items[0]!.textContent ?? "";
      expect(text.indexOf("Big Clock")).toBeLessThan(text.indexOf("A large clock"));
      expect(text.indexOf("A large clock")).toBeLessThan(text.indexOf("dev.example.clock"));
      expect(items[1]!.querySelectorAll("p")).toHaveLength(0);
      expect(within(items[1]!).getByText("Weather")).toBeInTheDocument();
    });

    it("a service before row 18 sends no description member: no line either", async () => {
      const old = DEMO_PLUGINS.map((p) => {
        const copy: Partial<typeof p> = { ...p };
        delete copy.description;
        return copy as typeof p;
      });
      setup({ plugins: old });
      const items = within(await screen.findByRole("list", { name: "Plugins" })).getAllByRole("listitem");
      for (const li of items) expect(li.querySelectorAll("p")).toHaveLength(0);
    });

    it("a long description wraps in the row and keeps the buttons", async () => {
      const long = "word ".repeat(200).trim();
      setup({ plugins: [{ ...fx[0]!, description: long }] });
      const li = within(await screen.findByRole("list", { name: "Plugins" })).getAllByRole("listitem")[0]!;
      expect(within(li).getByText(long)).toBeInTheDocument();
      expect(within(li).getByRole("button", { name: "Disable Big Clock" })).toBeInTheDocument();
    });

    it("no plugin is a blank description", async () => {
      setup({ plugins: [{ ...fx[0]!, description: "" }] });
      const li = within(await screen.findByRole("list", { name: "Plugins" })).getAllByRole("listitem")[0]!;
      expect(li.querySelectorAll("p")).toHaveLength(0);
    });
  });

  it("shows an empty state", async () => {
    setup({ plugins: [] });
    expect(await screen.findByText(/No plugins installed/)).toBeInTheDocument();
  });

  it("shows a load error with retry", async () => {
    const client = new MockServiceClient({ plugins: DEMO_PLUGINS });
    client.fail("pluginsList", ServiceError.rpc(-32002, "timeout"));
    renderWith(<Plugins />, {}, client);
    expect(await screen.findByRole("alert")).toHaveTextContent(/did not answer in time/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByRole("list", { name: "Plugins" })).toBeInTheDocument();
  });

  it("disables an enabled plugin", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Disable Big Clock" }));
    expect(client.callsOf("pluginsDisable")).toEqual([["dev.example.clock"]]);
    expect(await screen.findByRole("button", { name: "Enable Big Clock" })).toBeInTheDocument();
    expect(screen.getByText("Big Clock disabled.")).toBeInTheDocument();
  });

  it("enables a disabled plugin", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Enable Weather" }));
    expect(client.callsOf("pluginsEnable")).toEqual([["dev.example.weather"]]);
    expect(await screen.findByRole("button", { name: "Disable Weather" })).toBeInTheDocument();
  });

  it("reports an enable error and keeps the previous state", async () => {
    const { client } = setup();
    client.fail("pluginsEnable", ServiceError.rpc(-32001, "device error", { device_code: 4, device_error: "not found" }));
    await userEvent.click(await screen.findByRole("button", { name: "Enable Weather" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not enable Weather.*not found/);
    expect(screen.getByRole("button", { name: "Enable Weather" })).toBeEnabled();
  });

  it("asks for confirmation before uninstalling and can be cancelled", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Uninstall Big Clock" }));
    const dlg = screen.getByRole("dialog", { name: "Uninstall Big Clock?" });
    expect(within(dlg).getByRole("button", { name: "Cancel" })).toHaveFocus();
    await userEvent.click(within(dlg).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(client.callsOf("pluginsUninstall")).toHaveLength(0);
  });

  it("Escape cancels the confirmation", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Uninstall Big Clock" }));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(client.callsOf("pluginsUninstall")).toHaveLength(0);
  });

  it("uninstalls after confirmation and refreshes the list", async () => {
    const { client } = setup();
    await userEvent.click(await screen.findByRole("button", { name: "Uninstall Big Clock" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Uninstall" }));
    expect(client.callsOf("pluginsUninstall")).toEqual([["dev.example.clock"]]);
    expect(await screen.findByText("Big Clock uninstalled.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Uninstall Big Clock" })).not.toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("shows an uninstall error and closes the dialog", async () => {
    const { client } = setup();
    client.fail("pluginsUninstall", ServiceError.rpc(-32006, "link lost"));
    await userEvent.click(await screen.findByRole("button", { name: "Uninstall Big Clock" }));
    await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Uninstall" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not uninstall Big Clock.*lost/);
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Uninstall Big Clock" })).toBeInTheDocument();
  });

  it("installs from an absolute folder path", async () => {
    const { client } = setup();
    const install = await screen.findByRole("button", { name: "Install" });
    expect(install).toBeDisabled();
    await userEvent.type(screen.getByLabelText("Plugin folder (absolute path)"), "/Users/me/neat");
    await userEvent.click(screen.getByLabelText("Enable after install"));
    await userEvent.click(install);
    expect(client.callsOf("pluginsInstall")).toEqual([["/Users/me/neat", false]]);
    expect(await screen.findByText(/Installed dev.example.neat 1.0.0/)).toBeInTheDocument();
    expect(await screen.findByText("dev.example.neat", { selector: ".mono" })).toBeInTheDocument();
  });

  it("rejects relative paths client-side", async () => {
    const { client } = setup();
    await userEvent.type(await screen.findByLabelText("Plugin folder (absolute path)"), "relative/dir");
    expect(screen.getByText(/Enter an absolute path/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Install" })).toBeDisabled();
    expect(client.callsOf("pluginsInstall")).toHaveLength(0);
  });

  it("uses the native folder picker", async () => {
    const { client } = setup();
    client.picked.folder = "/Users/me/picked";
    await userEvent.click(await screen.findByRole("button", { name: "Browse…" }));
    expect(screen.getByLabelText("Plugin folder (absolute path)")).toHaveValue("/Users/me/picked");
  });

  it("surfaces an invalid package error", async () => {
    const { client } = setup();
    client.fail("pluginsInstall", ServiceError.rpc(-32005, "manifest.json: missing field `id`"));
    await userEvent.type(await screen.findByLabelText("Plugin folder (absolute path)"), "/bad");
    await userEvent.click(screen.getByRole("button", { name: "Install" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/Invalid plugin package: manifest.json: missing field/);
    expect(screen.getByLabelText("Plugin folder (absolute path)")).toHaveValue("/bad");
  });
});
