// Sprint 28l S7r step 0 (row 28l-s7r-3): the studio keeps its 16 Svelte screens until
// 28m's M3. A merge of the old branch 28l-s7 would take them all out of src at once;
// this test refuses that before any push.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = join(dirname(fileURLToPath(import.meta.url)), '..');

function svelteFiles(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return svelteFiles(path);
    return entry.name.endsWith('.svelte') ? [path] : [];
  });
}

test('the studio keeps its 16 Svelte screens in src', () => {
  const files = svelteFiles(src);
  assert.ok(
    files.length >= 16,
    `src holds ${files.length} .svelte files; the studio keeps all 16 screens until 28m's M3 (RD32)`,
  );
});
