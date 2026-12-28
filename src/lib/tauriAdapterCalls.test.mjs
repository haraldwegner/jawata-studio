import { test } from 'node:test';
import assert from 'node:assert/strict';
import * as adapterModule from './api/tauriAdapter.ts';
import { PORT_CALLS } from '@jawata/screens-port';

const { TauriAdapter, PORT_CALL_NAMES, ANSWERED, UNSUPPORTED } = adapterModule;

function recorder() {
  const calls = [];
  const fake = async (command, args) => {
    calls.push({ command, args });
    return { echo: true };
  };
  return { calls, fake };
}

const SETTINGS = { theme: 'dark' };
const INPUT = { name: 'p' };

// [port name, sample arguments, the args object the port_call must carry]
const MANAGED = [
  ['updateSettings', [SETTINGS], { input: SETTINGS }],
  ['workflowView', [], {}],
  ['getDashboard', [], {}],
  ['addProject', [INPUT], { input: INPUT }],
  ['setProjectWorkspace', [INPUT], { input: INPUT }],
  ['renameWorkspace', [INPUT], { input: INPUT }],
  ['setWorkspaceMaxHeap', ['ws', 2048], { workspaceName: 'ws', maxHeapMb: 2048 }],
  ['setWorkspacePlansFolder', ['ws', '/p'], { workspaceName: 'ws', folder: '/p' }],
  ['setWorkspaceDebuggable', ['ws', true], { workspaceName: 'ws', debuggable: true }],
  ['deleteWorkspace', ['ws'], { workspaceName: 'ws' }],
  ['renameProject', [INPUT], { input: INPUT }],
  ['deleteProject', ['p1'], { projectId: 'p1' }],
  ['startAllRuntimes', [], {}],
  ['stopAllRuntimes', [], {}],
  ['reloadAllRuntimes', [], {}],
  ['startWorkspaces', [['ws']], { workspaceNames: ['ws'] }],
  ['fleetStartRunning', [], {}],
  ['deleteAllProjects', [], {}],
  ['discoverWorkspaceProjects', ['/w.code-workspace'], { workspaceFile: '/w.code-workspace' }],
  ['scanFolderForProjects', ['/f'], { folder: '/f' }],
  ['importWorkspaceProjects', [INPUT], { input: INPUT }],
  ['permissionsView', [], {}],
  ['savePermissions', [['a'], ['b'], ['c'], 'ask'], { allow: ['a'], deny: ['b'], environment: ['c'], shellWithoutHooks: 'ask' }],
  ['redetectMcpClientPaths', [], {}],
  ['downloadOrUpdateJawata', [], {}],
  ['startRuntime', ['p1'], { projectId: 'p1' }],
  ['stopRuntime', ['p1'], { projectId: 'p1' }],
  ['getRuntimeStatus', ['p1'], { projectId: 'p1' }],
  ['getServicesInventory', [], {}],
  ['cleanLogs', [], {}],
  ['cleanWorkspaces', [], {}],
  ['cleanGeneratedData', [], {}],
  ['probeServices', [], {}],
  ['deployToAgents', [INPUT], { input: INPUT }],
  ['deploySeats', [], {}],
  ['workspaceReadability', [], {}],
  ['eclipseWorkspaces', [], {}],
  ['forgetEclipseWorkspace', ['/e'], { path: '/e' }],
  ['editorUpdatePrompts', [], {}],
  ['answerEditorUpdate', ['id1', true], { id: 'id1', update: true }],
  ['resolutionStatus', [], {}],
  ['engineVersions', [], {}],
  ['javaStatus', [], {}],
  ['languageVerticals', [], {}],
  ['clangdCheck', [], {}],
  ['licenseStatus', [], {}],
];

// [method, sample arguments, the Tauri command, the args it carries (undefined for no arguments)]
const TYPED = [
  ['knowledgeStatus', [], 'knowledge_status', undefined],
  ['fieldStatus', [], 'field_status', undefined],
  ['seatsView', [], 'seats_view', undefined],
  ['startupProblem', [], 'startup_problem', undefined],
  ['getQuitPromptContext', [], 'get_quit_prompt_context', undefined],
  ['editorTheme', [], 'editor_theme', undefined],
  ['seatChange', ['s1', INPUT], 'seat_change', { seat: 's1', change: INPUT }],
  ['brainsStatus', [['b1']], 'brains_status', { ids: ['b1'] }],
  ['brainProbe', ['b1', 'm1'], 'brain_probe', { brain: 'b1', model: 'm1' }],
  ['conversationModels', ['b1'], 'conversation_models', { brain: 'b1' }],
  ['setAutostartOnBoot', [true], 'set_autostart_on_boot', { enabled: true }],
  ['performQuitAction', ['quit'], 'perform_quit_action', { action: 'quit' }],
  ['brainConnect', ['b1'], 'brain_connect', { brain: 'b1' }],
  ['seatConfigSave', ['c1'], 'seat_config_save', { name: 'c1' }],
  ['seatConfigApply', ['c1'], 'seat_config_apply', { name: 'c1' }],
  ['fieldSetSilence', [true], 'field_set_silence', { workspace: null, nudges: null, silenced: true }],
];

