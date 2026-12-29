// The view's name is Jawata Sprint Dashboard: no earlier name of the view may appear in the studio's seat texts, documents, code or build files (released release notes under docs/release-notes are left alone).
// The names are built from fragments so that this file's own text never holds one of them whole.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..', '..');
const self = path.join(here, 'viewNames.test.mjs');

// Case-insensitive old names: any spelling of them is a hit.
const OLD_NAMES = [
  ['jawata', 'project', 'manager'],
  ['jawata', 'sprint', 'manager'],
  ['sprint', 'manager'],
  ['jawata', 'project'],
  ['project', 'control'],
].map(words => ({ text: words.join(' '), pattern: new RegExp(words.join('\\s+'), 'i') }));

// The bare name is a hit only when capitalised as a name; the lowercase pm role is not, and Microsoft's "Project Manager for Java" is not.
const BARE_PROJECT_MANAGER = {
  text: ['Project', 'Manager'].join(' '),
  pattern: new RegExp(['Project', 'Manager'].join('\\s+') + '(?!\\s+for\\s+Java)'),
};

const PATTERNS = [...OLD_NAMES, BARE_PROJECT_MANAGER];

const EXTENSIONS = new Set(['.rs', '.svelte', '.ts', '.mjs', '.json', '.html', '.sh', '.md']);
const SKIPPED_FOLDERS = new Set(['node_modules', 'dist', 'target', 'vendor']);
const FOLDERS = ['seats', 'commands', 'docs', 'src', 'build', 'scripts', path.join('src-tauri', 'src')];
const FILES = ['README.md', 'index.html', path.join('src-tauri', 'tauri.conf.json')];
// A released release note is the record of what that release said, so it keeps the old view names on purpose (the pm's ruling of 2026-12-28).
const RELEASED_NOTES = path.join(repo, 'docs', 'release-notes');

// Walks the given folders and files and returns the hits (file:line) and every file it read.
function scan(roots) {
  const hits = [];
  const visited = [];
  const walk = (entry) => {
    const stat = fs.statSync(entry);
    if (stat.isDirectory()) {
      if (SKIPPED_FOLDERS.has(path.basename(entry)) || path.resolve(entry) === RELEASED_NOTES) return;
      for (const name of fs.readdirSync(entry).sort()) walk(path.join(entry, name));
      return;
    }
    if (!EXTENSIONS.has(path.extname(entry)) && !FILES.some(f => entry.endsWith(f))) return;
    if (path.resolve(entry) === self) return;
    visited.push(entry);
    fs.readFileSync(entry, 'utf8').split('\n').forEach((line, i) => {
      if (PATTERNS.some(n => n.pattern.test(line))) hits.push(`${entry}:${i + 1}`);
    });
  };
  for (const root of roots) if (fs.existsSync(root)) walk(root);
  return { hits, visited };
}

function repositoryRoots() {
  return [...FOLDERS.map(f => path.join(repo, f)), ...FILES.map(f => path.join(repo, f))];
}

test('no seat text, document, code or build file of the studio holds an old name of the view', () => {
  const { hits } = scan(repositoryRoots());
  assert.deepEqual(hits, [], `the old view names must not appear; hits (file:line):\n${hits.join('\n')}`);
});

test('the walk reaches the seat texts and leaves the released release notes alone, so it is not empty', () => {
  const { visited } = scan(repositoryRoots());
  assert.ok(visited.includes(path.join(repo, 'seats', 'main.md')), 'seats/main.md is read');
  assert.ok(!visited.some(f => path.resolve(f).startsWith(RELEASED_NOTES + path.sep)), 'no file under docs/release-notes is read: released notes keep the old view names on purpose (the pm ruling of 2026-12-28)');
});

test('the seat texts name the view Jawata Sprint Dashboard', () => {
  const text = fs.readFileSync(path.join(repo, 'seats', 'main.md'), 'utf8');
  assert.ok(text.includes('Jawata Sprint Dashboard'), 'seats/main.md names the view Jawata Sprint Dashboard');
});

test('the scanning helper reports each old name with its line, and reports neither the lowercase pm role nor the name of another product', () => {
  const dir = fs.mkdtempSync(path.join('/tmp', 'viewnames-'));
  try {
    const hitFile = path.join(dir, 'hit.md');
    fs.writeFileSync(hitFile, [
      'first line',
      'see ' + 'Project' + '   Control here',
      'the ' + 'Sprint' + ' ' + 'Manager' + ' signs off',
      'the ' + 'Project' + ' ' + 'Manager' + ' signs off',
    ].join('\n') + '\n');
    assert.deepEqual(scan([dir]).hits, [`${hitFile}:2`, `${hitFile}:3`, `${hitFile}:4`]);

    fs.rmSync(hitFile);
    const other = path.join(dir, 'other.md');
    fs.writeFileSync(other, [
      'the project manager of the pm role',
      'Microsoft offers ' + 'Project' + ' ' + 'Manager' + ' for Java',
    ].join('\n') + '\n');
    assert.deepEqual(scan([dir]).hits, []);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
