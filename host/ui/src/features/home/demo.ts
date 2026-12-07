import getFx from "../../../../../docs/contracts/home/fixtures/ipc_home_get.json";
import type { Home } from "./types";

/** The browser demo's Home: the contract's story, one strip (CPU, MEM, TEMP) with media on. */
export const DEMO_HOME = getFx.result as unknown as Home;
