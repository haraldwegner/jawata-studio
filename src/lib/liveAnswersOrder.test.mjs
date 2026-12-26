// The answers file of a live screen run lists its calls in the order the script ran them (sprint 28l C4 fix F1m): the node block
// of build/live-screens-compare.sh reads the status files of the calls and writes them in the order of CALL_ORDER, then by name.
// These tests take that node block out of the script and run it on scratch folders, with status files of their own.
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';

const ROOT = fileURLToPath(new URL('../..', import.meta.url));
const SCRIPT = join(ROOT, 'build', 'live-screens-compare.sh');

// The text between the line that ends with <<'JS' and the next line that is exactly JS: the node block that writes the answers file.
function nodeBlock() {
  const lines = readFileSync(SCRIPT, 'utf8').split('\n');
  const start = lines.findIndex((line) => line.endsWith("<<'JS'"));
  assert.ok(start >= 0, 'build/live-screens-compare.sh has no node block ending with <<\'JS\'');
  const end = lines.findIndex((line, index) => index > start && line === 'JS');
  assert.ok(end > start, 'the node block of build/live-screens-compare.sh has no closing JS line');
  return lines.slice(start + 1, end).join('\n');
}

// Runs the node block with one status file per name (its line is `<source> <state> <text>`) and returns the keys of the answers file in order.
function answerKeys(statusNames, callOrder) {
  const scratch = mkdtempSync('/tmp/c4-answers-order-');
  try {
    const out = join(scratch, 'out');
    mkdirSync(out);
    for (const name of statusNames) {
      writeFileSync(join(out, `${name}.status`), 'studio skipped test\n');
    }
    const answers = join(scratch, 'answers.json');
    const stream = join(scratch, 'stream.txt');
    writeFileSync(stream, '');
    const env = { ...process.env, OUT_DIR: out, ANSWERS_FILE: answers, STREAM_FILE: stream, CALL_SECONDS: '60' };
    delete env.CALL_ORDER;
    if (callOrder !== undefined) env.CALL_ORDER = callOrder;
    spawnSync(process.execPath, ['--input-type=module', '-'], { input: nodeBlock(), env, encoding: 'utf8' });
    return Object.keys(JSON.parse(readFileSync(answers, 'utf8')));
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

const STATUS_NAMES = ['knowledgeStatus', 'updateSettings', 'addProject', 'zzExtra', 'aaExtra'];

test('with CALL_ORDER set, the answers keys are the ordered calls in that order, then the other status files by name, a name without a status file left out', () => {
  const keys = answerKeys(STATUS_NAMES, 'knowledgeStatus updateSettings addProject neverRan');
  assert.deepEqual(keys, ['knowledgeStatus', 'updateSettings', 'addProject', 'aaExtra', 'zzExtra']);
});

test('with CALL_ORDER not set, the answers keys are the status files sorted by name', () => {
  const keys = answerKeys(STATUS_NAMES, undefined);
  assert.deepEqual(keys, ['aaExtra', 'addProject', 'knowledgeStatus', 'updateSettings', 'zzExtra']);
});
