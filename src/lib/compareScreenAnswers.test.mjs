import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compareAnswers, synthesizeAnswers } from '../../build/compare-screen-answers.mjs';
import * as comparer from '../../build/compare-screen-answers.mjs';

// The manager calls that destroy data or end processes: never run live, skipped with this reason.
const DESTRUCTIVE_REASON = 'destroys data or ends processes; no recorded fixture; run only by its own test';
const DESTRUCTIVE = [
  'deleteWorkspace', 'deleteProject', 'deleteAllProjects', 'cleanLogs', 'cleanWorkspaces', 'cleanGeneratedData',
  'forgetEclipseWorkspace', 'stopRuntime', 'deployToAgents', 'deploySeats', 'redetectMcpClientPaths',
];

// A small in-test fixture map: call name -> recorded entry, as loadFixtures makes it.
const FIXTURES = {
  conversationBrains: {
    source: 'engine',
    inputs: {},
    shape: 'array',
    rowKeys: ['id', 'label', 'ready', 'install'],
  },
  seatsView: {
    source: 'engine',
    inputs: { held: {} },
    shape: 'object',
    topKeys: ['seats', 'errors', 'refusals'],
    rowKeys: ['name', 'command', 'purpose', 'on'],
  },
  knowledgeStatus: {
    source: 'studio',
    inputs: {},
    answer: { mode: 'file', stats: { entries: 12, quality: { open: 0 } } },
  },
};

function answerFor(name, answer) {
  return { source: FIXTURES[name].source, ok: true, answer };
}

test('answers synthesized from the fixtures compare EQUAL for every recorded call', () => {
  const answers = synthesizeAnswers(FIXTURES);
  const result = compareAnswers(FIXTURES, answers, {});
  for (const name of Object.keys(FIXTURES)) {
    const row = result.results.find((r) => r.call === name);
    assert.equal(row?.status, 'EQUAL', `call ${name} is ${row?.status}: ${JSON.stringify(row)}`);
  }
  assert.equal(result.counts.equal, Object.keys(FIXTURES).length);
  assert.equal(result.ok, true);
});

test('an answer with one row key dropped is a DIFF that names the call and the key', () => {
  const answers = synthesizeAnswers(FIXTURES);
  const row = answers.seatsView.answer.seats[0];
  delete row.purpose;
  const result = compareAnswers(FIXTURES, answers, {});
  const diff = result.results.find((r) => r.call === 'seatsView');
  assert.equal(diff.status, 'DIFF');
  assert.ok(diff.problems.some((p) => p.includes('seatsView') || p.includes('purpose')), JSON.stringify(diff.problems));
  assert.ok(diff.problems.some((p) => p.includes('seats[].purpose')), `no problem names seats[].purpose: ${diff.problems}`);
  assert.equal(result.ok, false);
});

test('an answer with one extra key is a DIFF that names the extra key', () => {
  const answers = synthesizeAnswers(FIXTURES);
  answers.seatsView.answer.surprise = 1;
  const result = compareAnswers(FIXTURES, answers, {});
  const diff = result.results.find((r) => r.call === 'seatsView');
  assert.equal(diff.status, 'DIFF');
  assert.ok(diff.problems.some((p) => p.includes('surprise')), `no problem names surprise: ${diff.problems}`);
});

test('a call answered with no recorded fixture is NO_FIXTURE and is not counted as equal', () => {
  const answers = synthesizeAnswers(FIXTURES);
  answers.unrecordedCall = { source: 'engine', ok: true, answer: { anything: true } };
  const result = compareAnswers(FIXTURES, answers, {});
  const row = result.results.find((r) => r.call === 'unrecordedCall');
  assert.equal(row.status, 'NO_FIXTURE');
  assert.equal(result.counts.equal, Object.keys(FIXTURES).length);
  assert.equal(result.counts.noFixture, 1);
});

test('a fixture call with no answer is MISSING and the exit is non-zero', () => {
  const answers = synthesizeAnswers(FIXTURES);
  delete answers.knowledgeStatus;
  const result = compareAnswers(FIXTURES, answers, {});
  const row = result.results.find((r) => r.call === 'knowledgeStatus');
  assert.equal(row.status, 'MISSING');
  assert.equal(result.counts.missing, 1);
  assert.equal(result.ok, false);
});

test('a skipped call is SKIPPED with its reason and is not counted as equal', () => {
  const answers = synthesizeAnswers(FIXTURES);
  answers.seatsView = { source: 'engine', ok: false, skipped: 'fetches a release over the network' };
  const result = compareAnswers(FIXTURES, answers, {});
  const row = result.results.find((r) => r.call === 'seatsView');
  assert.equal(row.status, 'SKIPPED');
  assert.equal(row.reason, 'fetches a release over the network');
  assert.equal(result.counts.skipped, 1);
  assert.equal(result.counts.equal, Object.keys(FIXTURES).length - 1);
});

test('an error answer is ERROR and the exit is non-zero', () => {
  const answers = synthesizeAnswers(FIXTURES);
  answers.conversationBrains = { source: 'engine', ok: false, error: 'the call timed out' };
  const result = compareAnswers(FIXTURES, answers, {});
  const row = result.results.find((r) => r.call === 'conversationBrains');
  assert.equal(row.status, 'ERROR');
  assert.equal(row.message, 'the call timed out');
  assert.equal(result.counts.error, 1);
  assert.equal(result.ok, false);
});

test('the destructive manager calls are SKIPPED with their reason even when answered, and not counted as equal', () => {
  const answers = synthesizeAnswers(FIXTURES);
  for (const name of DESTRUCTIVE) answers[name] = { source: 'studio', ok: true, answer: { done: true } };
  const result = compareAnswers(FIXTURES, answers, {});
  for (const name of DESTRUCTIVE) {
    const row = result.results.find((r) => r.call === name);
    assert.equal(row?.status, 'SKIPPED', `call ${name} is ${row?.status}: ${JSON.stringify(row)}`);
    assert.equal(row.reason, DESTRUCTIVE_REASON, `call ${name} has reason ${row.reason}`);
  }
  assert.equal(result.counts.skipped, DESTRUCTIVE.length);
  assert.equal(result.counts.equal, Object.keys(FIXTURES).length);
});

test('the skipped table holds exactly 16 calls: the 5 not run and the 11 destructive ones', () => {
  const table = comparer.SKIPPED_CALLS ?? new Map();
  assert.equal(table.size, 16);
  for (const name of DESTRUCTIVE) {
    assert.equal(table.has(name), true, `${name} is not in the skipped table`);
  }
});

test('a host-only key named in the options is ignored on both sides', () => {
  const fixtures = {
    knowledgeStatus: { source: 'studio', inputs: {}, answer: { mode: 'file', hostThing: 'x' } },
  };
  const answers = {
    knowledgeStatus: { source: 'studio', ok: true, answer: { mode: 'file', hostThing: 'y' } },
  };
  const result = compareAnswers(fixtures, answers, { hostOnly: ['hostThing'] });
  assert.equal(result.results[0].status, 'EQUAL', JSON.stringify(result.results[0]));
  assert.equal(result.ok, true);
});
