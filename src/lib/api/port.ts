// The typed wrappers of the screens port. Each one calls the port method of its own name with the arguments it is given and
// answers what the port answers. The wrappers hold no logic of their own; they reach the host only through setHost.
import type { Json, ScreensPort } from "@jawata/screens-port";
import type {
  AddProjectInput,
  BrainStatus,
  CleanupSummary,
  DeployToAgentsInput,
  DeployToAgentsResult,
  EclipseWorkspaceRow,
  EditorUpdatePrompt,
  FieldStatus,
  KnowledgeWorkspaceStatus,
  ManagerDashboard,
  Permissions,
  ProbeResult,
  ProjectRecord,
  QuitAction,
  QuitPromptContext,
  RenameProjectInput,
  RenameWorkspaceInput,
  ResolutionStatus,
  RuntimeStatusRecord,
  SeatChange,
  SeatsView,
  ServiceProbeResult,
  ServicesInventory,
  SetProjectWorkspaceInput,
  UpdateSettingsInput,
  WorkflowView,
  WorkspaceImportInput,
  WorkspaceImportResult,
  WorkspaceProjectCandidate,
  WorkspaceReadability,
} from "./types.ts";
import type { EditorThemeFile } from "../editorPalette.ts";
import type { EngineVersionRow } from "../engineBar.ts";

export type * from "./types.ts";
export { projectPathKey } from "./types.ts";

/** What the host gives the screens: the port, the event subscription and the folder picker. */
export interface Host {
  port: ScreensPort;
  on(name: string, handler: (payload: any) => void): Promise<() => void>;
  openFolders(options: Json): Promise<string[] | null>;
}

let host: Host | null = null;

/** Gives the screens their host. Every wrapper below reaches the host through this one call. */
export function setHost(next: Host): void {
  host = next;
}

function current(): Host {
  if (host === null) throw new Error("setHost was not called: the screens have no host yet");
  return host;
}

function asJson(value: unknown): Json {
  return value as Json;
}

function typed<T>(answer: Promise<Json>): Promise<T> {
  return answer as Promise<T>;
}

/** Subscribes to a host event; the handler gets its payload. Answers what the host's on answers. */
export function onEvent<T = Json>(name: string, handler: (payload: T) => void): Promise<() => void> {
  return current().on(name, handler);
}

/** Asks the person for several folders; null when they cancelled. */
export function openFolders(options: Json): Promise<string[] | null> {
  return current().openFolders(options);
}

export function openDialog(options: Json): Promise<string | null> {
  return current().port.openDialog(options);
}

export function saveDialog(options: Json): Promise<string | null> {
  return current().port.saveDialog(options);
}

export function version(): Promise<string> {
  return current().port.version();
}

export function knowledgeStatus(): Promise<KnowledgeWorkspaceStatus[]> {
  return typed(current().port.knowledgeStatus());
}

/** The experience store's verb. The port has no workspace of its own, so the wrapper adds the workspace to a copy of the arguments; the caller's object is not changed. */
export function experienceVerb(workspace: string, kind: string, args: Record<string, unknown> = {}): Promise<{ success: boolean; data?: unknown; error?: unknown }> {
  return typed(current().port.experienceVerb(kind, asJson({ ...args, workspace })));
}

export function updateSettings(settings: UpdateSettingsInput): Promise<ManagerDashboard> {
  return typed(current().port.updateSettings(asJson(settings)));
}

export function resolutionStatus(): Promise<ResolutionStatus[]> {
  return typed(current().port.resolutionStatus());
}

export function fieldStatus(): Promise<FieldStatus> {
  return typed(current().port.fieldStatus());
}

/** Switches the failure reminders. The port has no nudges switch, so the wrapper refuses one: it rejects a nudges value rather than drop it silently. */
export function fieldSetSilence(nudges: boolean | null, silenced: boolean | null): Promise<FieldStatus> {
  if (nudges !== null) return Promise.reject(new Error("fieldSetSilence: the port has no nudges switch, so nudges must be null"));
  if (silenced === null) return Promise.reject(new Error("fieldSetSilence: silenced must be given"));
  return typed(current().port.fieldSetSilence(silenced));
}

export function seatsView(): Promise<SeatsView> {
  return typed(current().port.seatsView());
}

export function seatChange(seat: string, change: SeatChange): Promise<SeatsView> {
  return typed(current().port.seatChange(seat, asJson(change)));
}

export function workflowView(): Promise<WorkflowView> {
  return typed(current().port.workflowView());
}

export function brainsStatus(ids: string[]): Promise<BrainStatus[]> {
  return typed(current().port.brainsStatus(ids));
}

export function brainProbe(brain: string, model: string | null): Promise<ProbeResult> {
  return typed(current().port.brainProbe(brain, model));
}

export function conversationModels(brain: string): Promise<string[]> {
  return typed(current().port.conversationModels(brain));
}

export function startupProblem(): Promise<string | null> {
  return typed(current().port.startupProblem());
}

export function getDashboard(): Promise<ManagerDashboard> {
  return typed(current().port.getDashboard());
}

export function addProject(input: AddProjectInput): Promise<ProjectRecord> {
  return typed(current().port.addProject(asJson(input)));
}

export function setProjectWorkspace(input: SetProjectWorkspaceInput): Promise<ManagerDashboard> {
  return typed(current().port.setProjectWorkspace(asJson(input)));
}

export function renameWorkspace(input: RenameWorkspaceInput): Promise<ManagerDashboard> {
  return typed(current().port.renameWorkspace(asJson(input)));
}

export function setWorkspaceMaxHeap(workspaceName: string, maxHeapMb: number | null): Promise<ManagerDashboard> {
  return typed(current().port.setWorkspaceMaxHeap(workspaceName, maxHeapMb));
}

