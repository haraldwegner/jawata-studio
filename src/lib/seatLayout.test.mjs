// Run with `npm test`. How the Seats page is laid out (28h D58 (g), the mockup of 2026-11-27): which group a role is in, in which order
// the groups and their roles come, and what the one warning line under a role says.
import assert from "node:assert/strict";
import test from "node:test";
import { seatGroups, seatWarnings } from "./seatLayout.ts";

const seat = (name, command = null, pipeline = false) => ({ name, command, pipeline });
const SEATS = [
  seat("ux", "/ux"), seat("test-writer", "/cover"), seat("pm", "/pm"), seat("spec-editor", null, true), seat("btw"),
  seat("observer", "/observer"), seat("developer"), seat("architect", "/refactor"), seat("main", "/main"),
  seat("chief-engineer", "/chief-engineer"), seat("tester"), seat("test-manager", "/test-manager"), seat("senior-developer"),
  seat("spec-auditor", null, true), seat("debugger", "/debug"),
];

test("the groups come in the decided order, specialists before workers, each with its roles in order", () => {
  assert.deepEqual(
    seatGroups(SEATS).map((g) => [g.title, g.seats.map((s) => s.name)]),
    [
      ["Who you talk to", ["main", "btw"]],
      ["Leads", ["pm", "chief-engineer", "test-manager"]],
      ["Specialists you can call yourself", ["architect", "debugger", "ux"]],
      ["Workers hired by their leads", ["developer", "senior-developer", "test-writer", "tester"]],
      ["Watches the workers", ["observer"]],
      ["Inside /sprint", ["spec-auditor", "spec-editor"]],
    ],
  );
});

test("a group with no role is left out, and every role is in exactly one group", () => {
  const groups = seatGroups([seat("main"), seat("ux", "/ux")]);
  assert.deepEqual(groups.map((g) => g.title), ["Who you talk to", "Specialists you can call yourself"]);
  assert.equal(seatGroups(SEATS).flatMap((g) => g.seats).length, SEATS.length);
  assert.ok(groups.every((g) => g.hint.length > 0), "each group says what it is, on its heading's mouseover");
});

test("the warning line says that an agent cannot be restricted from writing, only for a role that must not write", () => {
  const cursor = { label: "Cursor-Grok", writesHeldByInstruction: true };
  assert.deepEqual(seatWarnings(cursor, false), ["Cursor-Grok cannot be restricted from writing."]);
  assert.deepEqual(seatWarnings(cursor, true), [], "writing is this role's job");
  assert.deepEqual(seatWarnings({ label: "Claude Code", writesHeldByInstruction: false }, false), []);
  assert.deepEqual(seatWarnings(undefined, false), [], "an agent this machine says nothing about is not warned about");
});
