// The inputs folder of a live run can be moved with LIVE_INPUTS_ROOT (sprint 28l C4 fix F1m), so a test never removes the folder of a
// live run. These tests read the two live scripts and their test, and run build/live-serve.sh with a fake engine and a fake java on scratch folders.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';

const ROOT = fileURLToPath(new URL('../..', import.meta.url));

test('both live scripts read LIVE_INPUTS_ROOT', () => {
  for (const script of ['build/live-serve.sh', 'build/live-screens-compare.sh']) {
    const text = readFileSync(join(ROOT, script), 'utf8');
    assert.ok(text.includes('LIVE_INPUTS_ROOT'), `${script} does not read LIVE_INPUTS_ROOT`);
  }
});

test('the live serve test names LIVE_INPUTS_ROOT at least twice', () => {
  const text = readFileSync(join(ROOT, 'src', 'lib', 'liveServe.test.mjs'), 'utf8');
  const count = text.split('LIVE_INPUTS_ROOT').length - 1;
  assert.ok(count >= 2, `src/lib/liveServe.test.mjs names LIVE_INPUTS_ROOT ${count} time(s)`);
});

test('live-serve with LIVE_INPUTS_ROOT seeds the inputs there and exits 2 when the studio dies on startup', { timeout: 60000 }, () => {
  const scratch = [];
  const make = (prefix) => {
    const folder = mkdtempSync(prefix);
    scratch.push(folder);
    return folder;
  };
  const inputsRoot = `/tmp/c4-liveroot-test-${process.pid}`;
  scratch.push(inputsRoot);
  try {
    const dist = make('/tmp/c4-liveroot-dist-');
    const home = make('/tmp/c4-liveroot-home-');
    const serveRoot = make('/tmp/c4-liveroot-serve-');
    const bin = make('/tmp/c4-liveroot-bin-');
    writeFileSync(join(dist, 'jawata.jar'), 'not a jar, a text file');
    const fakeJava = join(bin, 'java');
    writeFileSync(fakeJava, '#!/bin/bash\necho READY\nexec sleep 120\n', { mode: 0o755 });
    mkdirSync(join(serveRoot, 'serve'), { recursive: true });

    const result = spawnSync('bash', [join(ROOT, 'build', 'live-serve.sh'), dist, '/bin/true'], {
      cwd: ROOT,
      encoding: 'utf8',
      timeout: 60000,
      env: {
        ...process.env,
        PATH: `${bin}:${process.env.PATH}`,
        HOME: home,
        LIVE_SERVE_ROOT: serveRoot,
        LIVE_INPUTS_ROOT: inputsRoot,
      },
    });
    assert.equal(result.status, 2, `the run exited ${result.status}: ${result.stderr}`);
    assert.ok(result.stderr.includes('the studio died on startup'), `stderr does not say the studio died: ${result.stderr}`);
    assert.ok(existsSync(join(inputsRoot, 'demo.code-workspace')), 'demo.code-workspace is not in LIVE_INPUTS_ROOT');
  } finally {
    for (const folder of scratch) rmSync(folder, { recursive: true, force: true });
  }
});
