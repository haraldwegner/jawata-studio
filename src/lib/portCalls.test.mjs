import { test } from 'node:test';
import assert from 'node:assert/strict';
import { PORT_CALLS } from '@jawata/screens-port';

const TAURI_CALLS = [
  'startupProblem', 'getDashboard', 'addProject', 'setProjectWorkspace', 'renameWorkspace',
  'setWorkspaceMaxHeap', 'setWorkspacePlansFolder', 'setWorkspaceDebuggable', 'deleteWorkspace',
  'renameProject', 'deleteProject', 'startAllRuntimes', 'stopAllRuntimes', 'reloadAllRuntimes',
  'deleteAllProjects', 'discoverWorkspaceProjects', 'scanFolderForProjects', 'importWorkspaceProjects',
  'updateSettings', 'permissionsView', 'savePermissions', 'knowledgeStatus', 'experienceVerb',
  'setAutostartOnBoot', 'redetectMcpClientPaths', 'downloadOrUpdateJawata', 'startRuntime',
  'stopRuntime', 'getRuntimeStatus', 'getServicesInventory', 'cleanLogs', 'cleanWorkspaces',
  'cleanGeneratedData', 'probeServices', 'deployToAgents', 'deploySeats', 'getQuitPromptContext',
  'performQuitAction', 'workspaceReadability', 'eclipseWorkspaces', 'forgetEclipseWorkspace',
  'resolutionStatus', 'fieldStatus', 'fieldSetSilence', 'brainProbe', 'conversationModels',
  'editorTheme', 'seatsView', 'brainsStatus', 'engineVersions', 'brainConnect', 'seatChange',
  'seatConfigSave', 'seatConfigApply', 'workflowView', 'editorUpdatePrompts', 'answerEditorUpdate',
];

test('PORT_CALLS has 73 rows', () => {
  assert.equal(Object.keys(PORT_CALLS).length, 73);
});

test('every PORT_CALLS row is at-once or promise and has an owner of engine, manager or host', () => {
  for (const [name, row] of Object.entries(PORT_CALLS)) {
    assert.ok(row.kind === 'at-once' || row.kind === 'promise', `${name} kind ${row.kind}`);
    assert.ok(['engine', 'manager', 'host'].includes(row.owner), `${name} owner ${row.owner}`);
  }
});

test('the 57 tauri.ts calls are all rows of PORT_CALLS', () => {
  assert.equal(TAURI_CALLS.length, 57);
  const missing = TAURI_CALLS.filter((name) => !(name in PORT_CALLS));
  assert.deepEqual(missing, []);
});
