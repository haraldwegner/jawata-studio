// Run alone with `node --experimental-strip-types --no-warnings --test src/lib/sprintReleaseAdvice.test.mjs`.
// Pins the Phase B text of skills/sprint.md against the release-advice clauses of
// ARCHITECTURE-28i.md, section D4 (release stages in the record). Sprint 28i step 1.10.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const raw = readFileSync(new URL("../../commands/sprint.md", import.meta.url), "utf8");
// The skill wraps its lines, so every comparison is made on whitespace-folded text.
const fold = (s) => s.replace(/\s+/g, " ");

/** Phase B, from its level-2 heading to the next level-2 heading, folded. */
function phaseB() {
  const start = raw.indexOf("\n## Phase B");
  assert.notEqual(start, -1, "the Phase B heading is in the skill");
  const end = raw.indexOf("\n## ", start + 1);
  return fold(raw.slice(start, end === -1 ? undefined : end));
}

/** The release subsection: from its heading to the NO AUDIT ROUND paragraph. Empty when absent. */
function releaseSection() {
  const b = phaseB();
  const start = b.indexOf("### The release recommendation per stage (binding)");
  if (start === -1) return "";
  const end = b.indexOf("**NO AUDIT ROUND", start);
  return b.slice(start, end === -1 ? undefined : end);
}

/** Every phrase must appear in the section, each named in the failure message. */
function pinned(section, phrases) {
  for (const phrase of phrases) assert.ok(section.includes(phrase), `missing from Phase B: ${phrase}`);
}

test("(1) every stage declares RELEASE: yes or no with a one-sentence reason, next to DEPENDS ON and RESOURCE", () => {
  pinned(releaseSection(), [
    "Declare every stage `RELEASE: yes` or `RELEASE: no` with a one-sentence reason, next to `DEPENDS ON` and `RESOURCE`."
  ]);
});

test("(2) a release the user asks for during planning is taken as his request, quoted in his words, and recorded as yes", () => {
  pinned(releaseSection(), [
    "A release he asks for during planning is his request: quote his words and record it as `RELEASE: yes`."
  ]);
});

test("(3) the plan always ends with a release stage that cannot be removed", () => {
  pinned(releaseSection(), [
    "End the plan with a release stage that cannot be removed: a sprint always ends in a release."
  ]);
});

test("(4) the planning agent enters each stage into the record through project stage add, with the advice, unmarked", () => {
  pinned(releaseSection(), [
    "Enter each stage into the record with `project stage add`, with the advice. The stages enter unmarked.",
    "Its arguments are: the new stage's id, the stage it follows, a title, its origin, and the advice (yes or no, with the reason).",
    "The engine's `project` tool description names the exact parameters at run time."
  ]);
});

test("(5) the advice is a recommendation and never his choice: only his plan approval in the view makes it his choice, and the planning agent never sets release", () => {
  pinned(releaseSection(), [
    "The advice is a recommendation, never his choice.",
    "Only his plan approval in the view turns the advice into his choice; never set `release` yourself."
  ]);
});

test("(6) the record, not the plan's prose, is what the approval reads, and the prose is not parsed", () => {
  pinned(releaseSection(), [
    "The approval reads the record, not the plan's prose: the prose is not parsed."
  ]);
});

test("(7) the management summary of section 1 names the release recommendation per stage", () => {
  const b = phaseB();
  const start = b.indexOf("MANAGEMENT SUMMARY");
  assert.notEqual(start, -1, "the section 1 management summary is in Phase B");
  const end = b.indexOf("**NO risk section", start);
  const section1 = b.slice(start, end === -1 ? undefined : end);
  assert.ok(
    section1.includes("names the release recommendation per stage"),
    "section 1 does not name the release recommendation per stage"
  );
});
