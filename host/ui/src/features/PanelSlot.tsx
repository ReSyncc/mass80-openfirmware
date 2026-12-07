import type { Feature, PanelProps } from "./feature";

/*
 * The feature manifests by path, as live module namespaces (the registry's convention, `src/features/<name>/index.ts`).
 * PanelSlot is rendered by a feature page (the Appearance page), so it does not import the registry: that would
 * evaluate `registry.ts`, which builds FEATURES when it loads, while that page's own manifest is still being evaluated
 * (an import cycle through the manifest). The namespaces' `default` is read when a slot renders, by which time every
 * manifest has been evaluated.
 */
const manifests = import.meta.glob<{ default: Feature }>("./*/index.ts", { eager: true });

/**
 * Every feature's panels for one slot (`Feature.panels`), in ascending `order`, ties by feature id; each gets the
 * page's scope view and this computer's name. The UI panel slot of docs/contracts/imaging/README.md "Seams this
 * contract uses" (consumers imaging-ui, home-ui, media-ui, sound-ui).
 */
export function PanelSlot({ slot, view, computer }: { slot: string } & PanelProps) {
  const panels = Object.keys(manifests)
    .sort()
    .map((path) => manifests[path]!.default)
    .flatMap((f) => (f.panels ?? []).filter((p) => p.slot === slot).map((p) => ({ feature: f.id, ...p })))
    .sort((a, b) => a.order - b.order || (a.feature < b.feature ? -1 : a.feature > b.feature ? 1 : 0));
  return (
    <>
      {panels.map(({ feature, order, component: Panel }) => (
        <Panel key={`${feature}:${order}`} view={view} computer={computer} />
      ))}
    </>
  );
}
