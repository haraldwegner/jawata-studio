import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { quitExits, progressLine, endedDecision, runInOrder, firstDialog } from './quitDialog.ts';

test('FIX1: a run that ends with exit 3 after the person pressed Cancel closes the dialog and shows nothing', () => {
  const d = endedDecision(3, true, 'COMPACT cancelled');
  assert.deepEqual(d.labels, []);
});

test('FIX1: a run that ends with exit 4 without a Cancel shows Quit and Cancel with the last line', () => {
  const d = endedDecision(4, false, 'COMPACT held: store in use');
  assert.deepEqual(d.labels, ['Quit', 'Cancel']);
  assert.equal(d.failure, 'COMPACT held: store in use');
});

test('FIX1: exit 0 closes the dialog', () => {
  assert.deepEqual(endedDecision(0, false, 'COMPACT done').labels, []);
});

test('FIX2: the action is asked only after the listener step has finished', async () => {
  const order = [];
  await runInOrder(
    async () => {
      await new Promise((resolve) => setTimeout(resolve, 20));
      order.push('listen');
    },
    async () => {
      order.push('act');
    }
  );
  assert.deepEqual(order, ['listen', 'act']);
});

test('FIX3: a window quit with services and the tray on asks the hide-to-tray question first', () => {
  assert.equal(firstDialog('window', 2, true, true), 'hide-to-tray');
});

test('FIX3: a window quit with services and the tray off shows the three exits', () => {
  assert.equal(firstDialog('window', 2, false, true), 'three-exits');
});

test('FIX3: a window quit with no service shows the three exits', () => {
  assert.equal(firstDialog('window', 0, true, true), 'three-exits');
});

test('FIX3: a quit from the tray with no service shows the three exits', () => {
  assert.equal(firstDialog('tray', 0, true, true), 'three-exits');
});

test('FIX3: a quit from the tray with services and a compactable store shows the three exits, as the window quit does', () => {
  assert.equal(firstDialog('tray', 2, true, true), 'three-exits');
  assert.equal(firstDialog('tray', 2, false, true), 'three-exits');
  assert.equal(firstDialog('window', 2, false, true), 'three-exits');
});

test('FIX3: the exits of a quit from the tray with services are Cancel, Stop and quit, Stop, compact and quit, in that order', () => {
  assert.deepEqual(quitExits(2, true), ['Cancel', 'Stop and quit', 'Stop, compact and quit']);
});

test('FIX3: a tray quit with services and a store that cannot be compacted has no compact exit and keeps the tray stop question', () => {
  assert.equal(quitExits(2, false), null);
  assert.equal(firstDialog('tray', 2, true, false), 'tray-stop');
});

test('FIX3: with storeCompactable false every case is the old path', () => {
  assert.equal(firstDialog('window', 0, true, false), 'quit-confirm');
  assert.equal(firstDialog('window', 2, true, false), 'hide-to-tray');
  assert.equal(firstDialog('window', 2, false, false), 'stop-confirm');
  assert.equal(firstDialog('tray', 0, true, false), 'quit-confirm');
  assert.equal(firstDialog('tray', 2, true, false), 'tray-stop');
});

test('P5: with no service running and a compactable store the quit dialog offers three exits', () => {
  assert.deepEqual(quitExits(0, true), ['Cancel', 'Quit', 'Compact and quit']);
});

test('P5: with services running the quit dialog offers Cancel, Stop and quit, Stop, compact and quit', () => {
  assert.deepEqual(quitExits(2, true), ['Cancel', 'Stop and quit', 'Stop, compact and quit']);
});

test('P5: a store that cannot be compacted keeps the old two-button path', () => {
  assert.equal(quitExits(0, false), null);
  assert.equal(quitExits(2, false), null);
});

test('P6: the progress line shows the last COMPACT line it was given', () => {
  assert.equal(progressLine(['COMPACT store /x 10 bytes', 'COMPACT counted 3 entries']), 'COMPACT counted 3 entries');
  assert.equal(progressLine(['noise', 'COMPACT done: 1 -> 1 bytes in 0 s, 0 entries', 'more noise']), 'COMPACT done: 1 -> 1 bytes in 0 s, 0 entries');
  assert.equal(progressLine([]), '');
});

test('the QuitAction names compactAndQuit and cancelCompaction in types.ts, the adapter and the vendored port.d.ts', () => {
  for (const file of ['src/lib/api/types.ts', 'src/lib/api/tauriAdapter.ts', 'vendor/jawata-screens-port/dist/port.d.ts']) {
    const text = readFileSync(file, 'utf8');
    for (const action of ['compactAndQuit', 'cancelCompaction']) {
      assert.ok(text.includes(action), `${file} names ${action}`);
    }
  }
});
