import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CALLS } from '@jawata/screens-port';

const DOOR_SRC = readFileSync(new URL('../../src-tauri/src/manager_service/call_table.rs', import.meta.url), 'utf8');
const TAURI_SRC = readFileSync(new URL('./api/tauri.ts', import.meta.url), 'utf8');
const EXPECTED = 38;

function doorPairs(doorSource) {
  const lines = doorSource.split('\n');
  const start = lines.findIndex((line) => line.includes('DOOR_CALL_NAMES'));
  const pairs = [];
  if (start < 0) return pairs;
  for (let i = start + 1; i < lines.length && lines[i].trim() !== '];'; i++) {
    const match = lines[i].match(/^\s*\("([^"]+)",\s*"([^"]+)"\),?\s*$/);
    if (match) pairs.push([match[1], match[2]]);
  }
  return pairs;
}

function managedNames(portCalls = PORT_CALLS) {
  return Object.keys(portCalls).filter((name) => portCalls[name].owner === 'manager');
}

function invokes(tauriSource, command) {
  const pattern = new RegExp(`invoke(<[^>]*>)?\\("${command}"`);
  return pattern.test(tauriSource);
}

function checkNames(doorSource, portCalls, tauriSource) {
  const pairs = doorPairs(doorSource);
  const managed = managedNames(portCalls);
  const problems = [];
  if (pairs.length !== EXPECTED) {
    problems.push(`door table holds ${pairs.length} pairs, expected ${EXPECTED}`);
  }
  const ports = pairs.map((pair) => pair[0]);
  if (new Set(ports).size !== ports.length) {
    problems.push('door table holds a duplicate port name');
  }
  for (const name of managed) {
    if (!ports.includes(name)) {
      problems.push(`missing from the door table: ${name}`);
    }
  }
  for (const port of ports) {
    if (!managed.includes(port)) {
      problems.push(`not manager-owned: ${port}`);
    }
  }
  for (const [, command] of pairs) {
    if (!invokes(tauriSource, command)) {
      problems.push(`not invoked by tauri.ts: ${command}`);
    }
  }
  return problems;
}

test('the door serves exactly the 38 manager-owned calls of PORT_CALLS', () => {
  const ports = doorPairs(DOOR_SRC).map((pair) => pair[0]);
  assert.equal(new Set(ports).size, ports.length);
  assert.equal(ports.length, EXPECTED);
  assert.deepEqual([...ports].sort(), [...managedNames()].sort());
});

test('every command of the door table is invoked by tauri.ts under that name', () => {
  const pairs = doorPairs(DOOR_SRC);
  assert.equal(pairs.length, EXPECTED);
  for (const [, command] of pairs) {
    assert.ok(invokes(TAURI_SRC, command), `tauri.ts does not invoke ${command}`);
  }
});

test('the check names a port name that is missing from the door table', () => {
  const withoutGetDashboard = DOOR_SRC.replace(/^.*"getDashboard".*\n/m, '');
  const problems = checkNames(withoutGetDashboard, PORT_CALLS, TAURI_SRC);
  assert.ok(problems.some((p) => p.includes('getDashboard')), `no problem names getDashboard: ${problems}`);
  assert.ok(problems.some((p) => p.includes('37')), `no count problem: ${problems}`);
});

test('the check names a command that tauri.ts does not invoke', () => {
  const broken = DOOR_SRC.replace(/\("getDashboard", "get_dashboard"\)/, '("getDashboard", "get_dashboardx")');
  const problems = checkNames(broken, PORT_CALLS, TAURI_SRC);
  assert.equal(problems.length, 1, `expected exactly one problem: ${problems}`);
  assert.ok(problems[0].includes('get_dashboardx'), `problem does not name get_dashboardx: ${problems[0]}`);
});
