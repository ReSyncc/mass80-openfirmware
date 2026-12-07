import addFx from "../../../../../docs/contracts/imaging/fixtures/ipc_imaging_add.json";
import type { Wallpapers } from "./types";

/** The browser demo's wallpapers: the contract's story after adding "Field" (Contour, Lake at dusk, Field; hourly). */
export const DEMO_IMAGING = addFx.result.state as unknown as Wallpapers;
