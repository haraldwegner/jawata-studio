// Run with `node --experimental-strip-types --no-warnings --test src/lib/roleTexts.test.mjs`.
// M5 (plan row 1a.4): the Seats page no longer lists kept copies or offers "Use as my own text";
// the page and the Workflow page say nothing is deployed before the first deploy.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const source = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
const SEATS = "./components/SeatsView.svelte";
const WORKFLOW = "./components/WorkflowView.svelte";
const TAURI = "./api/tauri.ts";

test("the Seats page holds no kept-copy list and no Use-as-my-own button, and keeps Take the release's text", () => {
  const seats = source(SEATS);
  for (const gone of ["Use as my own text", "useAsOwn", "KEPT_COPY_HINT", "USE_AS_OWN_HINT", "view.backups", "a copy kept on"]) {
    assert.equal(seats.includes(gone), false, `SeatsView.svelte must not hold "${gone}"`);
  }
  assert.ok(seats.includes("Take the release's text"), "the button Take the release's text stays");
  assert.ok(seats.includes("takeRelease"), "the takeRelease setting stays");
});

test("the API types hold no kept copy and no useAsOwn setting", () => {
  const tauri = source(TAURI);
  for (const gone of ["useAsOwn", "KeptCopy", "backups: KeptCopy[]"]) {
    assert.equal(tauri.includes(gone), false, `tauri.ts must not hold "${gone}"`);
  }
});

test("the SeatsView and WorkflowView types both declare nothingDeployed", () => {
  const tauri = source(TAURI);
  assert.equal(tauri.split("nothingDeployed: boolean").length - 1, 2, "nothingDeployed: boolean declared in both interfaces");
});

test("the Seats and Workflow pages say nothing is deployed yet before the first deploy", () => {
  for (const path of [SEATS, WORKFLOW]) {
    const text = source(path);
    assert.ok(text.includes("view.nothingDeployed"), `${path} must read view.nothingDeployed`);
    assert.ok(text.includes("Nothing is deployed yet"), `${path} must say "Nothing is deployed yet"`);
  }
});
