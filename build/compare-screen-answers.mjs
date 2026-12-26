// Compares the answers of the screen calls with the recorded fixtures, by SHAPE.
//
// WHY IT EXISTS (sprint 28l C4 studio, piece 3, instruments 2a and 2c). The live comparison
// (build/live-screens-compare.sh) asks the real engine and the studio's door each screen call and writes one answers
// file. This module compares that file with the recorded fixtures of the engine's comparison tests. A live workspace
// answers other values than the fixtures' canned inputs, so only the SHAPE is compared: the keys of the answer, the keys
// of every row of a list, nested objects recursively, and for a plain list only that the answer is a list. Fixed values
// are not compared.
//
// Usage:  node build/compare-screen-answers.mjs --fixtures <folder> --answers <file> [--synthesize <file>] [--host-only a,b] [--state-fields call:path,...]
//         node build/compare-screen-answers.mjs --fixtures <folder> --synthesize <file>      (writes an answers file from the fixtures)
// Exit:   0 when no call is DIFF, MISSING or ERROR; 1 otherwise; 2 when the command line is wrong.
// Runs under node --experimental-strip-types: plain JavaScript only, no enums, no parameter properties.

import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// The top-level keys of a fixture's topKeys that hold a list of rows (the seats of the seats view).
const ROW_LIST_KEYS = new Set(['seats']);

const ANY = { t: 'any' };
const LEAF = { t: 'leaf' };

