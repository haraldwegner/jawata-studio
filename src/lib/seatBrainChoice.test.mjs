// Run with `npm test`. Which listed model a seat's saved model stands for, so the Brain list picks it instead of adding a line that says the
// choice is not available (his words, 2026-11-17: it "shouldn't show not available on this machine, but pick a model").
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { listedModel, selectedValue, settleBrainChoice } from "./seatBrainChoice.ts";

const CLAUDE = ["Opus 5.5", "Fable 5.2", "Sonnet 5.5", "Haiku 5.5", "Fable 5.1", "Haiku 4.5", "Sonnet 5", "Opus 5", "Sonnet 4.6"];

test("a saved name the brain lists stands for itself, whatever its letter case", () => {
  assert.equal(listedModel(CLAUDE, "Sonnet 5.5"), "Sonnet 5.5");
  assert.equal(listedModel(CLAUDE, "  sonnet 5 "), "Sonnet 5");
});

test("the short alias a brain's own command line takes stands for the first model of that family in the list", () => {
  assert.equal(listedModel(CLAUDE, "sonnet"), "Sonnet 5.5", "the list is the brain's, newest first: the first Sonnet is the one to pick");
  assert.equal(listedModel(CLAUDE, "haiku"), "Haiku 5.5");
  assert.equal(listedModel(CLAUDE, "opus"), "Opus 5.5");
});

test("a name nothing in the list stands for, and an empty list, match nothing", () => {
  assert.equal(listedModel(CLAUDE, "claude-sonnet-5"), null);
  assert.equal(listedModel(CLAUDE, "gpt-9"), null);
  assert.equal(listedModel([], "sonnet"), null);
  assert.equal(listedModel(undefined, "sonnet"), null);
  assert.equal(listedModel(CLAUDE, null), null);
  assert.equal(listedModel(CLAUDE, ""), null);
});

test("the alias is a whole word: 'son' does not pick Sonnet", () => {
  assert.equal(listedModel(CLAUDE, "son"), null);
});

test("the select holds the listed model for a saved alias, and the brain's own default when nothing in the list matches", () => {
  assert.equal(selectedValue("claude-code", "sonnet", CLAUDE), "claude-code|Sonnet 5.5");
  assert.equal(selectedValue("claude-code", "Sonnet 5.5", CLAUDE), "claude-code|Sonnet 5.5");
  assert.equal(selectedValue("claude-code", "claude-sonnet-5", CLAUDE), "claude-code|");
  assert.equal(selectedValue("claude-code", null, CLAUDE), "claude-code|");
  assert.equal(selectedValue("cursor", "grok-4.5", undefined), "cursor|grok-4.5", "a brain whose list is not known yet keeps the saved value, as it is");
});

// A stand-in engine: `save` answers the engine's sentence and records nothing when it refuses, and records the choice and answers "" when not.
const standIn = (refuse, chosen) => {
  const stored = [];
  let asked = 0;
  return {
    stored,
    get asked() { return asked; },
    save: async () => {
      asked += 1;
      if (refuse) return "the engine refuses this brain";
      stored.push(chosen);
      return "";
    },
  };
};

test("settleBrainChoice: when the engine refuses, the select goes back to the saved value, the error is the engine's sentence, and nothing is stored", async () => {
  const engine = standIn(true, "claude-code|Opus 5.5");
  const outcome = await settleBrainChoice({ saved: "claude-code|sonnet", chosen: "claude-code|Opus 5.5", test: async () => ({ ok: true }), save: engine.save });
  assert.equal(outcome.selected, "claude-code|sonnet");
  assert.equal(outcome.error, "the engine refuses this brain");
  assert.deepEqual(engine.stored, []);
});

test("settleBrainChoice: when the engine saves, the select holds the chosen value, the error is empty, and exactly one choice is stored", async () => {
  const engine = standIn(false, "claude-code|Opus 5.5");
  const outcome = await settleBrainChoice({ saved: "claude-code|sonnet", chosen: "claude-code|Opus 5.5", test: async () => ({ ok: true }), save: engine.save });
  assert.equal(outcome.selected, "claude-code|Opus 5.5");
  assert.equal(outcome.error, "");
  assert.deepEqual(engine.stored, ["claude-code|Opus 5.5"]);
});

test("settleBrainChoice: when the one-word test answers not ok, save is never asked, the select keeps the saved value, and the test's answer is shown", async () => {
  const engine = standIn(false, "claude-code|Opus 5.5");
  const answer = { ok: false, sentence: "no answer" };
  const outcome = await settleBrainChoice({ saved: "claude-code|sonnet", chosen: "claude-code|Opus 5.5", test: async () => answer, save: engine.save });
  assert.equal(engine.asked, 0);
  assert.deepEqual(engine.stored, []);
  assert.equal(outcome.selected, "claude-code|sonnet");
  assert.equal(outcome.error, "");
  assert.deepEqual(outcome.tested, answer);
});

test("settleBrainChoice: when the one-word test rejects, save is never asked, the select keeps the saved value, the error is the rejection's text, and tested is null", async () => {
  const engine = standIn(false, "claude-code|Opus 5.5");
  const outcome = await settleBrainChoice({ saved: "claude-code|sonnet", chosen: "claude-code|Opus 5.5", test: async () => { throw new Error("probe broke"); }, save: engine.save });
  assert.equal(engine.asked, 0);
  assert.equal(outcome.selected, "claude-code|sonnet");
  assert.equal(outcome.error, String(new Error("probe broke")));
  assert.equal(outcome.tested, null);
});

test("the Seats page settles a brain choice through settleBrainChoice and puts the selected value back into the select", () => {
  const page = readFileSync(new URL("./components/SeatsView.svelte", import.meta.url), "utf8");
  assert.match(page, /settleBrainChoice\(/);
  assert.match(page, /import \{[^}]*settleBrainChoice[^}]*\} from "\.\.\/seatBrainChoice"/);
  assert.match(page, /async function apply\(seat: SeatRow, change: SeatChange\): Promise<string>/);
  assert.ok(page.includes("select.value = outcome.selected"));
});
