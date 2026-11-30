// Run with `npm test`. Review 2026-11-30: a remove run in the Agent deploy panel showed "Deploying...".
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (path) => readFileSync(new URL(path, import.meta.url), "utf8");

test("during a remove run no control shows Deploying...", async () => {
  const { deployLabels } = await import("./deployLabels.ts");
  const labels = deployLabels(true, "delete");
  assert.equal(labels.deployButton, "Deploy to agents");
  assert.equal(labels.removeButton, "Removing...");
  assert.notEqual(labels.status, "");
  assert.match(labels.status, /Removing/);
});

test("during a deploy run the Deploy button says Deploying... and the status is empty", async () => {
  const { deployLabels } = await import("./deployLabels.ts");
  const labels = deployLabels(true, "deploy");
  assert.equal(labels.deployButton, "Deploying...");
  assert.equal(labels.removeButton, "Remove from agents");
  assert.equal(labels.status, "");
});

test("when nothing runs the labels are the idle ones, and a busy flag with no run here is Deploying... only on Deploy", async () => {
  const { deployLabels } = await import("./deployLabels.ts");
  const idle = deployLabels(false, null);
  assert.equal(idle.deployButton, "Deploy to agents");
  assert.equal(idle.removeButton, "Remove from agents");
  assert.equal(idle.status, "");
  const seatDeploy = deployLabels(true, null);
  assert.equal(seatDeploy.deployButton, "Deploying...");
  assert.equal(seatDeploy.removeButton, "Remove from agents");
  assert.equal(seatDeploy.status, "");
});

test("the panel reads its labels from deployLabels and no longer keys Deploying... on the busy flag alone", () => {
  const panel = source("./components/ProjectList.svelte");
  assert.doesNotMatch(panel, /deployBusy \? "Deploying\.\.\."/);
  assert.match(panel, /labels\.deployButton/);
  assert.match(panel, /labels\.removeButton/);
  assert.match(panel, /labels\.status/);
  assert.match(panel, /runningDeployMode = pendingDeployMode/);
});
