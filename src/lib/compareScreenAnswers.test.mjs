import { test } from 'node:test';
import assert from 'node:assert/strict';
import { compareAnswers, synthesizeAnswers, loadFixtures } from '../../build/compare-screen-answers.mjs';
import * as comparer from '../../build/compare-screen-answers.mjs';
import { mkdtempSync, mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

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

test('a manager-owned call the engine does not answer is NO_FIXTURE, never DIFF, even when the fixture holds an old entry', () => {
  const fixtures = { resolutionStatus: { source: 'studio', inputs: {}, answer: { workspace: 'w', url: 'u' } } };
  const answers = { resolutionStatus: { source: 'studio', ok: true, answer: { ok: true } } };
  const managed = compareAnswers(fixtures, answers, { managerOnly: ['resolutionStatus'] });
  const row = managed.results.find((r) => r.call === 'resolutionStatus');
  assert.equal(row.status, 'NO_FIXTURE', `with managerOnly the row is ${row.status}`);
  assert.equal(managed.counts.diff, 0);
  assert.equal(managed.counts.noFixture, 1);
  assert.equal(managed.ok, true);
  const control = compareAnswers(fixtures, answers, {});
  assert.equal(control.results.find((r) => r.call === 'resolutionStatus').status, 'DIFF', 'without managerOnly the same call is DIFF');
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

// --- values: the comparison of the VALUES of two answers files (the studio's and the Eclipse side's) ---
const SCRIPT = fileURLToPath(new URL('../../build/compare-screen-answers.mjs', import.meta.url));

function runCli(args) {
  return spawnSync(process.execPath, ['--experimental-strip-types', '--no-warnings', SCRIPT, ...args], { encoding: 'utf8' });
}

function tempFolder() {
  return mkdtempSync(join(tmpdir(), 'values-test-'));
}

test('values: two answers files with identical ok answers give one VALUEEQUAL per call, no difference and ok', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  const result = comparer.compareValues(studio, other, {});
  for (const name of Object.keys(FIXTURES)) {
    const row = result.results.find((r) => r.call === name);
    assert.equal(row?.status, 'VALUEEQUAL', `call ${name} is ${row?.status}: ${JSON.stringify(row)}`);
  }
  assert.equal(result.counts.valueEqual, Object.keys(FIXTURES).length);
  assert.equal(result.counts.valueDiff, 0);
  assert.equal(result.ok, true);
});

test('values: one differing leaf value is one VALUEDIFF row naming the call, the dot path and both values, and ok is false', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  other.knowledgeStatus.answer.stats.entries = 13;
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'knowledgeStatus');
  assert.equal(row.status, 'VALUEDIFF', JSON.stringify(row));
  assert.equal(row.path, 'stats.entries');
  assert.equal(row.studio, 12);
  assert.equal(row.other, 13);
  assert.equal(result.counts.valueDiff, 1);
  assert.equal(result.ok, false);
});

test('values: a differing value under durationMs is not a difference', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.durationMs = 5;
  other.knowledgeStatus.answer.durationMs = 9;
  const result = comparer.compareValues(studio, other, {});
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
  assert.equal(result.ok, true);
});

test('values: two answers that differ only in slowAboveMillis give exactly one VALUEDIFF row with both numbers, and ok is false', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.slowAboveMillis = 100;
  other.knowledgeStatus.answer.slowAboveMillis = 250;
  const result = comparer.compareValues(studio, other, {});
  const rows = result.results.filter((r) => r.call === 'knowledgeStatus' && r.status === 'VALUEDIFF');
  assert.equal(rows.length, 1, JSON.stringify(result.results));
  assert.match(rows[0].path, /slowAboveMillis$/);
  assert.equal(rows[0].studio, 100);
  assert.equal(rows[0].other, 250);
  assert.equal(result.counts.valueDiff, 1);
  assert.equal(result.ok, false);
});

test('values: a differing value under a host-only key named in the options is not a difference', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.hostThing = 'x';
  other.knowledgeStatus.answer.hostThing = 'y';
  const result = comparer.compareValues(studio, other, { hostOnly: ['hostThing'] });
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
  assert.equal(result.ok, true);
});

test('values: a differing string beginning with /tmp/ on both sides is not a difference', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.path = '/tmp/a-scratch-one';
  other.knowledgeStatus.answer.path = '/tmp/b-scratch-two';
  const result = comparer.compareValues(studio, other, {});
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
  assert.equal(result.ok, true);
});

test('values: a call not ok on either side is VALUESKIP with a reason and is never counted as equal', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.conversationBrains = { source: 'engine', ok: false, error: 'the call timed out' };
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'conversationBrains');
  assert.equal(row.status, 'VALUESKIP', JSON.stringify(row));
  assert.ok(typeof row.reason === 'string' && row.reason.length > 0, `no reason: ${JSON.stringify(row)}`);
  assert.equal(result.counts.valueEqual, Object.keys(FIXTURES).length - 1);
});

