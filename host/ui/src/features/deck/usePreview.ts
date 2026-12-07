import { useEffect, useState } from "react";
import type { ServiceClient } from "../../service/client";
import type { IconPreview } from "./types";

// One cache per client: a preview is a pure function of (src, size) for as long as the app runs. A rejected
// preview is cached too, so a bad image does not retry on every render.
const caches = new WeakMap<object, Map<string, Promise<IconPreview | null>>>();

export function previewOf(client: Pick<ServiceClient, "deckIconsPreview">, src: string, size: number): Promise<IconPreview | null> {
  let m = caches.get(client);
  if (!m) caches.set(client, (m = new Map()));
  const key = `${size}:${src}`;
  let p = m.get(key);
  if (!p) {
    p = client.deckIconsPreview(src, size).catch(() => null);
    m.set(key, p);
  }
  return p;
}

/** Drops cached previews of `src` (an icon that was just replaced on disk). */
export function forgetPreview(client: object, src: string): void {
  const m = caches.get(client);
  if (m) for (const k of [...m.keys()]) if (k.endsWith(`:${src}`)) m.delete(k);
}

/** The preview PNG of an icon, or null while it loads or when it cannot be drawn. */
export function useIconPreview(client: ServiceClient, src: string | null, size: number): IconPreview | null {
  const [got, setGot] = useState<{ key: string; p: IconPreview | null } | null>(null);
  const key = src ? `${size}:${src}` : null;
  useEffect(() => {
    if (!src || !key) return;
    let live = true;
    void previewOf(client, src, size).then((p) => live && setGot({ key, p }));
    return () => {
      live = false;
    };
  }, [client, src, size, key]);
  return got && got.key === key ? got.p : null;
}

/** 40 px previews, 80 at 2x (icon-picker.md "Data"). */
export const miniPreviewSize = () => (typeof window !== "undefined" && window.devicePixelRatio >= 2 ? 80 : 40);
