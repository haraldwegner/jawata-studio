import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const SRC = fileURLToPath(new URL('../', import.meta.url));
const EXTENSIONS = ['.ts', '.svelte', '.js'];
const STATIC_IMPORT = /\bfrom\s*['"]([^'"]+)['"]/g;
const DYNAMIC_IMPORT = /\bimport\s*\(\s*['"]([^'"]+)['"]\s*\)/g;
const SIDE_EFFECT_IMPORT = /\bimport\s+['"]([^'"]+)['"]/g;

function walk(dir) {
  const files = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) files.push(...walk(path));
    else if (EXTENSIONS.some((ext) => entry.name.endsWith(ext))) files.push(path);
  }
  return files;
}

function importPathsOf(text) {
  const paths = [];
  for (const pattern of [STATIC_IMPORT, DYNAMIC_IMPORT, SIDE_EFFECT_IMPORT]) {
    for (const match of text.matchAll(pattern)) paths.push(match[1]);
  }
  return paths;
}

// the module is `tauri` when its last path segment, without a .ts extension, is exactly `tauri`
function isTauriModule(path) {
  return path.split('/').pop().replace(/\.ts$/, '') === 'tauri';
}

test('no file under src/ imports a module named tauri', () => {
  const found = [];
  for (const file of walk(SRC)) {
    for (const path of importPathsOf(readFileSync(file, 'utf8'))) {
      if (isTauriModule(path)) found.push(`${relative(SRC, file)} imports ${path}`);
    }
  }
  assert.equal(found.length, 0, `files importing the tauri module:\n${found.join('\n')}`);
});

test('the file src/lib/api/tauri.ts does not exist', () => {
  assert.equal(existsSync(join(SRC, 'lib', 'api', 'tauri.ts')), false);
});

test('the matcher flags the two tauri imports and not the adapter import', () => {
  const planted = [
    ['import { a } from "./lib/api/tauri.ts";', true],
    ['import("../api/tauri")', true],
    ['import "./lib/api/tauri.ts";', true],
    ['import { b } from "./lib/api/tauriAdapter.ts";', false],
  ];
  for (const [text, expected] of planted) {
    const hits = importPathsOf(text).filter(isTauriModule);
    assert.equal(hits.length > 0, expected, `${text} flagged as ${hits.length > 0}`);
  }
});

// S7r F4 (row 28l-arch-3): only main.ts builds the adapter and only the adapter speaks to Tauri; every screen and store
// reaches the host through api/port.ts.
test('no file under src/ but main.ts and the adapter imports the adapter or a @tauri-apps module', () => {
  const allowed = new Set(['main.ts', join('lib', 'api', 'tauriAdapter.ts')]);
  const found = [];
  for (const file of walk(SRC)) {
    const name = relative(SRC, file);
    if (allowed.has(name) || name.endsWith('.test.mjs')) continue;
    for (const path of importPathsOf(readFileSync(file, 'utf8'))) {
      if (path.startsWith('@tauri-apps/') || path.split('/').pop().replace(/\.ts$/, '') === 'tauriAdapter') found.push(`${name} imports ${path}`);
    }
  }
  assert.equal(found.length, 0, `files reaching the host past the port:\n${found.join('\n')}`);
});