function isObject(value) {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function isContainer(value) {
  return value !== null && typeof value === 'object';
}

// Drops the host-only keys (by name, at any depth) and the host-only paths of one call ("call:a.b" drops key b under a).
function strip(value, hostOnly, paths) {
  if (Array.isArray(value)) return value.map((item) => strip(item, hostOnly, []));
  if (isObject(value)) {
    const out = {};
    for (const [key, item] of Object.entries(value)) {
      if (!hostOnly.has(key)) out[key] = strip(item, hostOnly, []);
    }
    for (const path of paths) removePath(out, path);
    return out;
  }
  return value;
}

function removePath(object, path) {
  const [first, ...rest] = path;
  if (!isObject(object) || !(first in object)) return;
  if (rest.length === 0) delete object[first];
  else removePath(object[first], rest);
}

// The shape a set of recorded samples at one position allows. null samples say nothing (ANY); a key present in only
// some of the objects is optional; a key present in every object is required.
function specOf(samples) {
  const present = samples.filter((sample) => sample !== null && sample !== undefined);
  if (present.length === 0) return ANY;
  if (present.every((sample) => !isContainer(sample))) return LEAF;
  if (present.every((sample) => Array.isArray(sample))) {
    const elements = present.flatMap((sample) => sample);
    return { t: 'array', items: elements.length > 0 ? specOf(elements) : ANY };
  }
  if (present.every(isObject)) {
    const names = [...new Set(present.flatMap((object) => Object.keys(object)))];
    const keys = {};
    for (const name of names) {
      const subs = present.filter((object) => name in object).map((object) => object[name]);
      keys[name] = { spec: specOf(subs), optional: subs.length < present.length };
    }
    return { t: 'object', keys };
  }
  return ANY;
}

function label(path) {
  return path === '' ? '(root)' : path;
}

function joinPath(path, key) {
  return path === '' ? key : `${path}.${key}`;
}

function check(spec, value, path, problems) {
  if (spec.t === 'any') return;
  if (spec.t === 'leaf') {
    if (isContainer(value)) {
      problems.push(`type ${label(path)}: expected a value, answer is ${Array.isArray(value) ? 'a list' : 'an object'}`);
    }
    return;
  }
  if (spec.t === 'array') {
    if (!Array.isArray(value)) {
      problems.push(`type ${label(path)}: expected a list`);
      return;
    }
    for (const element of value) check(spec.items, element, `${path}[]`, problems);
    return;
  }
  if (!isObject(value)) {
    problems.push(`type ${label(path)}: expected an object`);
    return;
  }
  for (const [name, entry] of Object.entries(spec.keys)) {
    if (name in value) check(entry.spec, value[name], joinPath(path, name), problems);
    else if (!entry.optional) problems.push(`missing ${joinPath(path, name)}`);
  }
  for (const name of Object.keys(value)) {
    if (!(name in spec.keys)) problems.push(`extra ${joinPath(path, name)}`);
  }
}

function rowSample(rowKeys, fixedRows) {
  const row = {};
  for (const key of rowKeys) row[key] = null;
  for (const fixedRow of Object.values(fixedRows ?? {})) {
    for (const key of Object.keys(fixedRow)) {
      if (!(key in row)) row[key] = null;
    }
  }
  return row;
}

// The recorded sample of one fixture call: its answer, or the shape its rows and top keys record.
function sampleOf(name, entry) {
  if ('answer' in entry) return entry.answer;
  if (Array.isArray(entry.topKeys)) {
    const sample = {};
    for (const key of entry.topKeys) {
      sample[key] = ROW_LIST_KEYS.has(key) && Array.isArray(entry.rowKeys)
        ? [rowSample(entry.rowKeys, entry.fixedRows)]
        : null;
    }
    return sample;
  }
  if (Array.isArray(entry.rowKeys) && String(entry.shape).startsWith('array')) {
    return [rowSample(entry.rowKeys, entry.fixedRows)];
  }
  throw new Error(`fixture ${name} records no shape this module reads`);
}

// Answers whether a fixture entry records a shape sampleOf reads: an answer, the top keys, or a row list with a shape that starts with array.
function recordsShape(entry) {
  return 'answer' in entry || Array.isArray(entry.topKeys) || (Array.isArray(entry.rowKeys) && String(entry.shape).startsWith('array'));
}

// The calls the live run does not call, with the reason each is reported with. The live script reads this table through
// --print-skipped, so the names and reasons live only here.
const NOT_RUN_REASON = 'not run here: fetches a release over the network, or starts, stops or reloads every runtime (door_calls.rs UNSAFE, NO_JAR)';
const DESTRUCTIVE_REASON = 'destroys data or ends processes; no recorded fixture; run only by its own test';
export const SKIPPED_CALLS = new Map([
  ['downloadOrUpdateJawata', NOT_RUN_REASON],
  ['startAllRuntimes', NOT_RUN_REASON],
  ['stopAllRuntimes', NOT_RUN_REASON],
  ['reloadAllRuntimes', NOT_RUN_REASON],
  ['probeServices', NOT_RUN_REASON],
  ['deleteWorkspace', DESTRUCTIVE_REASON],
  ['deleteProject', DESTRUCTIVE_REASON],
  ['deleteAllProjects', DESTRUCTIVE_REASON],
  ['cleanLogs', DESTRUCTIVE_REASON],
  ['cleanWorkspaces', DESTRUCTIVE_REASON],
  ['cleanGeneratedData', DESTRUCTIVE_REASON],
  ['forgetEclipseWorkspace', DESTRUCTIVE_REASON],
  ['stopRuntime', DESTRUCTIVE_REASON],
  ['deployToAgents', DESTRUCTIVE_REASON],
  ['deploySeats', DESTRUCTIVE_REASON],
  ['redetectMcpClientPaths', DESTRUCTIVE_REASON],
]);

export function compareAnswers(fixtures, answers, options = {}) {
  const hostEntries = options.hostOnly ?? [];
  const hostOnly = new Set(hostEntries.filter((entry) => !entry.includes(':')));
  const hostPathsOf = (name) => hostEntries
    .filter((entry) => entry.startsWith(`${name}:`))
    .map((entry) => entry.slice(name.length + 1).split('.'));
  // The calls the manager owns and the engine does not answer: their old fixtures are not compared (arch-10).
  const managerOnly = new Set(options.managerOnly ?? []);
  const names = [...new Set([...Object.keys(fixtures).filter((name) => recordsShape(fixtures[name])), ...Object.keys(answers)])];
  const results = [];
  const counts = { equal: 0, diff: 0, noFixture: 0, missing: 0, skipped: 0, error: 0 };
  for (const name of names) {
    const fixture = fixtures[name];
    const answer = answers[name];
    if (SKIPPED_CALLS.has(name)) {
      results.push({ call: name, status: 'SKIPPED', reason: SKIPPED_CALLS.get(name) });
      counts.skipped++;
    } else if (!answer) {
      results.push({ call: name, status: 'MISSING' });
      counts.missing++;
    } else if (answer.skipped !== undefined) {
      results.push({ call: name, status: 'SKIPPED', reason: answer.skipped });
      counts.skipped++;
    } else if (answer.ok === false || answer.error !== undefined) {
      results.push({ call: name, status: 'ERROR', message: answer.error ?? 'the call did not answer' });
      counts.error++;
    } else if (!fixture || !recordsShape(fixture) || managerOnly.has(name)) {
      results.push({ call: name, status: 'NO_FIXTURE' });
      counts.noFixture++;
    } else {
      const problems = [];
      const paths = hostPathsOf(name);
      const spec = specOf([strip(sampleOf(name, fixture), hostOnly, paths)]);
      check(spec, strip(answer.answer, hostOnly, paths), '', problems);
      if (problems.length === 0) {
        results.push({ call: name, status: 'EQUAL' });
        counts.equal++;
      } else {
        results.push({ call: name, status: 'DIFF', problems: [...new Set(problems)] });
        counts.diff++;
      }
    }
  }
  const ok = counts.diff === 0 && counts.missing === 0 && counts.error === 0;
  return { results, counts, ok };
}

export function synthesizeAnswers(fixtures) {
  const answers = {};
  for (const [name, entry] of Object.entries(fixtures)) {
    if (!recordsShape(entry)) continue; // an entry with inputs only has no answer to synthesize
    const answer = JSON.parse(JSON.stringify(sampleOf(name, entry)));
    answers[name] = { source: entry.source, ok: true, answer };
  }
  return answers;
}

export function loadFixtures(folder) {
  const fixtures = {};
  const files = readdirSync(folder).filter((file) => file.endsWith('.json')).sort();
  for (const file of files) {
    const document = JSON.parse(readFileSync(join(folder, file), 'utf8'));
    const source = file.startsWith('group2') ? 'studio' : 'engine';
    for (const [name, entry] of Object.entries(document.calls ?? {})) {
      if (fixtures[name]) throw new Error(`call ${name} is recorded twice (${file})`);
      fixtures[name] = { ...entry, source };
    }
  }
  return fixtures;
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    if (flag === '--help') args.help = true;
    else if (flag === '--fixtures') args.fixtures = argv[++i];
    else if (flag === '--answers') args.answers = argv[++i];
    else if (flag === '--synthesize') args.synthesize = argv[++i];
    else if (flag === '--host-only') args.hostOnly = (argv[++i] ?? '').split(',').filter(Boolean);
    else if (flag === '--state-fields') args.stateFields = (argv[++i] ?? '').split(',').filter(Boolean);
    else if (flag === '--manager-only') args.managerOnly = (argv[++i] ?? '').split(',').filter(Boolean);
    else if (flag === '--values') args.values = true;
    else if (flag === '--other') args.other = argv[++i];
    else args.unknown = flag;
  }
  return args;
}

