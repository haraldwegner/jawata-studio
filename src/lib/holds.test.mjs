// Run with `npm test` (node's own runner, like busy.test.mjs). B4: while a start runs, Deploy and Remove stay usable.
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { heldButtons } from "./holds.ts";

const appSource = readFileSync(new URL("./stores/app.ts", import.meta.url), "utf8");
const listSource = readFileSync(new URL("./components/ProjectList.svelte", import.meta.url), "utf8");

function functionText(source, name) {
  const start = source.indexOf(`async function ${name}`);
  assert.notEqual(start, -1, `async function ${name} is not in app.ts`);
  const next = source.indexOf("async function ", start + 1);
  return source.slice(start, next === -1 ? undefined : next);
}

test("a start sets startBusy and not isBusy", () => {
  for (const name of ["startAllProjects", "startProject", "reloadAllProjects"]) {
    const body = functionText(appSource, name);
    assert.ok(body.includes("startAction("), `${name} does not call startAction(`);
    assert.ok(!body.includes("busyAction("), `${name} still calls busyAction(`);
  }
});

test("ProjectList reads the held buttons from heldButtons", () => {
  assert.ok(listSource.includes("heldButtons("), "ProjectList does not call heldButtons(");
  const at = listSource.indexOf("{labels.deployButton}");
  assert.notEqual(at, -1, "the Deploy-to-agents button is not in ProjectList");
  const markup = listSource.slice(listSource.lastIndexOf("<button", at), at);
  assert.match(markup, /disabled=\{[^}]*held\.deploy/, "the Deploy-to-agents button is not held by held.deploy");
});

test("the workspace row reads the detail of its waiting project", () => {
  assert.ok(listSource.includes("phaseWord(workspace.phase, workspace.detail)"), "the workspace row does not pass its detail to phaseWord");
  assert.ok(listSource.includes("workspaceDetail("), "ProjectList does not call workspaceDetail(");
});

test("deploy, remove and stop are not held while a start runs", () => {
  const starting = heldButtons({ isBusy: false, startBusy: true, deployBusy: false });
  assert.equal(starting.deploy, false, "Deploy is held while a start runs");
  assert.equal(starting.remove, false, "Remove is held while a start runs");
  assert.equal(starting.stop, false, "Stop is held while a start runs");
  assert.equal(starting.stopAll, false, "Stop all is held while a start runs");
  assert.equal(starting.start, true, "Start is held while a start runs");
  assert.equal(starting.startAll, true, "Start all is held while a start runs");
  assert.equal(starting.reloadAll, true, "Reload all is held while a start runs");
  assert.equal(starting.other, true, "the other buttons are held while a start runs");

  const busy = heldButtons({ isBusy: true, startBusy: false, deployBusy: false });
  for (const [field, value] of Object.entries(busy)) {
    assert.equal(value, true, `CONTROL: ${field} is held while the page is busy`);
  }

  const deploying = heldButtons({ isBusy: false, startBusy: false, deployBusy: true });
  assert.equal(deploying.deploy, true, "CONTROL: Deploy is held while a deploy runs");
  assert.equal(deploying.remove, true, "CONTROL: Remove is held while a deploy runs");
  assert.equal(deploying.start, false, "CONTROL: Start is not held by a deploy");
  assert.equal(deploying.stop, false, "CONTROL: Stop is not held by a deploy");

  const idle = heldButtons({ isBusy: false, startBusy: false, deployBusy: false });
  for (const [field, value] of Object.entries(idle)) {
    assert.equal(value, false, `CONTROL: ${field} is not held when nothing runs`);
  }
});
