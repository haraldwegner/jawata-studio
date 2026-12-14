// Run with `npm test`. How the Seats page is laid out (28h D58 (g), the mockup of 2026-11-27): which group a role is in, in which order
// the groups and their roles come, and what the one warning line under a role says.
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import test from "node:test";
import { commandHint, commandShown, nameHint, needsLogin, notPassedText, seatGroups, seatWarnings, testedText, toolEntries } from "./seatLayout.ts";

const seat = (name, command = null, pipeline = false) => ({ name, command, pipeline });
const SEATS = [
  seat("ux", "/ux"), seat("test-writer", "/cover"), seat("pm", "/pm"), seat("spec-editor", null, true), seat("btw"),
  seat("observer", "/observer"), seat("developer"), seat("architect", "/refactor"), seat("main", "/main"),
  seat("chief-engineer", "/chief-engineer"), seat("tester"), seat("test-manager", "/test-manager"), seat("senior-developer"),
  seat("spec-auditor", null, true), seat("debugger", "/debug"),
];

test("toolEntries marks a category entry, leaves a plain entry plain, keeps the order, and returns nothing for an empty list", () => {
  assert.deepEqual(toolEntries(["@editors", "Edit", "rename_symbol"]), [
    { name: "@editors", category: true },
    { name: "Edit", category: false },
    { name: "rename_symbol", category: false },
  ]);
  assert.deepEqual(toolEntries([]), []);
});

test("the release manager's command shows as plain text, not as a switch, because it is not deployable", () => {
  assert.deepEqual(commandShown({ command: "/release", deployable: false }), { text: "/release", isSwitch: false });
});

test("a deployable seat's command is a switch with its own text", () => {
  assert.deepEqual(commandShown({ command: "/pm", deployable: true }), { text: "/pm", isSwitch: true });
});

test("a seat with no command, or an empty one, shows nothing, deployable or not", () => {
  assert.equal(commandShown({ command: null, deployable: true }), null);
  assert.equal(commandShown({ command: null, deployable: false }), null);
  assert.equal(commandShown({ command: "", deployable: true }), null);
  assert.equal(commandShown({ command: "", deployable: false }), null);
});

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

