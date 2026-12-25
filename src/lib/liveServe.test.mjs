// build/live-serve.sh on its own: its help, its argument and HOME checks, its file checks, and the text of the script.
// None of these tests starts the engine or the studio; the live start is the tester's.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const script = path.join(repo, 'build', 'live-serve.sh');

function run(args, env = {}) {
  return spawnSync('bash', [script, ...args], { encoding: 'utf8', env: { ...process.env, ...env } });
}

test('--help prints the usage and the serve.json line and exits 0', () => {
  const r = run(['--help']);
  assert.equal(r.status, 0);
  assert.ok(r.stdout.includes('serve.json'), `stdout: ${r.stdout}`);
});

test('no arguments exits 2 and names the usage on stderr', () => {
  const r = run([]);
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('usage:'), `stderr: ${r.stderr}`);
});

test('a HOME outside /tmp exits 2 before any file is checked', () => {
  const r = run(['/nonexistent-dist', '/nonexistent-studio'], { HOME: '/var/empty' });
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('HOME must point under /tmp'), `stderr: ${r.stderr}`);
});

test('a missing engine folder exits 2 naming that there is no engine', () => {
  const r = run(['/tmp/liveserve-no-such-dist', '/tmp/liveserve-no-such-studio'], { HOME: '/tmp/liveserve-test-home' });
  assert.equal(r.status, 2);
  assert.ok(r.stderr.includes('no engine at'), `stderr: ${r.stderr}`);
});

test('the script text: one user.home property, no store property, a trap on EXIT INT TERM HUP, and the eight serve.json fields', () => {
  const text = fs.readFileSync(script, 'utf8');
  const lines = text.split('\n');
  assert.equal(lines.filter((l) => /Duser\.home/.test(l)).length, 1);
  assert.equal(lines.filter((l) => /jawata\.seats\.brains\.file|jawata\.experience\.shared\.dir/.test(l)).length, 0);
  assert.ok(lines.some((l) => /^\s*trap\b/.test(l) && /EXIT/.test(l) && /INT/.test(l) && /TERM/.test(l) && /HUP/.test(l)));
  for (const field of ['engineUrl', 'engineToken', 'doorUrl', 'doorKey', 'enginePid', 'studioPid', 'scriptPid', 'workspace']) {
    assert.ok(text.includes(field), `field ${field} is named in the script`);
  }
});

test('the script never removes the whole /tmp/c4-live folder', () => {
  const text = fs.readFileSync(script, 'utf8');
  assert.equal(text.includes('rm -rf /tmp/c4-live"'), false);
  assert.equal(text.includes('rm -rf /tmp/c4-live '), false);
});