test('each of the 46 managed calls is sent as one port_call carrying its port name and its arguments', async () => {
  for (const [name, sample, expected] of MANAGED) {
    const { calls, fake } = recorder();
    const adapter = new TauriAdapter(fake);
    await adapter[name](...sample);
    assert.equal(calls.length, 1, `${name} recorded ${calls.length} calls`);
    assert.equal(calls[0].command, 'port_call', `${name} is sent as ${calls[0].command}`);
    assert.deepStrictEqual(calls[0].args, { name, args: expected }, `${name} carries the wrong arguments`);
  }
});

test('PORT_CALL_NAMES holds the 46 manager-owned names of PORT_CALLS, and no others', () => {
  const managed = Object.keys(PORT_CALLS).filter((name) => PORT_CALLS[name].owner === 'manager');
  assert.equal(PORT_CALL_NAMES.length, 46);
  assert.deepStrictEqual([...PORT_CALL_NAMES].sort(), [...managed].sort());
});

test('each of the 16 typed calls is sent under its own Tauri command, never as port_call', async () => {
  for (const [method, sample, command, expected] of TYPED) {
    const { calls, fake } = recorder();
    const adapter = new TauriAdapter(fake);
    await adapter[method](...sample);
    assert.equal(calls.length, 1, `${method} recorded ${calls.length} calls`);
    assert.notEqual(calls[0].command, 'port_call', `${method} went through port_call`);
    assert.equal(calls[0].command, command, `${method} is sent as ${calls[0].command}`);
    assert.deepStrictEqual(calls[0].args, expected, `${method} carries the wrong arguments`);
  }
});

test('experienceVerb sends the workspace apart and the verb and the rest as args of experience_verb', async () => {
  const { calls, fake } = recorder();
  const adapter = new TauriAdapter(fake);
  await adapter.experienceVerb('load', { workspace: 'w', limit: 5 });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].command, 'experience_verb');
  assert.deepStrictEqual(calls[0].args, { workspace: 'w', kind: 'load', args: { limit: 5 } });
});

test('UNSUPPORTED is conversationBrains and the six new unsupported calls; ANSWERED holds experienceVerb, fieldSetSilence and the three new managed names, and not conversationBrains; each unsupported call rejects and sends nothing', async () => {
  assert.deepStrictEqual([...UNSUPPORTED], ['conversationBrains', 'adapterInstall', 'ideUpdate', 'readDocument', 'writeDocument', 'studioInstall']);
  for (const name of ['javaStatus', 'languageVerticals', 'clangdCheck']) {
    assert.ok(ANSWERED.includes(name), `ANSWERED lacks ${name}`);
  }
  assert.ok(ANSWERED.includes('experienceVerb'), 'ANSWERED lacks experienceVerb');
  assert.ok(ANSWERED.includes('fieldSetSilence'), 'ANSWERED lacks fieldSetSilence');
  assert.ok(!ANSWERED.includes('conversationBrains'), 'ANSWERED holds conversationBrains');
  for (const name of UNSUPPORTED) {
    const { calls, fake } = recorder();
    const adapter = new TauriAdapter(fake);
    await assert.rejects(adapter[name](), /is not supported by the Tauri host$/);
    assert.equal(calls.length, 0, `${name} sent ${calls.length} calls`);
  }
});

test('fieldSetSilence takes the silenced value alone and records exactly one field_set_silence call with workspace null, nudges null and silenced false sent as false', async () => {
  const { calls, fake } = recorder();
  const adapter = new TauriAdapter(fake);
  await adapter.fieldSetSilence(false);
  assert.equal(calls.length, 1, `fieldSetSilence recorded ${calls.length} calls`);
  assert.equal(calls[0].command, 'field_set_silence');
  assert.deepStrictEqual(calls[0].args, { workspace: null, nudges: null, silenced: false });
});

test('each of the six new unsupported members rejects with a message that names the call and says it is not supported by the Tauri host', async () => {
  for (const name of ['adapterInstall', 'ideUpdate', 'readDocument', 'writeDocument', 'studioInstall']) {
    const { calls, fake } = recorder();
    const adapter = new TauriAdapter(fake);
    await assert.rejects(adapter[name]('x', 'y', 'z'), (err) => {
      assert.ok(err.message.includes(name), `${name} message does not name the call`);
      assert.ok(err.message.includes('is not supported by the Tauri host'), `${name} message lacks the sentence`);
      return true;
    });
    assert.equal(calls.length, 0, `${name} sent ${calls.length} calls`);
  }
});

test('the three new managed members javaStatus, languageVerticals and clangdCheck call the invoker once with command port_call', async () => {
  for (const name of ['javaStatus', 'languageVerticals', 'clangdCheck']) {
    const { calls, fake } = recorder();
    const adapter = new TauriAdapter(fake);
    await adapter[name]();
    assert.equal(calls.length, 1, `${name} recorded ${calls.length} calls`);
    assert.equal(calls[0].command, 'port_call', `${name} is sent as ${calls[0].command}`);
  }
});
