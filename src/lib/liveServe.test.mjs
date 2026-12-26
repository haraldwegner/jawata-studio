// build/live-serve.sh on its own: its help, its argument and HOME checks, its file checks, and the text of the script.
// None of these tests starts the engine or the studio; the live start is the tester's.
import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const script = path.join(repo, 'build', 'live-serve.sh');
// The inputs folder the script seeds is this test run's own, never the folder of a live run (the seed script refuses a folder outside /tmp/c4-).
const inputsRoot = `/tmp/c4-liveserve-inputs-${process.pid}`;
after(() => fs.rmSync(inputsRoot, { recursive: true, force: true }));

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

test('a serve.json whose engine does not answer is stale: the script removes it and goes on to start', async () => {
  // A port that nothing listens on: listen on port 0, read the port, close the listener.
  const net = await import('node:net');
  const probe = net.createServer();
  await new Promise((resolve) => probe.listen(0, '127.0.0.1', resolve));
  const port = probe.address().port;
  await new Promise((resolve) => probe.close(resolve));
  const engineUrl = `http://127.0.0.1:${port}/screens`;
  // scriptPid is this test's own pid: a live pid, which the old code would have stopped on.
  const dir = fs.mkdtempSync(path.join('/tmp', 'liveserve-stale-'));
  try {
    const home = path.join(dir, 'home');
    fs.mkdirSync(home, { recursive: true });
    const dist = path.join(dir, 'dist');
    fs.mkdirSync(dist, { recursive: true });
    fs.writeFileSync(path.join(dist, 'jawata.jar'), 'not a jar\n');
    const serveJson = path.join(dir, 'serve.json');
    fs.writeFileSync(serveJson, JSON.stringify({ engineUrl, scriptPid: process.pid }, null, 2));
    const r = spawnSync('bash', [script, dist, '/bin/true'], {
      encoding: 'utf8',
      timeout: 60000,
      env: { ...process.env, HOME: home, LIVE_SERVE_ROOT: dir, LIVE_INPUTS_ROOT: inputsRoot },
    });
    assert.equal(r.stderr.includes('already serving'), false, `stderr: ${r.stderr}`);
    assert.ok(r.stdout.includes(`stale serve.json removed: ${engineUrl} did not answer`), `stdout: ${r.stdout}`);
    assert.equal(r.status, 2, `stderr: ${r.stderr}`);
    assert.equal(fs.existsSync(serveJson), false);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// A killed run (SIGKILL, exit 137) never ran its trap, so its folder stays; the next start must not take over its stores or its door file.
test('a start removes the folder a killed run left: when the engine is launched, its old store file and its old studio-door.json are gone', () => {
  const dir = fs.mkdtempSync(path.join('/tmp', 'liveserve-stale-folder-'));
  try {
    const home = path.join(dir, 'home');
    fs.mkdirSync(home, { recursive: true });
    const dist = path.join(dir, 'dist');
    fs.mkdirSync(dist, { recursive: true });
    fs.writeFileSync(path.join(dist, 'jawata.jar'), 'not a jar\n');
    const staleDoor = path.join(dir, 'serve', 'home', '.local', 'share', 'stale', 'studio-door.json');
    const staleStore = path.join(dir, 'serve', 'store', 'old.txt');
    fs.mkdirSync(path.dirname(staleDoor), { recursive: true });
    fs.mkdirSync(path.dirname(staleStore), { recursive: true });
    fs.writeFileSync(staleDoor, '{"url":"http://127.0.0.1:1/"}\n');
    fs.writeFileSync(staleStore, 'old\n');
    // A fake java first on the PATH: it records, at the moment the engine is launched, whether the stale files are still there.
    const bin = path.join(dir, 'bin');
    fs.mkdirSync(bin, { recursive: true });
    const seen = path.join(dir, 'seen.txt');
    const fakeJava = path.join(bin, 'java');
    fs.writeFileSync(
      fakeJava,
      `#!/bin/bash\n` +
        `if [ -e '${staleDoor}' ]; then echo door=present; else echo door=absent; fi >> '${seen}'\n` +
        `if [ -e '${staleStore}' ]; then echo store=present; else echo store=absent; fi >> '${seen}'\n` +
        `exit 1\n`,
    );
    fs.chmodSync(fakeJava, 0o755);
    spawnSync('bash', [script, dist, '/bin/true'], {
      encoding: 'utf8',
      timeout: 60000,
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, HOME: home, LIVE_SERVE_ROOT: dir, LIVE_INPUTS_ROOT: inputsRoot },
    });
    assert.ok(fs.existsSync(seen), 'the fake java was started');
    const lines = fs.readFileSync(seen, 'utf8').split('\n');
    assert.ok(lines.includes('door=absent'), `at launch: ${lines.join(' | ')}`);
    assert.ok(lines.includes('store=absent'), `at launch: ${lines.join(' | ')}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// The removal of the folder is written before the line that makes the new folders.
test('the script text has rm -rf "$SERVE" on a line before the line that starts with mkdir -p "$WS"', () => {
  const lines = fs.readFileSync(script, 'utf8').split('\n');
  const rmAt = lines.findIndex((l) => l.trim() === 'rm -rf "$SERVE"');
  const mkdirAt = lines.findIndex((l) => l.startsWith('mkdir -p "$WS"'));
  assert.ok(rmAt >= 0, 'the line rm -rf "$SERVE" occurs');
  assert.ok(mkdirAt >= 0, 'the line starting with mkdir -p "$WS" occurs');
  assert.ok(rmAt < mkdirAt, `rm at line ${rmAt + 1}, mkdir at line ${mkdirAt + 1}`);
});
