// Run with `npm test`. 28h-bugfixes 2b_0 S4 and the auditor's C2b finding 1: during a fleet start each project row of a waiting workspace read
// "waiting to start", but the workspace's own word above them still read "stopped".
import assert from "node:assert/strict";
import test from "node:test";
import { deriveWorkspacePhase, phaseWord, workspaceWait } from "./workspacePhase.ts";

test("a workspace whose projects wait their turn in a fleet start reads waiting to start, not stopped", () => {
  const phase = deriveWorkspacePhase(["queued", "queued"]);
  assert.equal(phase, "queued", "a workspace whose projects all wait was not read as waiting");
  assert.equal(phaseWord(phase), "waiting to start", "the workspace's word is not the tray's");
});

test("CONTROL: the rest of the rule stands", () => {
  assert.equal(deriveWorkspacePhase([]), "stopped");
  assert.equal(deriveWorkspacePhase(["stopped", "stopped"]), "stopped", "a workspace switched off was read as waiting");
  assert.equal(deriveWorkspacePhase(["running", "running"]), "running");
  assert.equal(deriveWorkspacePhase(["running", "queued"]), "partial", "one running and one waiting is partial");
  assert.equal(deriveWorkspacePhase(["failed", "queued"]), "failed", "a fault is a fault whatever else is true");
  assert.equal(phaseWord("stopped"), "stopped");
  assert.equal(phaseWord(undefined), "stopped");
});

test("a waiting row names the workspace it waits for and the seconds left", () => {
  assert.equal(
    phaseWord("queued", { waitingFor: "orb-strategy", secondsLeft: 40, waitLimitSecs: 60 }),
    "waiting for orb-strategy, 40 s of 60",
    "the typed fields of the active wait are not shown with their seconds",
  );
  assert.equal(
    phaseWord("queued", { waitingFor: "orb-strategy", secondsLeft: null, waitLimitSecs: 60 }),
    "waiting for orb-strategy",
    "a row behind the active wait does not name its predecessor without seconds",
  );
});

test("a queued row with no wait reads waiting to start", () => {
  assert.equal(phaseWord("queued", { waitingFor: null }), "waiting to start", "a null wait is not read as waiting to start");
  assert.equal(phaseWord("queued", {}), "waiting to start", "an empty wait is not read as waiting to start");
  assert.equal(phaseWord("queued"), "waiting to start", "the word without a wait is unchanged");
});

test("the text of a detail is not read as the wait", () => {
  assert.equal(
    phaseWord("queued", { detail: "waiting for orb-strategy, 40 s of 60" }),
    "waiting to start",
    "a detail text starting with waiting for is still read as the wait",
  );
});

test("a running or stopped row keeps its word whatever wait it is given", () => {
  assert.equal(phaseWord("running", { waitingFor: "x", secondsLeft: 1, waitLimitSecs: 60 }), "running", "a running row takes the wait's word");
  assert.equal(phaseWord("stopped", { waitingFor: "x", secondsLeft: 1, waitLimitSecs: 60 }), "stopped", "a stopped row takes the wait's word");
});

test("a workspace's wait is the typed wait of its first waiting project", () => {
  assert.deepEqual(
    workspaceWait([{ phase: "stopped" }, { phase: "queued", waitingFor: "orb-strategy", secondsLeft: 40, waitLimitSecs: 60 }]),
    { waitingFor: "orb-strategy", secondsLeft: 40, waitLimitSecs: 60 },
    "the typed wait of the waiting project is not carried to the workspace row",
  );
  assert.equal(
    workspaceWait([{ phase: "running", waitingFor: "x", secondsLeft: 1, waitLimitSecs: 60 }]),
    undefined,
    "a running project's wait is carried to the row",
  );
  assert.equal(workspaceWait([undefined]), undefined, "an absent status gives a wait");
  assert.equal(workspaceWait([]), undefined, "an empty workspace gives a wait");
  assert.equal(workspaceWait([{ phase: "queued", waitingFor: null }]), undefined, "a queued project with no wait gives a wait");
  assert.equal(workspaceWait([{ phase: "queued", waitingFor: "" }]), undefined, "a queued project with an empty wait gives a wait");
});
