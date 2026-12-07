import type { Feature } from "../feature";
import { filesClient } from "./client";
import { Files } from "./Files";
import { DEMO_FILE_TREE, filesMock } from "./mock";

export default {
  id: "files",
  routes: [{ id: "files", label: "Files", order: 50, component: Files }],
  client: filesClient,
  mock: filesMock,
  topics: ["transfers"],
  demo: { fileTree: DEMO_FILE_TREE },
} satisfies Feature;
