import { open } from "@tauri-apps/plugin-dialog";

/** The system's open dialog for a firmware image: the chosen absolute path, or null when it is closed (or absent). */
export async function chooseFirmwareFile(): Promise<string | null> {
  try {
    const r = await open({ directory: false, multiple: false, title: "Choose a firmware file" });
    return typeof r === "string" ? r : null;
  } catch {
    return null;
  }
}
