import { describe, expect, it, vi } from "vitest";
import type { Transport } from "../../service/transport";
import { imagingClient } from "./client";

const transport = () => {
  const rpc = vi.fn(async () => ({}));
  const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
  return { rpc, client: imagingClient(t) };
};

describe("imaging client", () => {
  it("maps each method onto its wire call, params unchanged", async () => {
    const { rpc, client } = transport();
    await client.imagingGet();
    await client.imagingGet("global");
    await client.imagingInspect("/p/a.jpg");
    await client.imagingAdd({ path: "/p/a.jpg", crop: { x: 1, y: 2, size: 3 }, scope: "this_computer" });
    await client.imagingAdd({ starter: "orbit", slot: "global" });
    await client.imagingRemove({ id: "contour", slot: "global" });
    await client.imagingSet({ wallpapers: ["a", "b"], rotate_s: 600 });
    await client.imagingSet({ scope: "global" });
    await client.imagingImage("contour");
    await client.imagingImage("contour", 128);
    expect(rpc.mock.calls).toEqual([
      ["imaging.get"],
      ["imaging.get", { slot: "global" }],
      ["imaging.inspect", { path: "/p/a.jpg" }],
      ["imaging.add", { path: "/p/a.jpg", crop: { x: 1, y: 2, size: 3 }, scope: "this_computer" }],
      ["imaging.add", { starter: "orbit", slot: "global" }],
      ["imaging.remove", { id: "contour", slot: "global" }],
      ["imaging.set", { wallpapers: ["a", "b"], rotate_s: 600 }],
      ["imaging.set", { scope: "global" }],
      ["imaging.image", { id: "contour" }],
      ["imaging.image", { id: "contour", size: 128 }],
    ]);
  });
});