function usage() {
  return 'usage: node build/compare-screen-answers.mjs --fixtures <folder> --answers <file> [--synthesize <file>] [--host-only a,b] [--manager-only a,b] [--state-fields call:path,...] [--values --other <file>]';
}

function main(argv) {
  if (argv[0] === '--print-skipped') {
    for (const [name, reason] of SKIPPED_CALLS) console.log(`${name}\t${reason}`);
    return 0;
  }
  const args = parseArgs(argv);
  if (args.help) {
    console.log(usage());
    return 0;
  }
  if (!args.fixtures || args.unknown) {
    console.error(usage());
    return 2;
  }
  if (Boolean(args.values) !== (args.other !== undefined)) {
    console.error(usage());
    return 2;
  }
  const fixtures = loadFixtures(args.fixtures);
  if (args.synthesize) {
    writeFileSync(args.synthesize, `${JSON.stringify(synthesizeAnswers(fixtures), null, 2)}\n`);
    console.log(`WROTE ${args.synthesize} ${Object.keys(fixtures).length} calls`);
    if (!args.answers) return 0;
  }
  if (!args.answers) {
    console.error(usage());
    return 2;
  }
  const answers = JSON.parse(readFileSync(args.answers, 'utf8'));
  const result = compareAnswers(fixtures, answers, { hostOnly: args.hostOnly ?? [], managerOnly: args.managerOnly ?? [] });
  for (const row of result.results) {
    if (row.status === 'DIFF') console.log(`DIFF ${row.call}: ${row.problems.join('; ')}`);
    else if (row.status === 'SKIPPED') console.log(`SKIPPED ${row.call}: ${row.reason}`);
    else if (row.status === 'ERROR') console.log(`ERROR ${row.call}: ${row.message}`);
    else console.log(`${row.status} ${row.call}`);
  }
  let values = null;
  if (args.values) {
    values = compareValues(answers, JSON.parse(readFileSync(args.other, 'utf8')), { hostOnly: args.hostOnly ?? [], stateFields: args.stateFields ?? [] });
    for (const row of values.results) {
      if (row.status === 'VALUEDIFF') console.log(`VALUEDIFF ${row.call} ${row.path} studio=${JSON.stringify(row.studio)} other=${JSON.stringify(row.other)}`);
      else if (row.status === 'VALUESKIP') console.log(`VALUESKIP ${row.call}: ${row.reason}`);
      else if (row.status === 'VALUESTATE') console.log(`VALUESTATE ${row.call} ${row.path} studio=${JSON.stringify(row.studio)} other=${JSON.stringify(row.other)}`);
      else if (row.status === 'VALUEEQUAL') console.log(`VALUEEQUAL ${row.call}`);
    }
  }
  const c = result.counts;
  const valueTail = values
    ? ` valuediff=${values.counts.valueDiff} valueskip=${values.counts.valueSkip} valueequal=${values.counts.valueEqual} valuestate=${values.counts.valueState}`
    : '';
  console.log(`COUNTS equal=${c.equal} diff=${c.diff} no_fixture=${c.noFixture} missing=${c.missing} skipped=${c.skipped} error=${c.error}${valueTail}`);
  return result.ok && (values === null || values.ok) ? 0 : 1;
}

