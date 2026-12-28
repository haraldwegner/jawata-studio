// Sprint 28l S7r step 6: the built webview page holds the studio's 16 screens and no Svelte source.
// Run: node --test scripts/build-webview-page.test.mjs (it runs the build, about ten seconds).
// JAWATA_PAGE_DIR names a folder an earlier build wrote; then the test reads that folder instead of building.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, existsSync, rmSync } from 'node:fs';
import { join, dirname, relative } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const studio = join(dirname(fileURLToPath(import.meta.url)), '..');

function svelteFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return svelteFiles(path);
    return entry.name.endsWith('.svelte') ? [relative(studio, path).split('\\').join('/')] : [];
  });
}

let page = process.env.JAWATA_PAGE_DIR;
let made = false;
if (!page) {
  page = mkdtempSync(join(tmpdir(), 'jawata-webview-page-'));
  made = true;
  execFileSync('bash', [join(studio, 'scripts', 'build-webview-page.sh'), page], { stdio: 'inherit' });
}

test.after(() => { if (made) rmSync(page, { recursive: true, force: true }); });

test('the page holds every one of the 16 Svelte screens of src', () => {
  const modules = readFileSync(join(page, 'MODULES.txt'), 'utf8').split('\n');
  const screens = svelteFiles(join(studio, 'src'));
  assert.equal(screens.length, 16, `src holds ${screens.length} .svelte files`);
  const missing = screens.filter((file) => !modules.includes(file));
  assert.deepEqual(missing, [], `screens left out of the page: ${missing.join(', ')}`);
});

test('the page is a script, a style sheet, a bare page, the licences and the commit, and no Svelte source', () => {
  for (const file of ['screens-page.js', 'screens-page.css', 'screens-page.html', 'LICENSE', 'THIRD-PARTY-LICENSES.txt', 'MODULES.txt', 'STUDIO_COMMIT']) {
    assert.ok(existsSync(join(page, file)), `${file} is missing`);
  }
  assert.deepEqual(readdirSync(page).filter((name) => name.endsWith('.svelte')), []);
});

test('the licences name every package the bundle holds', () => {
  const packages = readFileSync(join(page, 'MODULES.txt'), 'utf8').split('\n').filter((l) => l.startsWith('package ')).map((l) => l.slice(8));
  const licences = readFileSync(join(page, 'THIRD-PARTY-LICENSES.txt'), 'utf8');
  assert.ok(packages.includes('svelte'), 'the bundle holds svelte');
  for (const pkg of packages) assert.ok(licences.includes(`== ${pkg} `), `no licence text for ${pkg}`);
});

test('the page reads its host from the page and imports no Tauri module', () => {
  const script = readFileSync(join(page, 'screens-page.js'), 'utf8');
  assert.ok(script.includes('jawataScreensHost'), 'the page does not read window.jawataScreensHost');
  const modules = readFileSync(join(page, 'MODULES.txt'), 'utf8');
  assert.equal(modules.includes('@tauri-apps'), false, 'a @tauri-apps package reached the page');
  assert.equal(modules.includes('tauriAdapter'), false, 'the Tauri adapter reached the page');
});
