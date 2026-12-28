import { test } from 'node:test';
import assert from 'node:assert/strict';
import { PORT_CALLS } from '@jawata/screens-port';
import { ANSWERED, UNSUPPORTED, TauriAdapter } from './api/tauriAdapter.ts';

const portNames = Object.keys(PORT_CALLS);

test('ANSWERED and UNSUPPORTED together are the 73 names of PORT_CALLS and share no name', () => {
  const all = [...ANSWERED, ...UNSUPPORTED];
  assert.equal(all.length, 73);
  assert.equal(new Set(all).size, 73);
  assert.deepEqual([...all].sort(), [...portNames].sort());
});

test('every PORT_CALLS name is a method of TauriAdapter', () => {
  for (const name of portNames) {
    assert.equal(typeof TauriAdapter.prototype[name], 'function', `${name} is not a method`);
  }
});

test('every UNSUPPORTED method rejects with a message ending "is not supported by the Tauri host"', async () => {
  for (const name of UNSUPPORTED) {
    const adapter = new TauriAdapter();
    await assert.rejects(() => adapter[name](), (error) => {
      assert.match(error.message, /is not supported by the Tauri host$/, name);
      return true;
    });
  }
});

test('conversationBrains is unsupported; openDialog, saveDialog, version and theme are answered', () => {
  assert.ok(UNSUPPORTED.includes('conversationBrains'));
  for (const name of ['openDialog', 'saveDialog', 'version', 'theme']) {
    assert.ok(ANSWERED.includes(name), `${name} is not answered`);
    assert.ok(!UNSUPPORTED.includes(name), `${name} is unsupported`);
  }
});