test('values: a call in the skipped table is VALUESKIP and never counted as equal', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.deleteWorkspace = { source: 'studio', ok: true, answer: { done: true } };
  other.deleteWorkspace = { source: 'studio', ok: true, answer: { done: true } };
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'deleteWorkspace');
  assert.equal(row.status, 'VALUESKIP', JSON.stringify(row));
  assert.equal(result.counts.valueEqual, Object.keys(FIXTURES).length);
});

test('values: a call present on only one side is VALUESKIP and never counted as equal', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.onlyHere = { source: 'engine', ok: true, answer: { anything: true } };
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'onlyHere');
  assert.equal(row.status, 'VALUESKIP', JSON.stringify(row));
  assert.equal(result.counts.valueEqual, Object.keys(FIXTURES).length);
});

test('values: the command line prints VALUEDIFF and exits 1 for differing files, 0 for identical files, 2 for a wrong pair', () => {
  const folder = tempFolder();
  const fixtures = join(folder, 'fixtures');
  mkdirSync(fixtures);
  const a = join(folder, 'studio.json');
  const b = join(folder, 'other.json');
  const same = join(folder, 'same.json');
  const one = (entries) => ({ knowledgeStatus: { source: 'studio', ok: true, answer: { mode: 'file', stats: { entries } } } });
  writeFileSync(a, JSON.stringify(one(12)));
  writeFileSync(b, JSON.stringify(one(13)));
  writeFileSync(same, JSON.stringify(one(12)));

  const diff = runCli(['--fixtures', fixtures, '--answers', a, '--other', b, '--values']);
  assert.equal(diff.status, 1, `stderr: ${diff.stderr}`);
  assert.ok(diff.stdout.split('\n').some((line) => line.startsWith('VALUEDIFF knowledgeStatus stats.entries')), diff.stdout);
  assert.ok(diff.stdout.trimEnd().split('\n').pop().endsWith(' valuediff=1 valueskip=0 valueequal=0 valuestate=0'), diff.stdout);

  const equal = runCli(['--fixtures', fixtures, '--answers', a, '--other', same, '--values']);
  assert.equal(equal.status, 0, `stdout: ${equal.stdout} stderr: ${equal.stderr}`);

  assert.equal(runCli(['--fixtures', fixtures, '--answers', a, '--values']).status, 2);
  assert.equal(runCli(['--fixtures', fixtures, '--answers', a, '--other', b]).status, 2);
});

test('values: a studio answer whose only key is ok is compared by the value of that key, so it is VALUEEQUAL and ok', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer = { ok: { a: 1 } };
  other.knowledgeStatus.answer = { a: 1 };
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'knowledgeStatus');
  assert.equal(row.status, 'VALUEEQUAL', JSON.stringify(row));
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
  assert.equal(result.ok, true);
});

test('values: a studio answer with ok and another key is left as it is, so it gives a VALUEDIFF and ok is false', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer = { ok: { a: 1 }, x: 2 };
  other.knowledgeStatus.answer = { a: 1 };
  const result = comparer.compareValues(studio, other, {});
  const rows = result.results.filter((r) => r.call === 'knowledgeStatus' && r.status === 'VALUEDIFF');
  assert.ok(rows.length >= 1, JSON.stringify(result.results));
  assert.equal(result.ok, false);
});

test('values: the ok unwrap is for the studio side only, so a bare studio answer against a wrapped other side is a VALUEDIFF', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer = { a: 1 };
  other.knowledgeStatus.answer = { ok: { a: 1 } };
  const result = comparer.compareValues(studio, other, {});
  const rows = result.results.filter((r) => r.call === 'knowledgeStatus' && r.status === 'VALUEDIFF');
  assert.ok(rows.length >= 1, JSON.stringify(result.results));
});

test('values: a leaf named by --state-fields is one VALUESTATE row with both numbers, not a VALUEDIFF, and ok stays true', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  other.knowledgeStatus.answer.stats.entries = 13;
  const result = comparer.compareValues(studio, other, { stateFields: ['knowledgeStatus:stats.entries'] });
  const rows = result.results.filter((r) => r.call === 'knowledgeStatus');
  assert.equal(rows.length, 1, JSON.stringify(rows));
  assert.equal(rows[0].status, 'VALUESTATE', JSON.stringify(rows[0]));
  assert.equal(rows[0].path, 'stats.entries');
  assert.equal(rows[0].studio, 12);
  assert.equal(rows[0].other, 13);
  assert.equal(result.counts.valueState, 1);
  assert.equal(result.counts.valueDiff, 0);
  assert.equal(result.ok, true);
  assert.ok(!result.results.some((r) => r.call === 'knowledgeStatus' && r.status === 'VALUEEQUAL'), 'the call is counted as VALUEEQUAL');
});

