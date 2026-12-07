import { act } from "@testing-library/react";

/** Lets pending promises (mock client calls) settle. Works with fake timers. */
export async function flush(times = 5) {
  for (let i = 0; i < times; i++) {
    await act(async () => {
      await Promise.resolve();
    });
  }
}
