/*
 * Every word the Deck (Quick Actions) shows, in one place (docs/contracts/deck/README.md "Views", "Feedback on the
 * keyboard"; design/components/keyboard/{toast,empty-state,tile}.md). A wording change is an edit here and nowhere
 * else: the toast texts are composed by deck_toast_text() (deck_text.c) from these parts, the empty states and the
 * Back label are drawn from them, and the host tests and the emulator tests (tests/test_m80fw_deck*.py read this file)
 * take the words from here too.
 *
 * Portable: plain string literals, no other definitions.
 */
#pragma once

/* <Label> when the tile has none (toasts) */
#define DECK_STR_NO_LABEL "Button"

/* toasts: "<Label> finished", "<Label> failed: <reason>", "<Label> failed", "<Label> needs the computer" */
#define DECK_STR_FINISHED " finished"
#define DECK_STR_FAILED " failed"
#define DECK_STR_REASON_SEP ": "
#define DECK_STR_NEEDS_COMPUTER " needs the computer"
/* the reason when no acknowledgement came within 5 s of the run event */
#define DECK_STR_NO_REPLY "no reply"

/* the Back tile of a folder page (drawn upper case like every tile label) */
#define DECK_STR_BACK "BACK"

/* the empty states: no layout and no computer; computer attached and no layout */
#define DECK_STR_NONE_TITLE "No computer connected"
#define DECK_STR_NONE_HINT "QUICK ACTIONS COME FROM THE COMPUTER"
#define DECK_STR_EMPTY_TITLE "No Quick Actions yet"
#define DECK_STR_EMPTY_HINT "ADD BUTTONS IN THE APP"

/* the pager page: dock button title */
#define DECK_STR_TITLE "Quick Actions"
