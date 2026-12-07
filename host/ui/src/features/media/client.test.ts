import { describe, expect, it, vi } from "vitest";
import type { Transport } from "../../service/transport";
import { mediaClient } from "./client";

describe("mediaClient", () => {
  const make = () => {
    const rpc = vi.fn(async () => ({}));
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    return { rpc, client: mediaClient(t) };
  };

  it("calls media.get without params", async () => {
    const { rpc, client } = make();
    await client.mediaGet();
    expect(rpc.mock.calls).toEqual([["media.get"]]);
  });

  it("calls media.command with {cmd}", async () => {
    const { rpc, client } = make();
    await client.mediaCommand("play_pause");
    expect(rpc.mock.calls).toEqual([["media.command", { cmd: "play_pause" }]]);
  });

  it("calls media.artwork with {kind} and {size} only when given", async () => {
    const { rpc, client } = make();
    await client.mediaArtwork("cover", 84);
    await client.mediaArtwork("background");
    expect(rpc.mock.calls).toEqual([
      ["media.artwork", { kind: "cover", size: 84 }],
      ["media.artwork", { kind: "background" }],
    ]);
  });
});