test('values: a differing leaf at a path not listed in --state-fields stays a VALUEDIFF beside the VALUESTATE row', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  other.knowledgeStatus.answer.stats.entries = 13;
  other.knowledgeStatus.answer.stats.quality.open = 1;
  const result = comparer.compareValues(studio, other, { stateFields: ['knowledgeStatus:stats.entries'] });
  const state = result.results.filter((r) => r.status === 'VALUESTATE');
  const diff = result.results.filter((r) => r.status === 'VALUEDIFF');
  assert.equal(state.length, 1, JSON.stringify(result.results));
  assert.equal(state[0].path, 'stats.entries');
  assert.equal(diff.length, 1, JSON.stringify(result.results));
  assert.equal(diff[0].path, 'stats.quality.open');
  assert.equal(result.counts.valueState, 1);
  assert.equal(result.counts.valueDiff, 1);
  assert.equal(result.ok, false);
});

test('values: a path listed in --state-fields also covers the leaves below it', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  other.knowledgeStatus.answer.stats.quality.open = 1;
  const result = comparer.compareValues(studio, other, { stateFields: ['knowledgeStatus:stats.quality'] });
  const state = result.results.find((r) => r.status === 'VALUESTATE');
  assert.ok(state, JSON.stringify(result.results));
  assert.equal(state.call, 'knowledgeStatus');
  assert.equal(state.path, 'stats.quality.open');
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
});

test('values: a --state-fields entry of another call does not apply, so the differing leaf stays a VALUEDIFF', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  other.knowledgeStatus.answer.stats.entries = 13;
  const result = comparer.compareValues(studio, other, { stateFields: ['fieldStatus:stats.entries'] });
  const row = result.results.find((r) => r.call === 'knowledgeStatus' && r.status === 'VALUEDIFF');
  assert.ok(row, JSON.stringify(result.results));
  assert.equal(row.path, 'stats.entries');
  assert.equal(result.counts.valueDiff, 1);
  assert.equal(result.counts.valueState, 0);
});

test('values: the command line with --state-fields knowledgeStatus:stats.entries prints one VALUESTATE line and exits 0', () => {
  const folder = tempFolder();
  const fixtures = join(folder, 'fixtures');
  mkdirSync(fixtures);
  const a = join(folder, 'studio.json');
  const b = join(folder, 'other.json');
  const one = (entries) => ({ knowledgeStatus: { source: 'studio', ok: true, answer: { mode: 'file', stats: { entries } } } });
  writeFileSync(a, JSON.stringify(one(12)));
  writeFileSync(b, JSON.stringify(one(13)));

  const run = runCli(['--fixtures', fixtures, '--answers', a, '--other', b, '--values', '--state-fields', 'knowledgeStatus:stats.entries']);
  assert.equal(run.status, 0, `stdout: ${run.stdout} stderr: ${run.stderr}`);
  assert.ok(run.stdout.split('\n').some((line) => line.startsWith('VALUESTATE knowledgeStatus stats.entries studio=12 other=13')), run.stdout);
  assert.ok(run.stdout.trimEnd().split('\n').pop().endsWith(' valuediff=0 valueskip=0 valueequal=0 valuestate=1'), run.stdout);
});

test('values: the command line prints a VALUEEQUAL line for a call whose values are equal on both sides and exits 0', () => {
  const folder = tempFolder();
  const fixtures = join(folder, 'fixtures');
  mkdirSync(fixtures);
  const a = join(folder, 'studio.json');
  const b = join(folder, 'other.json');
  const one = (entries) => ({ knowledgeStatus: { source: 'studio', ok: true, answer: { mode: 'file', stats: { entries } } } });
  writeFileSync(a, JSON.stringify(one(12)));
  writeFileSync(b, JSON.stringify(one(12)));

  const run = runCli(['--fixtures', fixtures, '--answers', a, '--other', b, '--values']);
  assert.equal(run.status, 0, `stdout: ${run.stdout} stderr: ${run.stderr}`);
  assert.ok(run.stdout.split('\n').some((line) => line.startsWith('VALUEEQUAL knowledgeStatus')), run.stdout);
  assert.ok(run.stdout.trimEnd().split('\n').pop().endsWith(' valuediff=0 valueskip=0 valueequal=1 valuestate=0'), run.stdout);
});

