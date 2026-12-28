// Sprint 28l S7r step 5 (row 28l-s7r-1): what the webview host changes about the screens comes in as data the host
// supplies, never as a check of which host it is; the studio app supplies none, so its window looks as before.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const app = readFileSync(new URL('../App.svelte', import.meta.url), 'utf8');
const main = readFileSync(new URL('../main.ts', import.meta.url), 'utf8');

test('the studio app mounts App with no host data', () => {
  assert.match(main, /mount\(App, \{ target \}\)/);
});

test('each host datum has the default that keeps the studio window as it was', () => {
  assert.ok(app.includes("export let title = 'jawata-studio';"), 'the title defaults to jawata-studio');
  assert.ok(app.includes('export let showStudioLine = true;'), 'the studio line is shown by default');
  assert.match(app, /export let hostScreens: Partial<Record<.*>> = \{\};/, 'no tab is drawn by a host by default');
});

test('the studio line, the comments tab and each host-drawn tab are shown only when the host says so', () => {
  assert.match(app, /\{#if showStudioLine\}\s*<p class="title-subline muted" title=\{runtimeSubtitleTitle\}>\{runtimeSubtitle\}<\/p>/);
  assert.match(app, /\{#if hostScreens\.comments\}\s*<button/);
  for (const name of ['memory', 'field', 'seats', 'workflow', 'comments']) {
    assert.ok(app.includes(`{:else if currentView === '${name}' && hostScreens.${name}}`), `${name} is host-drawn only when hostScreens.${name} is given`);
  }
});

test('App asks no question about which host it runs in', () => {
  for (const word of ['acquireVsCodeApi', '__TAURI__', 'isTauri', 'window.vscode']) {
    assert.equal(app.includes(word), false, `App.svelte names ${word}`);
  }
});
