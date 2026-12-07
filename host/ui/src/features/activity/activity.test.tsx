import { act, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import problems from "../../../../../docs/contracts/lifecycle/fixtures/activity_problem_entries.json";
import kinds from "../../../../../docs/contracts/gaps1/fixtures/activity_kinds.json";
import recent from "../../../../../docs/contracts/gaps1/fixtures/ipc_activity_recent.json";
import recentKinds from "../../../../../docs/contracts/gaps1/fixtures/ipc_activity_recent_kinds.json";
import { ServiceError } from "../../service/errors";
import { MockServiceClient } from "../../service/mockClient";
import { flush } from "../../test/helpers";
import { renderWith } from "../../test/render";
import feature from "./index";
import type { ActivityEntry } from "./types";
import { mergeEntries, useActivity } from "./useActivity";
import { formatStorage } from "../../service/units";
import { describeEntry, sectionsText } from "./words";

const entries = recent.result.entries as ActivityEntry[];
const byKind = kinds as unknown as Record<string, ActivityEntry[]>;

describe("the activity feature", () => {
  it("has no route and declares the topic `activity`", () => {
    expect(feature.id).toBe("activity");
    expect("routes" in feature).toBe(false);
    expect(feature.topics).toEqual(["activity"]);
  });

  it("the mock answers `activity.recent` newest first with limit and kinds (the contract's fixtures)", async () => {
    const c = new MockServiceClient({ activity: entries });
    const r = await c.activityRecent({ limit: 5 });
    expect(r.entries.map((e) => e.id)).toEqual(recent.result.entries.map((e) => e.id));
    const k = await c.activityRecent(recentKinds.params as { limit?: number; kinds?: string[] });
    expect(k.entries.map((e) => e.id)).toEqual(recentKinds.result.entries.map((e) => e.id));
    expect((await c.activityRecent({ kinds: ["nothing"] })).entries).toEqual([]);
    await expect(c.activityRecent({ limit: 0 })).rejects.toMatchObject({ code: -32602, data: { key: "limit" } });
    await expect(c.activityRecent({ limit: 201 })).rejects.toMatchObject({ code: -32602 });
  });
});

describe("mergeEntries", () => {
  it("merges by id, newest first, at most `limit`", () => {
    const a = (id: number) => ({ id, t_ms: id, kind: "link", title: `t${id}`, detail: "", data: null }) satisfies ActivityEntry;
    expect(mergeEntries([a(3), a(2), a(1)], [a(4), a(2)], 3).map((e) => e.id)).toEqual([4, 3, 2]);
    // an entry seen twice keeps the later copy
    expect(mergeEntries([{ ...a(1), title: "old" }], [{ ...a(1), title: "new" }], 5)[0]!.title).toBe("new");
  });
});

function Probe({ limit = 2 }: { limit?: number }) {
  const { entries: list, error } = useActivity(limit);
  return (
    <div>
      <span data-testid="ids">{list === null ? "loading" : list.map((e) => e.id).join(",")}</span>
      <span data-testid="err">{error ?? ""}</span>
    </div>
  );
}

describe("useActivity", () => {
  it("reads activity.recent {limit}, then merges notifications by id", async () => {
    const client = new MockServiceClient({ activity: entries });
    renderWith(<Probe />, {}, client);
    await act(async () => flush(10));
    expect(client.callsOf("activityRecent")[0]).toEqual([{ limit: 2 }]);
    expect(screen.getByTestId("ids")).toHaveTextContent("57,56");
    await act(async () => client.addActivity({ id: 58, t_ms: 1, kind: "link", title: "x", detail: "", data: null }));
    expect(screen.getByTestId("ids")).toHaveTextContent("58,57");
  });

  it("keeps a notification that arrives before the read answers", async () => {
    const client = new MockServiceClient({ activity: entries });
    const release = client.hold("activityRecent");
    renderWith(<Probe limit={3} />, {}, client);
    await act(async () => flush(5));
    await act(async () => client.notify("activity", { id: 99, t_ms: 1, kind: "link", title: "late", detail: "", data: null }));
    await act(async () => release());
    await act(async () => flush(5));
    expect(screen.getByTestId("ids")).toHaveTextContent("99,57,56");
  });

  it("an error leaves the entries unread and says why", async () => {
    const client = new MockServiceClient({ activity: entries });
    client.fail("activityRecent", ServiceError.rpc(-32602, "bad"));
    render(<></>);
    renderWith(<Probe />, {}, client);
    await act(async () => flush(10));
    expect(screen.getByTestId("ids")).toHaveTextContent("loading");
    expect(screen.getByTestId("err")).not.toHaveTextContent(/^$/);
  });
});

describe("how Recent words each kind (overview.md)", () => {
  it("deck_run: '<Button> ran' and its result", () => {
    const e = { id: 1, t_ms: 0, kind: "deck_run", title: "Mute", detail: "ok", data: { button: "b", ms: 12 } };
    expect(describeEntry(e, null)).toMatchObject({ title: "Mute ran", sub: "Quick Actions · finished in 12 ms", tile: { hue: "orange", glyph: "grid" } });
    expect(describeEntry({ ...e, detail: "failed" }, null).sub).toBe("Quick Actions · failed");
    expect(describeEntry({ ...e, detail: "refused" }, null).sub).toBe("Quick Actions · refused");
  });

  it("profile_sync: 'Synced with <computer>' and the sections; a failure keeps the service's words", () => {
    const [ok, failed] = byKind.profile_sync!;
    expect(describeEntry(ok!, "Studio Mac")).toMatchObject({ title: "Synced with Studio Mac", sub: "Stats and theme", tile: { hue: "blue", glyph: "refresh" } });
    expect(describeEntry(ok!, null).title).toBe("Profile synced to the keyboard");
    expect(describeEntry(failed!, "Studio Mac")).toMatchObject({ title: "Profile sync failed", sub: "the keyboard has no SD card" });
    expect(sectionsText(["theme", "deck", "power"])).toBe("Theme, Quick Actions and sleep");
    expect(sectionsText([])).toBeNull();
  });

  it("transfer: '<file> received' / '<size> into <folder>' (1000-based); a failure keeps the service's words", () => {
    const [done, failed] = byKind.transfer!;
    expect(describeEntry(done!, null)).toMatchObject({ title: "desk.jpg received", sub: "2.4 MB into /wallpapers", tile: { hue: "teal", glyph: "dir" } });
    expect(describeEntry(failed!, null)).toMatchObject({ title: "Upload of big.bin failed", sub: "no space left on the SD card" });
    const pull = { ...done!, data: { ...done!.data, dir: "pull" } };
    expect(describeEntry(pull, null)).toMatchObject({ title: "desk.jpg downloaded", sub: "2.4 MB from /wallpapers" });
    expect(formatStorage(999)).toBe("999 B");
    expect(formatStorage(1_200_000)).toBe("1.2 MB");
    expect(formatStorage(31_914_983_424)).toBe("31.9 GB");
  });

  it("display: its title and the why sentence", () => {
    const [woke, protector] = byKind.display!;
    expect(describeEntry(woke!, null)).toMatchObject({ title: "Screen woke", sub: "The screen was touched", tile: { hue: "yellow", glyph: "sun" } });
    expect(describeEntry(protector!, null).sub).toMatch(/screen protector took over/);
  });

  it("link and keyboard_setting: the entry's own title and detail", () => {
    const [linked] = byKind.link!;
    expect(describeEntry(linked!, null)).toMatchObject({ title: "Keyboard connected", sub: "USB · m80fw 0.1.0", tile: { hue: "green", glyph: "kbd" } });
    const [setting] = byKind.keyboard_setting!;
    expect(describeEntry(setting!, null)).toMatchObject({ title: "Brightness set on the keyboard", sub: "55%", tile: { hue: "neutral", glyph: "kbd" } });
  });

  it("problem: a neutral tile whose glyph carries the state; cleared keeps the title and reads 'Resolved'", () => {
    const [set, cleared] = problems as unknown as ActivityEntry[];
    expect(describeEntry(set!, null)).toMatchObject({ title: set!.title, sub: set!.detail, tile: { hue: "neutral", glyph: "alert", tone: "error" } });
    expect(describeEntry(cleared!, null)).toMatchObject({ title: set!.title, sub: "Resolved", tile: { hue: "neutral", glyph: "check", tone: "ok" } });
    const warning = { ...set!, data: { ...set!.data, severity: "warning" } } as ActivityEntry;
    expect(describeEntry(warning, null).tile).toMatchObject({ glyph: "warn", tone: "warn" });
  });

  it("an unknown kind shows its title and detail on a neutral `about` tile", () => {
    const e = { id: 9, t_ms: 0, kind: "later", title: "Something", detail: "happened", data: null };
    expect(describeEntry(e, null)).toEqual({ title: "Something", sub: "happened", tile: { hue: "neutral", glyph: "about" } });
  });
});
