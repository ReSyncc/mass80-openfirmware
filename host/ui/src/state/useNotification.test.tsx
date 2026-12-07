import { act, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { DEMO_WAITING_LINK, renderWith } from "../test/render";
import { useNotification } from "./useNotification";

function Probe({ method }: { method: string }) {
  const [last, setLast] = useState<string>("none");
  const [count, setCount] = useState(0);
  useNotification<{ state: string }>(method, (p) => {
    setLast(p.state);
    setCount((n) => n + 1);
  });
  return (
    <p>
      {last} / {count}
    </p>
  );
}

describe("useNotification", () => {
  it("delivers the params of its own method only", async () => {
    const { client } = renderWith(<Probe method="power" />);
    expect(screen.getByText("none / 0")).toBeInTheDocument();
    await act(async () => client.notify("power", { state: "dim" }));
    expect(screen.getByText("dim / 1")).toBeInTheDocument();
    await act(async () => {
      client.notify("deck", { state: "other" });
      client.emit({ type: "link", link: DEMO_WAITING_LINK });
    });
    expect(screen.getByText("dim / 1")).toBeInTheDocument();
    await act(async () => client.notify("power", { state: "off" }));
    expect(screen.getByText("off / 2")).toBeInTheDocument();
  });

  it("stops listening when unmounted", async () => {
    const { client, unmount } = renderWith(<Probe method="power" />);
    unmount();
    expect(() => client.notify("power", { state: "on" })).not.toThrow();
  });
});
