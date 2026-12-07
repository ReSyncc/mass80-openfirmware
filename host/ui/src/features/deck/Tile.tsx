import type { CSSProperties } from "react";
import { Icon } from "../../components/Icon";
import { useService } from "../../state/ServiceProvider";
import { cssHex, HUE_VARS } from "./model";
import { S } from "./strings";
import type { ButtonCfg, IconPreview } from "./types";
import { miniPreviewSize, useIconPreview } from "./usePreview";
import styles from "./Tile.module.css";

type Look = "idle" | "on" | "off";

export type TileSubject = Pick<ButtonCfg, "kind" | "hue" | "bg" | "fg" | "label" | "icon_src" | "icon_fill" | "state">;

/** The look of a tile (design/components/desktop/icon-tile.md "Mini tile looks"; keyboard/tile.md "States"). */
export function tileLook(b: TileSubject): { look: Look; hue: number; own: boolean } {
  const hue = b.state?.hue ?? b.hue;
  // A toggle with own colours shows them when on and the standard Off look when off.
  const look: Look = b.kind === "toggle" ? (b.state?.on ? "on" : "off") : "idle";
  return { look, hue: hue >= 0 && hue <= 8 ? hue : 0, own: look !== "off" && (b.bg !== null || b.fg !== null) };
}

/** Custom properties and own colours of a tile; colours come from theme variables or the person's own `bg`/`fg`. */
export function tileStyle(b: TileSubject): CSSProperties {
  const { hue, own } = tileLook(b);
  const n = HUE_VARS[hue]!;
  const style: Record<string, string> = {
    "--hue": `var(--m80-hue-${n})`,
    "--fill": `var(--m80-hue-${n}-fill)`,
    "--edge": `var(--m80-hue-${n}-edge)`,
    "--on": `var(--m80-hue-${n}-on)`,
  };
  if (own && b.bg !== null) {
    style["background"] = cssHex(b.bg);
    style["borderColor"] = "transparent";
  }
  if (own && b.fg !== null) style["color"] = cssHex(b.fg);
  return style as CSSProperties;
}

export const tileClass = (b: TileSubject) => {
  const { look, own } = tileLook(b);
  return [styles.tile, styles[look], own ? styles.own : ""].filter(Boolean).join(" ");
};

/** An icon PNG from `deck.icons.preview`: a hue-tinted mask for library icons, full colour for images. */
export function IconArt({ preview, box, fill }: { preview: IconPreview | null; box: number | "fill"; fill?: boolean }) {
  if (!preview) return null;
  const url = `data:image/png;base64,${preview.png_base64}`;
  const dim = box === "fill" ? { width: "100%", height: "100%" } : { width: box, height: box };
  if (preview.tint) {
    return (
      <span
        className={styles.art}
        data-tint="true"
        style={{ ...dim, WebkitMaskImage: `url(${url})`, maskImage: `url(${url})` }}
      />
    );
  }
  return <img className={fill ? styles.fillImg : styles.img} data-tint="false" style={dim} src={url} alt="" draggable={false} />;
}

/** The mini tile (40 or 28 px) of the inspector head, the icon picker and the log rows. */
export function MiniTile({ button, size = 40, src }: { button: Partial<TileSubject>; size?: 40 | 28; src?: string | null }) {
  const { client } = useService();
  const b: TileSubject = {
    kind: "push", hue: 0, bg: null, fg: null, label: "", icon_src: null, icon_fill: false, state: null, ...button,
  };
  const iconSrc = src === undefined ? b.icon_src : src;
  const preview = useIconPreview(client, iconSrc, miniPreviewSize());
  return (
    <span className={`${tileClass(b)} ${styles.mini} ${size === 28 ? styles.mini28 : styles.mini40}`} style={tileStyle(b)} aria-hidden="true">
      <IconArt preview={preview} box={size === 28 ? 16 : 20} />
    </span>
  );
}

/** The Back tile of folder pages (keyboard/tile.md): arrow glyph, "BACK", fixed look. */
export function BackFace({ glyph, labelled }: { glyph: number; labelled: boolean }) {
  return (
    <span className={`${styles.tile} ${styles.back}`}>
      <span className={styles.block}>
        <Icon name="back" size={glyph} />
        {labelled ? <span className={styles.label}>{S.backTile}</span> : null}
      </span>
    </span>
  );
}
