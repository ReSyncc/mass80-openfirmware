import type { Feature } from "../feature";
import { DeckScreen } from "./DeckScreen";
import { deckClient } from "./client";
import { DEMO_DECK, DEMO_DECK_LOG } from "./demo";
import { deckMock } from "./mock";

export default {
  id: "deck",
  // The planned "Soon" entry's id and order: this route replaces it (docs/contracts/deck/README.md
  // "Lanes and ownership", ui).
  routes: [{ id: "deck", label: "Quick Actions", order: 60, component: DeckScreen }],
  client: deckClient,
  mock: deckMock,
  // The `deck` notification: rev, delivery, run results, live button state, INPUT, log cleared (ipc.md).
  topics: ["deck"],
  demo: { deckState: DEMO_DECK, deckLog: DEMO_DECK_LOG },
} satisfies Feature;
