// Run with `npm test`. The Seats page offers Connect for every installed brain that is not known to be connected (his words, 2026-11-23).
// The warning that a brain cannot be restricted from writing is held by seatLayout.test.mjs.
import assert from "node:assert/strict";
import { test } from "node:test";
import { canConnect } from "./seatBrainChoice.ts";

test("Connect is offered for an installed brain that is not connected or cannot say, and for no other", () => {
  assert.equal(canConnect({ installed: true, login: "notLoggedIn", loginCommand: "agy acp --login" }), true);
  assert.equal(canConnect({ installed: true, login: "unknown", loginCommand: "copilot login" }), true, "a brain that cannot say is offered it too");
  assert.equal(canConnect({ installed: true, login: "loggedIn", loginCommand: "claude auth login" }), false);
  assert.equal(canConnect({ installed: false, login: "notLoggedIn", loginCommand: "agy acp --login" }), false);
  assert.equal(canConnect({ installed: true, login: "notLoggedIn", loginCommand: " " }), false);
});