test("the release manager is a specialist you can call yourself and is in no other group", () => {
  const seats = [seat("main", "/main"), seat("developer"), seat("release-manager")];
  const groups = seatGroups(seats);
  const holding = groups.filter((g) => g.seats.some((s) => s.name === "release-manager")).map((g) => g.title);
  assert.deepEqual(holding, ["Specialists you can call yourself"]);
  const workers = groups.find((g) => g.title === "Workers hired by their leads");
  assert.equal(workers.seats.some((s) => s.name === "release-manager"), false);
  assert.equal(groups.flatMap((g) => g.seats).length, seats.length, "every role is in exactly one group");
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

// 28h D58 (c): the page says when a chosen compaction size may never take effect.
test("the warning line says that a compaction size may never take effect on an agent not checked to report its context", () => {
  const codex = { id: "codex", label: "Codex", writesHeldByInstruction: false };
  const claude = { id: "claude-code", label: "Claude Code", writesHeldByInstruction: false };
  const said = "Only Claude Code is checked to report how full its context is, so with Codex this compaction size may never take effect.";
  assert.deepEqual(seatWarnings(codex, true, "512k"), [said]);
  assert.deepEqual(seatWarnings(codex, true, "none"), [], "no limit asks for nothing");
  assert.deepEqual(seatWarnings(codex, true, null), [], "a conversation has no size");
  assert.deepEqual(seatWarnings(claude, true, "256k"), []);
  assert.equal(seatWarnings({ ...codex, writesHeldByInstruction: true }, false, "768k").length, 2, "both warnings");
});

// 28h-bugfixes D3: main and btw compact at their chosen size only on a program the engine describes as taking one; the page says where not.
test("the warning line says where a conversation's compaction size cannot take effect, from the engine's description of the program", () => {
  const cursor = { id: "cursor", label: "Cursor-Grok", writesHeldByInstruction: false, takesCompactionSize: false };
  const claude = { id: "claude-code", label: "Claude Code", writesHeldByInstruction: false, takesCompactionSize: true };
  const said = "Cursor-Grok takes no compaction size, so this conversation compacts where Cursor-Grok does by itself.";
  assert.deepEqual(seatWarnings(cursor, false, "256k", true), [said]);
  assert.deepEqual(seatWarnings(cursor, false, "none", true), [], "no size asks for nothing");
  assert.deepEqual(seatWarnings(claude, false, "256k", true), [], "Claude Code takes the size");
  assert.deepEqual(seatWarnings({ ...claude, takesCompactionSize: undefined }, false, "256k", true), [],
    "an engine that does not say whether the program takes one is not answered with a guess");
});

// 28h z182: the mouseovers say what is true of each role.
test("the conversation roles are not said to be hired by anyone", () => {
  assert.match(nameHint({ name: "btw", command: null, pipeline: false }), /side discussion/);
  assert.doesNotMatch(nameHint({ name: "btw", command: null, pipeline: false }), /hire/i);
  assert.doesNotMatch(commandHint({ name: "main", command: "/main", enabled: true }), /lead|hire/i);
  assert.match(commandHint({ name: "pm", command: "/pm", enabled: true }), /A lead can still hire this role/);
  assert.match(commandHint({ name: "pm", command: "/pm", enabled: false }), /^Off: \/pm/);
  assert.match(nameHint({ name: "developer", command: null, pipeline: false }), /Another role hires it/);
});

// 28h z184 and z187: the login instruction only where a login is what is missing; a cost never reads as nothing.
test("a failed test says to log in only when the program is not logged in, and a small cost is not shown as zero", () => {
  assert.equal(needsLogin({ login: "loggedIn" }), false);
  assert.equal(needsLogin({ login: "notLoggedIn" }), true);
  assert.equal(needsLogin({ login: "unknown" }), true);
  assert.equal(needsLogin(undefined), false);
  assert.equal(testedText({ answer: "ok", seconds: 2.34, modelsUsed: ["haiku"], costUsd: 0.0002 }), "Tested: answered “ok” in 2.3 s · haiku · under $0.001");
  assert.equal(testedText({ answer: "ok", seconds: 1, modelsUsed: [], costUsd: 0.012 }), "Tested: answered “ok” in 1.0 s · $0.012");
  assert.equal(testedText({ answer: "ok", seconds: 1, modelsUsed: [], costUsd: null }), "Tested: answered “ok” in 1.0 s");
});

// 28h-bugfixes 2e W20c (row 28hb-100): his pick of Fable 5.2 was refused with "Claude Code did not answer: The run did not use the chosen
// model ...". The program had answered; what failed was the model it answered on. A test that brought an answer back does not say
// "did not answer".
test("a test that answered but did not pass says so, and only one with no answer says the program did not answer", () => {
  const mismatch = "The run did not use the chosen model: the seat names Fable 5.2, the run reported claude-fable-5-1.";
  assert.equal(notPassedText({ answer: "OK", error: mismatch }, "Claude Code"), "Claude Code answered, but the test did not pass: " + mismatch);
  assert.equal(notPassedText({ answer: null, error: "not logged in" }, "Claude Code"), "Claude Code did not answer: not logged in");
  assert.equal(notPassedText({ answer: "", error: "the program ended" }, "Cursor"), "Cursor did not answer: the program ended");
  assert.equal(notPassedText({ answer: "OK", error: null }, "Cursor"), "Cursor answered, but the test did not pass.");
  assert.match(readFileSync(new URL("./components/SeatsView.svelte", import.meta.url), "utf8"), /notPassedText\(t, brainLabel\(t\.brain\)\)/,
    "the Seats page does not use the sentence");
});

test("the seat row flag is editsFiles in the type, the layout helper, the page and the mock", () => {
  const files = [
    ["src/lib/api/tauri.ts", "./api/tauri.ts"],
    ["src/lib/seatLayout.ts", "./seatLayout.ts"],
    ["src/lib/components/SeatsView.svelte", "./components/SeatsView.svelte"],
    ["build/ux-render/mock.js", "../../build/ux-render/mock.js"],
  ];
  for (const [file, rel] of files) {
    const text = readFileSync(new URL(rel, import.meta.url), "utf8");
    assert.ok(text.includes("editsFiles"), `${file} does not contain editsFiles`);
    assert.ok(!text.includes("changesCode"), `${file} still contains changesCode`);
  }
});
