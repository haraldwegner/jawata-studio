// Run with `npm test`. Review 2026-11-26: a login that failed while the person was on another page was said to nobody.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createLoginFailures } from "./loginFailures.ts";

test("a failure that arrives while nothing shows the page is kept until it is taken, once", () => {
  const failures = createLoginFailures();
  failures.failed({ brain: "cursor", why: "exit status 1" });
  assert.deepEqual(failures.take(), [{ brain: "cursor", why: "exit status 1" }]);
  assert.deepEqual(failures.take(), []);
});

test("a page that is showing is told at once, and one that has gone is not", () => {
  const failures = createLoginFailures();
  let told = 0;
  const stop = failures.onFailure(() => told++);
  failures.failed({ brain: "a", why: "x" });
  stop();
  failures.failed({ brain: "a", why: "y" });
  assert.equal(told, 1);
  assert.deepEqual(failures.take(), [{ brain: "a", why: "y" }], "the later failure of a brain replaces the earlier");
});

test("the app hears the event and the Seats page takes what it heard", () => {
  const source = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
  assert.match(source("../App.svelte"), /listen<LoginFailure>\(LOGIN_FAILED_EVENT[\s\S]{0,120}loginFailures\.failed/);
  assert.match(source("./components/SeatsView.svelte"), /loginFailures\.take\(\)/);
  assert.match(source("./components/SeatsView.svelte"), /loginFailures\.onFailure/);
});
