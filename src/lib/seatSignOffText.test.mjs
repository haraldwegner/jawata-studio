// The seat texts of main and pm tell the sign-off of a document step by its tool, and never name the dropped import command: its name is built from fragments so that this file's own text never holds it whole.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const mainText = fs.readFileSync(path.join(repo, 'seats', 'main.md'), 'utf8');
const pmText = fs.readFileSync(path.join(repo, 'seats', 'pm.md'), 'utf8');

const DROPPED = ['sign', 'import'].join('_');
const SENTENCE = 'are his commands: you never call them';

test('neither seat text names the dropped import command', () => {
  assert.ok(!mainText.includes(DROPPED), 'seats/main.md does not name the dropped command');
  assert.ok(!pmText.includes(DROPPED), 'seats/pm.md does not name the dropped command');
});

test('the main seat text names the sign-off tool sign_off_typed', () => {
  assert.ok(mainText.includes('sign_off_typed'), 'seats/main.md names sign_off_typed');
});

test('the main seat text carries the decision D5 (e)', () => {
  assert.ok(mainText.includes('D5 (e)'), 'seats/main.md carries D5 (e)');
});

test('the pm seat text says the pm never calls sign_off_typed', () => {
  assert.ok(pmText.includes('you never call `sign_off_typed`'), 'seats/pm.md says you never call sign_off_typed');
});

test('both seat texts keep the sentence about his commands, shortened and not removed', () => {
  assert.ok(mainText.includes(SENTENCE), 'seats/main.md keeps the sentence');
  assert.ok(pmText.includes(SENTENCE), 'seats/pm.md keeps the sentence');
});
