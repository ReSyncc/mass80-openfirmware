import { describe, expect, it, vi } from "vitest";
import setFx from "../../../../../docs/contracts/home/fixtures/ipc_home_set.json";
import type { Transport } from "../../service/transport";
import { homeClient } from "./client";

describe("homeClient", () => {
  const make = (answer: unknown = {}) => {
    const rpc = vi.fn(async () => answer);
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    return { rpc, client: homeClient(t) };
  };

  it("calls home.get without params", async () => {
    const { rpc, client } = make(setFx.result);
    expect(await client.homeGet()).toEqual(setFx.result);
    expect(rpc.mock.calls).toEqual([["home.get"]]);
  });

  it("calls home.set with the given members only (the fixture's params, then the sound switches)", async () => {
    const { rpc, client } = make();
    await client.homeSet(setFx.params as never);
    await client.homeSet({ media: false });
    await client.homeSet({ sound: false, sound_level: false });
    expect(rpc.mock.calls).toEqual([
      ["home.set", setFx.params],
      ["home.set", { media: false }],
      ["home.set", { sound: false, sound_level: false }],
    ]);
  });

  it("reads the computer's name from profile.get, null on any error or without one", async () => {
    const named = make({ name: "Studio Mac" });
    expect(await named.client.homeComputerName()).toBe("Studio Mac");
    expect(named.rpc.mock.calls).toEqual([["profile.get"]]);
    expect(await make({ name: "" }).client.homeComputerName()).toBeNull();
    const failing: Transport = { rpc: () => Promise.reject(new Error("down")), command: () => Promise.reject(new Error("unused")) };
    expect(await homeClient(failing).homeComputerName()).toBeNull();
  });
});
