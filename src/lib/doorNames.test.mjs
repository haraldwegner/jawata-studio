import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { PORT_CALLS } from '@jawata/screens-port';
import { PORT_CALL_NAMES } from './api/tauriAdapter.ts';

const DOOR_SRC = readFileSync(new URL('../../src-tauri/src/manager_service/call_table.rs', import.meta.url), 'utf8');
const EXPECTED = 46;
/** Manager-owned port calls the door does not serve yet: none; licenseStatus is served by the door (option (a), S11). */
const NOT_BUILT = [];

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

function checkNames(doorSource, portCalls, adapterNames) {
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
    if (!ports.includes(name) && !NOT_BUILT.includes(name)) {
      problems.push(`missing from the door table: ${name}`);
    }
  }
  for (const port of ports) {
    if (!managed.includes(port)) {
      problems.push(`not manager-owned: ${port}`);
    }
  }
  for (const port of ports) {
    if (!adapterNames.includes(port)) {
      problems.push(`not sent through port_call by the adapter: ${port}`);
    }
  }
  for (const name of adapterNames) {
    if (!ports.includes(name)) {
      problems.push(`not served by the door: ${name}`);
    }
  }
  return problems;
}

test('the door serves exactly the 44 manager-owned calls of PORT_CALLS that are built', () => {
  const ports = doorPairs(DOOR_SRC).map((pair) => pair[0]);
  assert.equal(new Set(ports).size, ports.length);
  assert.equal(ports.length, EXPECTED);
  assert.deepEqual([...ports].sort(), managedNames().filter((name) => !NOT_BUILT.includes(name)).sort());
});

test('the adapter sends exactly the 44 port names of the door table through port_call', () => {
  const ports = doorPairs(DOOR_SRC).map((pair) => pair[0]);
  assert.equal(ports.length, EXPECTED);
  assert.deepEqual([...PORT_CALL_NAMES].sort(), [...ports].sort());
});

test('the check names a port name that is missing from the door table', () => {
  const withoutGetDashboard = DOOR_SRC.replace(/^.*"getDashboard".*\n/m, '');
  const problems = checkNames(withoutGetDashboard, PORT_CALLS, PORT_CALL_NAMES);
  assert.ok(problems.some((p) => p.includes('getDashboard')), `no problem names getDashboard: ${problems}`);
  assert.ok(problems.some((p) => p.includes('45')), `no count problem: ${problems}`);
});

test('the manager-owned names the door does not serve are exactly NOT_BUILT', () => {
  const ports = doorPairs(DOOR_SRC).map((pair) => pair[0]);
  const unserved = managedNames().filter((name) => !ports.includes(name));
  assert.deepEqual(unserved.sort(), [...NOT_BUILT].sort());
});

test('the check names the one port name that the adapter does not send through port_call', () => {
  const withoutAdapterName = PORT_CALL_NAMES.filter((name) => name !== 'getDashboard');
  const problems = checkNames(DOOR_SRC, PORT_CALLS, withoutAdapterName);
  assert.equal(problems.length, 1, `expected exactly one problem: ${problems}`);
  assert.ok(problems[0].includes('getDashboard'), `problem does not name getDashboard: ${problems[0]}`);
});
