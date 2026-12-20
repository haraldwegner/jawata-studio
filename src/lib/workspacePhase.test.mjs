// Run with `npm test`. 28h-bugfixes 2b_0 S4 and the auditor's C2b finding 1: during a fleet start each project row of a waiting workspace read
// "waiting to start", but the workspace's own word above them still read "stopped".
import assert from "node:assert/strict";
import test from "node:test";
import { deriveWorkspacePhase, phaseWord, workspaceDetail } from "./workspacePhase.ts";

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

test("B4: a waiting row's word carries the workspace it waits for and the seconds left", () => {
  assert.equal(
    phaseWord("queued", "waiting for orb-strategy, 40 s of 60"),
    "waiting for orb-strategy, 40 s of 60",
    "the detail of a waiting row is ignored",
  );
  assert.equal(phaseWord("queued"), "waiting to start", "the word without a detail is unchanged");
  assert.equal(phaseWord("running", "x"), "running", "a running row keeps its word whatever detail it is given");
});

test("a workspace row carries the detail of its waiting project", () => {
  assert.equal(
    workspaceDetail([{ phase: "stopped", detail: "stopped" }, { phase: "queued", detail: "waiting for orb-strategy, 40 s of 60" }]),
    "waiting for orb-strategy, 40 s of 60",
    "the detail of the waiting project is not carried to the workspace row",
  );
  assert.equal(workspaceDetail([{ phase: "running", detail: "up" }]), undefined, "a running project's detail is carried to the row");
  assert.equal(workspaceDetail([undefined]), undefined, "an absent status gives a detail");
  assert.equal(workspaceDetail([]), undefined, "an empty workspace gives a detail");
  assert.equal(workspaceDetail([{ phase: "queued", detail: "" }]), undefined, "a queued project with an empty detail gives a detail");
});
