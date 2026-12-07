import type { MockOptions, MockServiceClient } from "../../service/mockClient";
import type { @Name@Client } from "./client";
import type { @Name@State } from "./types";

// This feature's mock state and constructor option, added to the shared mock.
declare module "../../service/mockClient" {
  interface MockOptions {
    @name@State?: @Name@State;
  }
  interface MockServiceClient {
    /** What `@name@Get` resolves to. */
    @name@State: @Name@State;
  }
}

/** Mock implementation (tests, browser demo). Every method starts with `m.enter(...)`. */
export function @name@Mock(m: MockServiceClient, opts: MockOptions): @Name@Client {
  m.@name@State = opts.@name@State ?? { ok: true };
  return {
    async @name@Get() {
      await m.enter("@name@Get", []);
      return { ...m.@name@State };
    },
  };
}
