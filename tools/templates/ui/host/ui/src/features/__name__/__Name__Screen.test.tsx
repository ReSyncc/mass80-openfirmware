import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ServiceError } from "../../service/errors";
import { MockServiceClient } from "../../service/mockClient";
import type { Transport } from "../../service/transport";
import { renderWith } from "../../test/render";
import { @Name@Screen } from "./@Name@Screen";
import { @name@Client } from "./client";

describe("@Name@", () => {
  it("shows the state from @name@.get", async () => {
    const { client } = renderWith(<@Name@Screen />, { @name@State: { answer: 42 } });
    expect(await screen.findByText(/"answer": 42/)).toBeInTheDocument();
    expect(client.callsOf("@name@Get")).toHaveLength(1);
  });

  it("reports an error and retries", async () => {
    const client = new MockServiceClient();
    client.fail("@name@Get", ServiceError.rpc(-32002, "timeout"));
    renderWith(<@Name@Screen />, {}, client);
    expect(await screen.findByRole("alert")).toHaveTextContent(/did not answer in time/);
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText(/"ok": true/)).toBeInTheDocument();
  });

  it("calls @name@.get through the generic passthrough", async () => {
    const rpc = vi.fn(async () => ({ ok: true }));
    const t: Transport = { rpc: rpc as Transport["rpc"], command: () => Promise.reject(new Error("unused")) };
    expect(await @name@Client(t).@name@Get()).toEqual({ ok: true });
    expect(rpc.mock.calls).toEqual([["@name@.get"]]);
  });
});
