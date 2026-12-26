// The preconditions of the screen calls that carry inputs (sprint 28l C4 fix F1l) are seeded by one shared script before a live run:
// it makes the inputs folder new, writes the demo workspace file and the studio's project store. These tests run it on scratch folders.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test } from 'node:test';
import assert from 'node:assert/strict';

const ROOT = fileURLToPath(new URL('../..', import.meta.url));
const SCRIPT = join(ROOT, 'build', 'live-seed-inputs.sh');

// Runs the script with the two folders; the inputs folder is always the first argument.
function seed(inputs, config) {
  return spawnSync('bash', [SCRIPT, inputs, config], { encoding: 'utf8' });
}

// Runs the body with a scratch inputs folder and a scratch studio config folder, and removes both at the end.
function withFolders(body) {
  const inputs = mkdtempSync('/tmp/c4-seed-test-inputs-');
  const config = mkdtempSync('/tmp/c4-seed-test-config-');
  try {
    body(inputs, config);
  } finally {
    rmSync(inputs, { recursive: true, force: true });
    rmSync(config, { recursive: true, force: true });
  }
}

test('a run makes the inputs folder new, with the scan project, the workspace file and the folders, and exits 0', () => withFolders((inputs, config) => {
  writeFileSync(join(inputs, 'stale.txt'), 'left by an earlier run');
  const result = seed(inputs, config);
  assert.equal(result.status, 0, `the run exited ${result.status}: ${result.stderr}`);
  assert.equal(existsSync(join(inputs, 'stale.txt')), false, 'stale.txt of an earlier run is still there');
  for (const file of ['scan/alpha/pom.xml', 'demo.code-workspace']) {
    assert.ok(existsSync(join(inputs, file)), `${file} is missing`);
  }
  for (const folder of ['plans', 'data', 'c4-demo-project']) {
    assert.ok(statSync(join(inputs, folder)).isDirectory(), `${folder} is not a folder`);
  }
}));

test('the demo workspace file is JSON whose first folder is the scan project, by its absolute path', () => withFolders((inputs, config) => {
  assert.equal(seed(inputs, config).status, 0);
  const workspace = JSON.parse(readFileSync(join(inputs, 'demo.code-workspace'), 'utf8'));
  assert.equal(workspace.folders[0].path, join(inputs, 'scan', 'alpha'));
}));

test('the studio project store names the demo project in its inputs folder and one workspace', () => withFolders((inputs, config) => {
  assert.equal(seed(inputs, config).status, 0);
  const store = JSON.parse(readFileSync(join(config, 'projects.json'), 'utf8'));
  assert.equal(store.version, 1);
  assert.deepEqual(store.workspaces, []);
  assert.equal(store.projects.length, 1, 'the store does not hold exactly one project');
  const [project] = store.projects;
  assert.equal(project.id, 'c4-demo-project');
  assert.equal(project.name, 'c4-demo-project');
  assert.equal(project.workspaceName, 'c4-workspace');
  assert.equal(project.projectPath, join(inputs, 'c4-demo-project'));
}));

test('an inputs folder outside /tmp/c4- is refused with exit 2 and a message, and is not created', () => withFolders((_inputs, config) => {
  const refused = '/tmp/not-a-c4-folder';
  try {
    const result = seed(refused, config);
    assert.equal(result.status, 2, `the refused run exited ${result.status}`);
    assert.ok(result.stderr.trim().length > 0, 'the refusal printed nothing on stderr');
    assert.equal(existsSync(refused), false, 'the refused inputs folder was created');
  } finally {
    rmSync(refused, { recursive: true, force: true });
  }
}));

test('both live scripts run the seed script and name the live inputs folder', () => {
  for (const script of ['build/live-screens-compare.sh', 'build/live-serve.sh']) {
    const text = readFileSync(join(ROOT, script), 'utf8');
    assert.ok(text.includes('live-seed-inputs.sh'), `${script} does not run live-seed-inputs.sh`);
    assert.ok(text.includes('/tmp/c4-live-inputs'), `${script} does not name /tmp/c4-live-inputs`);
  }
});