test('values: a fixture entry that holds only inputs is read as no fixture, and its values are still compared', () => {
  const folder = tempFolder();
  const fixtures = join(folder, 'fixtures');
  mkdirSync(fixtures);
  writeFileSync(join(fixtures, 'group2-test.json'), JSON.stringify({ calls: {
    knowledgeStatus: { inputs: {}, answer: { mode: 'file', stats: { entries: 12 } } },
    addProject: { inputs: { path: '/x' } },
  } }));
  const a = join(folder, 'studio.json');
  const b = join(folder, 'other.json');
  const answers = {
    knowledgeStatus: { source: 'studio', ok: true, answer: { mode: 'file', stats: { entries: 12 } } },
    addProject: { source: 'studio', ok: true, answer: { id: 'p1' } },
  };
  writeFileSync(a, JSON.stringify(answers));
  writeFileSync(b, JSON.stringify(answers));

  const run = runCli(['--fixtures', fixtures, '--answers', a, '--other', b, '--values']);
  assert.equal(run.status, 0, `stdout: ${run.stdout} stderr: ${run.stderr}`);
  assert.equal(run.stderr, '', run.stderr);
  const lines = run.stdout.split('\n');
  assert.ok(lines.includes('NO_FIXTURE addProject'), run.stdout);
  assert.ok(lines.includes('EQUAL knowledgeStatus'), run.stdout);
  assert.ok(lines.includes('VALUEEQUAL addProject'), run.stdout);
  assert.ok(lines.includes('VALUEEQUAL knowledgeStatus'), run.stdout);
  assert.equal(lines.filter((line) => line.startsWith('COUNTS ')).pop(), 'COUNTS equal=1 diff=0 no_fixture=1 missing=0 skipped=0 error=0 valuediff=0 valueskip=0 valueequal=2 valuestate=0', run.stdout);
});

test('loadFixtures keeps an entry that holds only inputs', () => {
  const folder = tempFolder();
  writeFileSync(join(folder, 'group2-keep.json'), JSON.stringify({ calls: {
    addProject: { inputs: { path: '/x', name: 'p' } },
  } }));
  const fixtures = loadFixtures(folder);
  assert.deepEqual(fixtures.addProject.inputs, { path: '/x', name: 'p' });
  assert.equal(fixtures.addProject.source, 'studio');
});

test('synthesizeAnswers skips an entry that holds only inputs', () => {
  const fixtures = { ...FIXTURES, addProject: { source: 'studio', inputs: { path: '/x' } } };
  const answers = synthesizeAnswers(fixtures);
  assert.equal('addProject' in answers, false, JSON.stringify(Object.keys(answers)));
  for (const name of Object.keys(FIXTURES)) {
    assert.ok(name in answers, `call ${name} is missing from the synthesized answers`);
  }
});

test('compareAnswers reads an entry that holds only inputs as no fixture', () => {
  const fixtures = { ...FIXTURES, addProject: { source: 'studio', inputs: { path: '/x' } } };
  const answers = synthesizeAnswers(FIXTURES);
  const quiet = compareAnswers(fixtures, answers, {});
  assert.equal(quiet.results.find((r) => r.call === 'addProject'), undefined, JSON.stringify(quiet.results));
  assert.equal(quiet.counts.missing, 0);
  assert.equal(quiet.ok, true);

  answers.addProject = { source: 'studio', ok: true, answer: { id: 'p1' } };
  const result = compareAnswers(fixtures, answers, {});
  const row = result.results.find((r) => r.call === 'addProject');
  assert.equal(row?.status, 'NO_FIXTURE', JSON.stringify(row));
  assert.equal(result.counts.noFixture, 1);
  assert.equal(result.ok, true);
});

test('values: a string or an object key differing only in its 13 millisecond digits is VALUEEQUAL and ok', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.id = 'c4-demo-1766725000001';
  other.knowledgeStatus.answer.id = 'c4-demo-1766725000002';
  studio.knowledgeStatus.answer.runtimeStatuses = { 'c4-demo-1766725000001': { state: 'up' } };
  other.knowledgeStatus.answer.runtimeStatuses = { 'c4-demo-1766725000002': { state: 'up' } };
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.call === 'knowledgeStatus');
  assert.equal(row.status, 'VALUEEQUAL', JSON.stringify(result.results));
  assert.equal(result.counts.valueDiff, 0, JSON.stringify(result.results));
  assert.equal(result.ok, true);
});

test('values: a string differing by one letter besides its 13 millisecond digits is a VALUEDIFF at that path, and ok is false', () => {
  const studio = synthesizeAnswers(FIXTURES);
  const other = synthesizeAnswers(FIXTURES);
  studio.knowledgeStatus.answer.id = 'c4-demo-1766725000001';
  other.knowledgeStatus.answer.id = 'c4-demn-1766725000001';
  const result = comparer.compareValues(studio, other, {});
  const row = result.results.find((r) => r.status === 'VALUEDIFF' && r.call === 'knowledgeStatus');
  assert.ok(row, JSON.stringify(result.results));
  assert.equal(row.path, 'id');
  assert.equal(result.ok, false);
});
