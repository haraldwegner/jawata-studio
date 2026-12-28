// Run with `npm test` (node's own runner, like busy.test.mjs). B4: while a start runs, Deploy and Remove stay usable.
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { heldButtons } from "./holds.ts";

const appSource = readFileSync(new URL("./stores/app.ts", import.meta.url), "utf8");
const listSource = readFileSync(new URL("./components/ProjectList.svelte", import.meta.url), "utf8");
const pageSource = readFileSync(new URL("../App.svelte", import.meta.url), "utf8");
const typesSource = readFileSync(new URL("./api/types.ts", import.meta.url), "utf8");
const portSource = readFileSync(new URL("./api/port.ts", import.meta.url), "utf8");
const adapterSource = readFileSync(new URL("./api/tauriAdapter.ts", import.meta.url), "utf8");
const workspaceListSource = readFileSync(new URL("./components/WorkspaceList.svelte", import.meta.url), "utf8");

// The body of the function `name` (plain or async) up to the next function in the same source.
function functionAny(source, name) {
  const start = source.indexOf(`function ${name}(`);
  assert.notEqual(start, -1, `function ${name}( is not in the source`);
  const next = source.slice(start + 1).search(/\n\s*(async )?function \w+\(/);
  return next === -1 ? source.slice(start) : source.slice(start, start + 1 + next);
}

// The markup from the element that holds `needle` up to 250 characters past it.
function elementAround(needle) {
  const at = listSource.indexOf(needle);
  assert.notEqual(at, -1, `${needle} is not in ProjectList.svelte`);
  return listSource.slice(listSource.lastIndexOf("<", at), at + 250);
}

// The markup from the <button that holds `needle` up to the first type="button" after it, in WorkspaceList.svelte.
function workspaceButtonAround(needle) {
  const at = workspaceListSource.indexOf(needle);
  assert.notEqual(at, -1, `${needle} is not in WorkspaceList.svelte`);
  return workspaceListSource.slice(workspaceListSource.lastIndexOf("<button", at), workspaceListSource.indexOf('type="button"', at));
}

// The context-menu entry whose label is `needle`, up to its onSelect.
function entryAround(needle) {
  const at = listSource.indexOf(needle);
  assert.notEqual(at, -1, `${needle} is not in ProjectList.svelte`);
  return listSource.slice(at, listSource.indexOf("onSelect", at));
}

function functionText(source, name) {
  const start = source.indexOf(`async function ${name}`);
  assert.notEqual(start, -1, `async function ${name} is not in app.ts`);
  const next = source.indexOf("async function ", start + 1);
  return source.slice(start, next === -1 ? undefined : next);
}

test("a start sets startBusy and not isBusy", () => {
  for (const name of ["startAllProjects", "startProject", "reloadAllProjects", "startWorkspaces"]) {
    const body = functionText(appSource, name);
    assert.ok(body.includes("startAction("), `${name} does not call startAction(`);
    assert.ok(!body.includes("busyAction("), `${name} still calls busyAction(`);
  }
});

test("a start the backend runs holds the same buttons as one the page started", () => {
  const backend = heldButtons({ isBusy: false, startBusy: false, startRunning: true, deployBusy: false });
  for (const field of ["start", "startAll", "reloadAll", "listEdit"]) {
    assert.equal(backend[field], true, `${field} is not held while the backend runs a start`);
  }
  for (const field of ["stop", "stopAll", "deploy", "remove", "other"]) {
    assert.equal(backend[field], false, `${field} is held by a start the backend runs`);
  }
  const none = heldButtons({ isBusy: false, startBusy: false, deployBusy: false });
  for (const [field, value] of Object.entries(none)) {
    assert.strictEqual(value, false, `${field} is not a boolean false when no start runs and startRunning is not given`);
  }
});

test("the page starts a workspace or a selection with one backend call", () => {
  for (const name of ["startWorkspace", "bulkStart"]) {
    const body = functionAny(listSource, name);
    assert.ok(body.includes("onStartWorkspaces("), `${name} does not call onStartWorkspaces(`);
    assert.ok(!body.includes("onStart("), `${name} still calls onStart( once per project`);
  }
  assert.match(listSource, /export let onStartWorkspaces/, "ProjectList does not declare onStartWorkspaces");
  assert.ok(pageSource.includes("onStartWorkspaces="), "App.svelte does not pass onStartWorkspaces to ProjectList");
  assert.ok(pageSource.includes("startRunning="), "App.svelte does not pass startRunning to ProjectList");
});

test("the store starts workspaces through startAction and reads the backend's fact", () => {
  const body = functionAny(appSource, "startWorkspaces");
  assert.ok(body.includes("startAction("), "startWorkspaces does not call startAction(");
  assert.ok(!body.includes("busyAction("), "startWorkspaces calls busyAction(");
  const returned = appSource.slice(appSource.lastIndexOf("return {"));
  assert.match(returned, /\bstartWorkspaces\b/, "the store's returned object does not list startWorkspaces");
  assert.ok(functionAny(appSource, "refreshAllProjectStatuses").includes("fleetStartRunning("), "the status poll does not read fleetStartRunning(");
  assert.ok(portSource.includes("current().port.startWorkspaces(workspaceNames)"), "port.ts does not call the port's startWorkspaces");
  assert.ok(portSource.includes("current().port.fleetStartRunning()"), "port.ts does not call the port's fleetStartRunning");
  assert.ok(adapterSource.includes('this.managed("startWorkspaces", { workspaceNames })'), 'the adapter does not send "startWorkspaces"');
  assert.ok(adapterSource.includes('this.managed("fleetStartRunning", {})'), 'the adapter does not send "fleetStartRunning"');
});

test("ProjectList reads the held buttons from heldButtons", () => {
  assert.ok(listSource.includes("heldButtons("), "ProjectList does not call heldButtons(");
  const at = listSource.indexOf("{labels.deployButton}");
  assert.notEqual(at, -1, "the Deploy-to-agents button is not in ProjectList");
  const markup = listSource.slice(listSource.lastIndexOf("<button", at), at);
  assert.match(markup, /disabled=\{[^}]*held\.deploy/, "the Deploy-to-agents button is not held by held.deploy");
});

test("the workspace row reads the wait of its waiting project", () => {
  assert.ok(listSource.includes("phaseWord(workspace.phase, workspace.wait)"), "the workspace row does not pass its wait to phaseWord");
  assert.ok(listSource.includes("workspaceWait("), "ProjectList does not call workspaceWait(");
  assert.ok(!listSource.includes("workspace.detail"), "the workspace row still reads the detail text");
});

test("the project row reads the wait of its own status", () => {
  assert.ok(listSource.includes("phaseWord(status?.phase, status)"), "the project row does not pass its status to phaseWord");
  assert.ok(!/phaseWord\(status\?\.phase, status\?\.detail\)/.test(listSource), "the project row still reads the detail text");
  const start = typesSource.indexOf("export interface RuntimeStatusRecord");
  assert.notEqual(start, -1, "RuntimeStatusRecord is not in types.ts");
  const record = typesSource.slice(start, typesSource.indexOf("\n}", start));
  for (const field of ["waitingFor", "secondsLeft", "waitLimitSecs"]) {
    assert.ok(record.includes(field), `RuntimeStatusRecord does not declare ${field}`);
  }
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
  assert.equal(starting.other, false, "the other buttons (Add project, settings, field view, Seats, Workflow) are not held while a start runs");
  assert.equal(starting.listEdit, true, "Delete, Move and Rename are held while a start runs");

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

test("the page's buttons read the holds the main's reading names", () => {
  assert.doesNotMatch(pageSource, /isBusy \|\|/, "App.svelte still writes isBusy || by hand");
  assert.doesNotMatch(pageSource, /startBusy \|\|/, "App.svelte still writes startBusy || by hand");
  const list = pageSource.indexOf("<WorkspaceList");
  assert.notEqual(list, -1, "WorkspaceList is not in App.svelte");
  assert.match(pageSource.slice(list, list + 200), /disabled=\{held\.listEdit\}/, "WorkspaceList is not given held.listEdit");
  for (const tag of ["<SeatsView", "<WorkflowView"]) {
    const at = pageSource.indexOf(tag);
    assert.notEqual(at, -1, `${tag} is not in App.svelte`);
    assert.match(pageSource.slice(at, at + 200), /disabled=\{held\.other \|\| held\.deploy\}/, `${tag} is not given held.other || held.deploy`);
  }
});

test("the workspace list holds only Rename, Delete and the context menu while a start runs", () => {
  assert.match(workspaceButtonAround("on:click={() => onSelect(ws.name)}"), /disabled=\{navDisabled\}/, "the workspace row's select button is not held by navDisabled");
  assert.doesNotMatch(workspaceButtonAround("on:click={() => onSelect(ws.name)}"), /disabled=\{disabled\}/, "the workspace row's select button is still held by disabled");
  assert.match(workspaceButtonAround("on:click={startCreate}"), /disabled=\{navDisabled\}/, '"+ New workspace" is not held by navDisabled');
  assert.doesNotMatch(workspaceButtonAround("on:click={startCreate}"), /disabled=\{disabled\}/, '"+ New workspace" is still held by disabled');
  assert.match(workspaceButtonAround("on:click|stopPropagation={() => promptRename(ws.name)}"), /disabled=\{disabled\}/, "Rename is not held by disabled");
  assert.match(workspaceButtonAround("on:click|stopPropagation={() => confirmDelete(ws.name, ws.count)}"), /disabled=\{disabled \|\| ws\.live > 0\}/, "Delete is not held by disabled");
  assert.match(workspaceListSource, /export let navDisabled = false;/, "WorkspaceList does not declare navDisabled");
  const list = pageSource.indexOf("<WorkspaceList");
  assert.notEqual(list, -1, "WorkspaceList is not in App.svelte");
  const window = pageSource.slice(list, list + 200);
  assert.match(window, /navDisabled=\{held\.other\}/, "WorkspaceList is not given navDisabled=held.other");
  assert.doesNotMatch(window, /navDisabled=\{held\.listEdit\}/, "WorkspaceList is given navDisabled=held.listEdit");
  assert.match(window, /disabled=\{held\.listEdit\}/, "WorkspaceList is not given disabled=held.listEdit");
  assert.match(functionAny(workspaceListSource, "openWorkspaceContextMenu"), /if \(disabled\) return;/, "the context menu does not return on disabled");
});

test("the workspace row's Stop and Start read their own holds", () => {
  assert.match(elementAround("on:click={() => stopWorkspace("), /disabled=\{held\.stop\}/, "the workspace row's Stop is not held by held.stop");
  assert.match(elementAround("on:click={() => startWorkspace("), /disabled=\{held\.start\}/, "the workspace row's Start is not held by held.start");
});

// Guards checked, by label or aria-label:
//   context menu: "Rename project", "Move to workspace…", "Rename workspace", "Delete project", "Delete workspace"
//   bulk Move: its button, its destination select, its new-name input, its Apply and Cancel
//   workspace rename pencil (aria-label "Rename workspace <name>")
//   project row Move dropdown: its select, its new-name input, Save and Cancel
//   project row drag (draggable)
test("Delete, Move and Rename read held.listEdit", () => {
  for (const needle of [
    'label: "Rename project"',
    'label: "Move to workspace…"',
    'label: "Rename workspace"',
    'label: projectWorkspaceLive ? "Delete project',
    'label: workspaceRuns ? "Delete workspace',
  ]) {
    assert.match(entryAround(needle), /held\.listEdit/, `${needle} is not guarded by held.listEdit`);
  }
  for (const needle of [
    'title="Move every selected project to a chosen workspace"',
    "bind:value={bulkMoveSelection}",
    "bind:value={bulkMoveNewName}",
    "on:click={bulkMoveCommit}",
    "on:click={() => (bulkMoveOpen = false)}",
    "aria-label={`Rename workspace ${workspace.name}`}",
    "bind:value={moveSelection}",
    "bind:value={moveNewName}",
    "on:click={() => commitMove(project)}",
    "on:click={cancelMove}",
  ]) {
    assert.match(elementAround(needle), /disabled=\{held\.listEdit\}/, `${needle} is not held by held.listEdit`);
  }
  assert.ok(listSource.includes("draggable={!held.listEdit}"), "the project row's drag is not guarded by held.listEdit");
});
