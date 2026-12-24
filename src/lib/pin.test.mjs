import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, mkdtempSync, rmSync, existsSync } from 'node:fs';
import { execFileSync, spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const chatRef = readFileSync(join(root, 'chat.ref'), 'utf8').trim();
const vendor = join(root, 'vendor', 'jawata-screens-port');

test('chat.ref is one 40-character hex commit', () => {
  assert.match(chatRef, /^[0-9a-f]{40}$/);
});

test('the vendored package is pinned to chat.ref', () => {
  const pinned = readFileSync(join(vendor, 'PINNED_COMMIT'), 'utf8').trim();
  assert.equal(pinned, chatRef);
});

test('the vendored package is @jawata/screens-port and lists neither react nor react-dom', () => {
  const pkg = JSON.parse(readFileSync(join(vendor, 'package.json'), 'utf8'));
  assert.equal(pkg.name, '@jawata/screens-port');
  for (const field of ['dependencies', 'devDependencies', 'peerDependencies']) {
    const names = Object.keys(pkg[field] ?? {});
    assert.equal(names.includes('react'), false, `${field} lists react`);
    assert.equal(names.includes('react-dom'), false, `${field} lists react-dom`);
  }
});

test('the vendored package.json has no devDependencies and no scripts', () => {
  const pkg = JSON.parse(readFileSync(join(vendor, 'package.json'), 'utf8'));
  assert.equal('devDependencies' in pkg, false, 'devDependencies present');
  assert.equal('scripts' in pkg, false, 'scripts present');
});

test('the pin script refuses a checkout whose HEAD is not chat.ref and names its commit', () => {
  const scratch = mkdtempSync(join(tmpdir(), 'pin-test-'));
  try {
    execFileSync('git', ['init', '-q', scratch]);
    execFileSync('git', ['-C', scratch, '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '--allow-empty', '-m', 'empty']);
    const head = execFileSync('git', ['-C', scratch, 'rev-parse', 'HEAD']).toString().trim();
    assert.notEqual(head, chatRef);
    const run = spawnSync('bash', [join(root, 'scripts', 'pin-screens-port.sh'), scratch], { encoding: 'utf8' });
    assert.notEqual(run.status, 0);
    assert.ok((run.stderr + run.stdout).includes(chatRef), 'output names chat.ref commit');
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
});
