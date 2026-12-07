import { useEffect, useRef, useState } from "react";
import type { ServiceClient } from "../../service/client";
import type { Wallpaper } from "./types";

/** The thumbnails' size: 128 for the 64 px thumbnail at 2x (imaging contract "imaging.image"). */
export const THUMB_SIZE = 128;

const key = (w: Wallpaper) => `${w.id}:${w.sha256}`;

/**
 * `data:` URLs of the device images (`imaging.image {"id", "size": 128}`) of `items`, by picture id, as they arrive. One
 * request per id and hash while the component lives; a wallpaper with a new hash (a starter reprocessed) is fetched
 * again. Missing pictures and failed requests stay out, so their slot keeps the Processing fill.
 */
export function useThumbs(client: ServiceClient, items: Wallpaper[]): Record<string, string | undefined> {
  const [urls, setUrls] = useState<Record<string, string>>({});
  const asked = useRef(new Set<string>());
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    for (const w of items) {
      if (w.missing || asked.current.has(key(w))) continue;
      asked.current.add(key(w));
      client
        .imagingImage(w.id, THUMB_SIZE)
        .then((r) => {
          if (alive.current) setUrls((u) => ({ ...u, [key(w)]: `data:image/png;base64,${r.png_base64}` }));
        })
        .catch(() => asked.current.delete(key(w)));
    }
  }, [client, items]);

  const out: Record<string, string | undefined> = {};
  for (const w of items) out[w.id] = urls[key(w)];
  return out;
}