// The keys whose values differ from run to run by nature, so they are left out of the value comparison, at any depth.
export const VALUE_EXCLUDED_KEYS = new Map([
  // timestamps: when something happened, different on every run
  ['engineActivity', 'a live activity line of the engine, different on every run'],
  ['timestamp', 'a timestamp'],
  ['startedAt', 'a timestamp: when the workspace or the runtime started'],
  ['updatedAt', 'a timestamp'],
  ['createdAt', 'a timestamp'],
  // durations
  ['durationMs', 'the duration of one call'],
  ['millis', 'the duration of one store call'],
  ['elapsed', 'the elapsed time of one run'],
  // process ids, ports and tokens
  ['pid', 'a process id'],
  ['port', 'a network port'],
  ['token', 'a session token'],
]);

// Two entries may be compared only when both answered ok and the call is not in the skipped table.
function answeredOk(entry) {
  return entry !== undefined && entry.ok === true && entry.error === undefined && entry.skipped === undefined;
}

// The 13 digits a name ends with when each side made it at its own time: replaced by <ms> before a string or a key is compared.
const MS_SUFFIX = /-\d{13}$/;
function msNormal(text) {
  return text.replace(MS_SUFFIX, '-<ms>');
}

// Lists the leaves where two values differ, one row per leaf. A string beginning with /tmp/ on both sides is not a difference,
// nor is a string or an object key that differs only by its millisecond suffix.
function diffLeaves(studio, other, path, out) {
  if (typeof studio === 'string' && typeof other === 'string' && studio.startsWith('/tmp/') && other.startsWith('/tmp/')) return;
  if (typeof studio === 'string' && typeof other === 'string' && msNormal(studio) === msNormal(other)) return;
  if (isContainer(studio) && isContainer(other) && Array.isArray(studio) === Array.isArray(other)) {
    if (Array.isArray(studio)) {
      const length = Math.max(studio.length, other.length);
      for (let i = 0; i < length; i++) diffLeaves(studio[i], other[i], [...path, String(i)], out);
    } else {
      const keysOf = (object) => new Map(Object.keys(object).map((key) => [msNormal(key), key]));
      const studioKeys = keysOf(studio);
      const otherKeys = keysOf(other);
      const names = [...new Set([...studioKeys.keys(), ...otherKeys.keys()])].sort();
      for (const name of names) {
        const studioKey = studioKeys.get(name);
        const otherKey = otherKeys.get(name);
        diffLeaves(
          studioKey === undefined ? undefined : studio[studioKey],
          otherKey === undefined ? undefined : other[otherKey],
          [...path, studioKey ?? otherKey],
          out,
        );
      }
    }
    return;
  }
  if (studio !== other) out.push({ path: path.join('.'), studio, other });
}

