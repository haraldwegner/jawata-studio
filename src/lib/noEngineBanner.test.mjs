// Run with `npm test`. With no engine running, the Screens view does not show the internal "the studio door was not found" failure as an error banner; any other failure still shows.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { visibleError, isNoEngineError } from "./noEngineBanner.ts";

test("the not-found failure of a port call is not shown as the error banner", () => {
  assert.equal(visibleError("getDashboard: the studio door was not found"), undefined);
});

test("any other failure, such as a refused key, is shown as it is", () => {
  assert.equal(visibleError("getDashboard: the studio door refused the key"), "getDashboard: the studio door refused the key");
});

test("no message, or an empty one, shows no banner", () => {
  assert.equal(visibleError(undefined), undefined);
  assert.equal(visibleError(""), undefined);
});

test("only a message that names the not-found failure is the no-engine fact", () => {
  assert.equal(isNoEngineError("javaStatus: the studio door was not found"), true);
  assert.equal(isNoEngineError("something else"), false);
});

test("the Screens page shows its error banner only through visibleError", () => {
  const app = readFileSync(fileURLToPath(new URL("../App.svelte", import.meta.url)), "utf8");
  assert.ok(app.includes("visibleError("), "App.svelte must call visibleError");
  assert.ok(!app.includes("<span>{$appStore.error}</span>"), "App.svelte must not show the raw error text");
});
