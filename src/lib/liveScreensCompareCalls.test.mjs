// build/door-call-names.sh and build/live-screens-compare.sh on their own: the manager calls the live comparison makes are the door's own list.
// None of these tests starts the studio, the engine or a binary; the live comparison is the tester's.
import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const namesScript = path.join(repo, 'build', 'door-call-names.sh');
const compareScript = path.join(repo, 'build', 'live-screens-compare.sh');
const callTable = path.join(repo, 'src-tauri', 'src', 'manager_service', 'call_table.rs');
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'c-l1-calls-'));
after(() => fs.rmSync(scratch, { recursive: true, force: true }));

function runBash(script, args = []) {
  return spawnSync('bash', [script, ...args], { encoding: 'utf8' });
}

// The port names (first string of each pair) and the declared N, parsed here from the table's own lines.
function parseTable(text) {
  const lines = text.split('\n');
  const first = lines.findIndex(l => l.includes('DOOR_CALL_NAMES'));
  assert.notEqual(first, -1, 'call_table.rs holds DOOR_CALL_NAMES');
  const declared = /\[\(&str,\s*&str\);\s*(\d+)\]/.exec(lines[first]);
  const names = [];
  for (const line of lines.slice(first + 1)) {
    if (/^\s*\];/.test(line)) break;
    const m = /^\s*\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)/.exec(line);
    if (m) names.push(m[1]);
  }
  return { names, declared: declared ? Number(declared[1]) : NaN };
}

// A line that is not a comment, in the script's own text.
function nonCommentLines(text) {
  return text.split('\n').filter(l => !/^\s*#/.test(l));
}

// The door's port names that a script holds as whole words on a non-comment line.
function doorNamesHeldBy(scriptText, names) {
  const hits = [];
  for (const line of nonCommentLines(scriptText)) {
    for (const n of names) {
      if (new RegExp(`\\b${n}\\b`).test(line)) hits.push(n);
    }
  }
  return hits;
}

const tableText = fs.readFileSync(callTable, 'utf8');
const { names, declared } = parseTable(tableText);

test('door-call-names.sh prints the door\'s port names, name for name and in order, and their number is the declared N', () => {
  const r = runBash(namesScript);
  assert.equal(r.status, 0, `exit ${r.status}; stderr: ${r.stderr}`);
  const printed = r.stdout.split('\n').filter(l => l.length > 0);
  assert.deepEqual(printed, names);
  assert.equal(printed.length, declared, 'the number of lines equals N of the declared type');
});

test('a call_table.rs whose declared N is one more than its entries makes the script exit 1, and its stderr holds both numbers', () => {
  const copy = tableText.replace(/\[\(&str,\s*&str\);\s*(\d+)\]/, (_m, n) => `[(&str, &str); ${Number(n) + 1}]`);
  assert.notEqual(copy, tableText, 'the copy declares one more');
  const file = path.join(scratch, 'call_table_plus_one.rs');
  fs.writeFileSync(file, copy);
  const r = runBash(namesScript, [file]);
  assert.equal(r.status, 1, `exit ${r.status}`);
  assert.match(r.stderr, new RegExp(String(declared + 1)), 'stderr names the declared N');
  assert.match(r.stderr, new RegExp(String(names.length)), 'stderr names the number of entries');
});

test('a file with no DOOR_CALL_NAMES makes the script exit 1', () => {
  const file = path.join(scratch, 'no_table.rs');
  fs.writeFileSync(file, 'fn main() {}\n');
  const r = runBash(namesScript, [file]);
  assert.equal(r.status, 1, `exit ${r.status}`);
});

test('no non-comment line of live-screens-compare.sh holds a door port name, and the MANAGER_CALLS line names door-call-names.sh', () => {
  const script = fs.readFileSync(compareScript, 'utf8');
  assert.deepEqual(doorNamesHeldBy(script, names), []);
  const assign = script.split('\n').find(l => /^\s*MANAGER_CALLS=/.test(l));
  assert.ok(assign, 'the script assigns MANAGER_CALLS');
  assert.match(assign, /door-call-names\.sh/);
});

test('the scanning helper reports a hit for startRuntime on a non-comment line of a copy of the script', () => {
  assert.ok(names.includes('startRuntime'), 'startRuntime is a door name');
  const copy = fs.readFileSync(compareScript, 'utf8') + '\n: startRuntime\n';
  assert.ok(doorNamesHeldBy(copy, names).includes('startRuntime'));
});