// The studio's door answers its raw body {"ok": <answer>} where the other recorder holds the bare <answer>, so an object whose only key is ok gives its value, once.
function unwrapOk(answer) {
  if (answer !== null && typeof answer === 'object' && !Array.isArray(answer) && Object.keys(answer).length === 1 && Object.keys(answer)[0] === 'ok') {
    return answer.ok;
  }
  return answer;
}

// The --state-fields entries as { call, path }, split at the first colon; an entry without a colon is left out.
function stateFieldsOf(entries) {
  return entries
    .filter((entry) => entry.indexOf(':') > 0)
    .map((entry) => {
      const at = entry.indexOf(':');
      return { call: entry.slice(0, at), path: entry.slice(at + 1) };
    });
}

// A leaf is a state field when an entry names its call and its path, or a path above it.
function isStateLeaf(stateFields, call, path) {
  return stateFields.some((field) => field.call === call && (path === field.path || path.startsWith(`${field.path}.`)));
}

export function compareValues(answers, other, options = {}) {
  const hostEntries = options.hostOnly ?? [];
  const hostOnly = new Set([...hostEntries.filter((entry) => !entry.includes(':')), ...VALUE_EXCLUDED_KEYS.keys()]);
  const hostPathsOf = (name) => hostEntries
    .filter((entry) => entry.startsWith(`${name}:`))
    .map((entry) => entry.slice(name.length + 1).split('.'));
  const names = [...new Set([...Object.keys(answers), ...Object.keys(other)])];
  const results = [];
  const counts = { valueEqual: 0, valueDiff: 0, valueSkip: 0, valueState: 0 };
  const stateFields = stateFieldsOf(options.stateFields ?? []);
  for (const name of names) {
    const studioEntry = answers[name];
    const otherEntry = other[name];
    if (SKIPPED_CALLS.has(name)) {
      results.push({ call: name, status: 'VALUESKIP', reason: SKIPPED_CALLS.get(name) });
      counts.valueSkip++;
    } else if (studioEntry === undefined || otherEntry === undefined) {
      results.push({ call: name, status: 'VALUESKIP', reason: 'the call is answered on one side only' });
      counts.valueSkip++;
    } else if (!answeredOk(studioEntry) || !answeredOk(otherEntry)) {
      results.push({ call: name, status: 'VALUESKIP', reason: 'the call did not answer ok on both sides' });
      counts.valueSkip++;
    } else {
      const paths = hostPathsOf(name);
      const leaves = [];
      diffLeaves(strip(unwrapOk(studioEntry.answer), hostOnly, paths), strip(otherEntry.answer, hostOnly, paths), [], leaves);
      if (leaves.length === 0) {
        results.push({ call: name, status: 'VALUEEQUAL' });
        counts.valueEqual++;
      } else {
        for (const leaf of leaves) {
          if (isStateLeaf(stateFields, name, leaf.path)) {
            results.push({ call: name, status: 'VALUESTATE', path: leaf.path, studio: leaf.studio, other: leaf.other });
            counts.valueState++;
          } else {
            results.push({ call: name, status: 'VALUEDIFF', path: leaf.path, studio: leaf.studio, other: leaf.other });
            counts.valueDiff++;
          }
        }
      }
    }
  }
  return { results, counts, ok: counts.valueDiff === 0 };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