export function setWorkspacePlansFolder(workspaceName: string, folder: string | null): Promise<ManagerDashboard> {
  return typed(current().port.setWorkspacePlansFolder(workspaceName, folder));
}

export function setWorkspaceDebuggable(workspaceName: string, debuggable: boolean): Promise<ManagerDashboard> {
  return typed(current().port.setWorkspaceDebuggable(workspaceName, debuggable));
}

export function deleteWorkspace(workspaceName: string): Promise<ManagerDashboard> {
  return typed(current().port.deleteWorkspace(workspaceName));
}

export function renameProject(input: RenameProjectInput): Promise<ManagerDashboard> {
  return typed(current().port.renameProject(asJson(input)));
}

export function deleteProject(projectId: string): Promise<ManagerDashboard> {
  return typed(current().port.deleteProject(projectId));
}

export function startAllRuntimes(): Promise<ManagerDashboard> {
  return typed(current().port.startAllRuntimes());
}

export function stopAllRuntimes(): Promise<ManagerDashboard> {
  return typed(current().port.stopAllRuntimes());
}

export function reloadAllRuntimes(): Promise<ManagerDashboard> {
  return typed(current().port.reloadAllRuntimes());
}

/** Starts the named workspaces, or joins the one start already running for them. */
export function startWorkspaces(workspaceNames: string[]): Promise<ManagerDashboard> {
  return typed(current().port.startWorkspaces(workspaceNames));
}

/** The backend's fact that a start is running (the status poll reads it). */
export function fleetStartRunning(): Promise<boolean> {
  return typed(current().port.fleetStartRunning());
}

export function deleteAllProjects(): Promise<ManagerDashboard> {
  return typed(current().port.deleteAllProjects());
}

export function discoverWorkspaceProjects(workspaceFile: string): Promise<WorkspaceProjectCandidate[]> {
  return typed(current().port.discoverWorkspaceProjects(workspaceFile));
}

export function scanFolderForProjects(folder: string): Promise<WorkspaceProjectCandidate[]> {
  return typed(current().port.scanFolderForProjects(folder));
}

export function importWorkspaceProjects(input: WorkspaceImportInput): Promise<WorkspaceImportResult> {
  return typed(current().port.importWorkspaceProjects(asJson(input)));
}

export function permissionsView(): Promise<Permissions> {
  return typed(current().port.permissionsView());
}

export function savePermissions(allow: string[], deny: string[], environment: string[], shellWithoutHooks: string): Promise<Permissions> {
  return typed(current().port.savePermissions(allow, deny, environment, shellWithoutHooks));
}

export function setAutostartOnBoot(enabled: boolean): Promise<ManagerDashboard> {
  return typed(current().port.setAutostartOnBoot(enabled));
}

export function redetectMcpClientPaths(): Promise<ManagerDashboard> {
  return typed(current().port.redetectMcpClientPaths());
}

export function downloadOrUpdateJawata(): Promise<ManagerDashboard> {
  return typed(current().port.downloadOrUpdateJawata());
}

export function startRuntime(projectId: string): Promise<RuntimeStatusRecord> {
  return typed(current().port.startRuntime(projectId));
}

export function stopRuntime(projectId: string): Promise<RuntimeStatusRecord> {
  return typed(current().port.stopRuntime(projectId));
}

export function getRuntimeStatus(projectId: string): Promise<RuntimeStatusRecord> {
  return typed(current().port.getRuntimeStatus(projectId));
}

export function getServicesInventory(): Promise<ServicesInventory> {
  return typed(current().port.getServicesInventory());
}

export function cleanLogs(): Promise<CleanupSummary> {
  return typed(current().port.cleanLogs());
}

export function cleanWorkspaces(): Promise<CleanupSummary> {
  return typed(current().port.cleanWorkspaces());
}

export function cleanGeneratedData(): Promise<CleanupSummary> {
  return typed(current().port.cleanGeneratedData());
}

export function probeServices(): Promise<ServiceProbeResult> {
  return typed(current().port.probeServices());
}

export function deployToAgents(input: DeployToAgentsInput): Promise<DeployToAgentsResult> {
  return typed(current().port.deployToAgents(asJson(input)));
}

export function deploySeats(): Promise<DeployToAgentsResult> {
  return typed(current().port.deploySeats());
}

export function getQuitPromptContext(): Promise<QuitPromptContext> {
  return typed(current().port.getQuitPromptContext());
}

export function performQuitAction(action: QuitAction): Promise<void> {
  return typed(current().port.performQuitAction(action));
}

export function workspaceReadability(): Promise<WorkspaceReadability[]> {
  return typed(current().port.workspaceReadability());
}

export function eclipseWorkspaces(): Promise<EclipseWorkspaceRow[]> {
  return typed(current().port.eclipseWorkspaces());
}

export function forgetEclipseWorkspace(path: string): Promise<void> {
  return typed(current().port.forgetEclipseWorkspace(path));
}

export function editorTheme(): Promise<EditorThemeFile | null> {
  return typed(current().port.editorTheme());
}

export function engineVersions(): Promise<EngineVersionRow[]> {
  return typed(current().port.engineVersions());
}

export function brainConnect(brain: string): Promise<void> {
  return typed(current().port.brainConnect(brain));
}

export function seatConfigSave(name: string): Promise<SeatsView> {
  return typed(current().port.seatConfigSave(name));
}

export function seatConfigApply(name: string): Promise<SeatsView> {
  return typed(current().port.seatConfigApply(name));
}

export function editorUpdatePrompts(): Promise<EditorUpdatePrompt[]> {
  return typed(current().port.editorUpdatePrompts());
}

export function answerEditorUpdate(id: string, update: boolean): Promise<void> {
  return typed(current().port.answerEditorUpdate(id, update));
}
