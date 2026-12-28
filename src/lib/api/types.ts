/** Represents the current phase of a runtime instance. */
/** "queued": stopped, and waiting its turn in a fleet start (28h-bugfixes 2b_0 S4); the row shows it as "waiting to start". */
export type RuntimePhase = "stopped" | "starting" | "running" | "failed" | "queued";
/** Policy for handling application updates. */
export type UpdatePolicy = "always" | "ask";
/** Mode for merging MCP settings into client configurations. */
export type McpMergeMode = "safeMerge" | "replaceManagedSection";
/** Mode for deploying MCP configuration to clients. */
export type DeployMode = "deploy" | "dryRun" | "preview" | "regenerate" | "delete";
/** Status kind for application release checks. */
export type ReleaseStatusKind =
  | "ready"
  | "missing"
  | "updateAvailable"
  | "checkFailed"
  | "checkingDisabled"
  | "updateHeld";

/** Paths and configuration used during application bootstrap. */
export interface BootstrapStatus {
  configDir: string;
  stateDir: string;
  cacheDir: string;
  projectsFile: string;
  settingsFile: string;
  runtimeStateFile: string;
  defaultDataRoot: string;
  logDir: string;
  transport: string;
  healthStrategy: string;
}

/** Global settings for the manager application. */
export interface ManagerSettings {
  version: number;
  updatePolicy: UpdatePolicy;
  autoCheckForUpdates: boolean;
  manualFallbackJarPath?: string | null;
  dataRoot: string;
  globalRuntimeSource: RuntimeSource;
  useSystemTray: boolean;
  /** Sprint 14 (v0.14.0): manager auto-launches at session login when true.
   * v0.14.1 (bugs.md #7) extends the semantic: also restores the workspaces
   * that were running at last shutdown. */
  autostartOnBoot: boolean;
  mcpClientPaths: McpClientPaths;
  mcpMergeMode: McpMergeMode;
  mcpBackupBeforeWrite: boolean;
  deployTargets: DeployTargetFlags;
  /** GitHub repo (owner/repo) for the managed JAWATA runtime release stream. */
  releaseRepo: string;
  lastReleaseCheck?: string | null;
  lastSeenLatestVersion?: string | null;
  /** Sprint 21a: memory-store preferences (Memory view). Sprint 21b: recursive +
   * crawl caps removed — the crawl finds everything (resident-side backstops). */
  autoSeedOnDeploy: boolean;
  /** `shared` (user-level store, default) | `workspace` | `memory` | explicit dir. */
  experienceStoreMode: string;
  memoryRoots: string[];
  /** Backup plumbing — config key only, no UI. */
  backupRetention: number;
  /** Sprint 28f Stage 5: copies of the EXPERIENCE STORE the resident keeps. `null` means
   *  the resident's own default — studio holds no second copy of that number. NOT
   *  `backupRetention`, which is versions of each CONFIG FILE studio writes. */
  experienceBackupDepth: number | null;
  /** Sprint 28f Stage 6: the folder the engine EXPORTS an accepted story to. `null` means
   *  the engine's own default — the store's own story folder (corrected 2026-09-14: it
   *  used to mean off, so no installation ever wrote a story). `"off"` writes no files. */
  experienceStoriesDir: string | null;
}

/** Represents path configuration for a specific MCP client. */
export interface McpClientPathEntry {
  autoDetectedPath?: string | null;
  manualOverridePath?: string | null;
  effectivePath?: string | null;
}

/** Collection of paths for all supported MCP clients. */
export interface McpClientPaths {
  antigravity: McpClientPathEntry;
  claude: McpClientPathEntry;
  /** Sprint 28a (D1). */
  codex: McpClientPathEntry;
  copilotCli: McpClientPathEntry;
  cursor: McpClientPathEntry;
  vscode: McpClientPathEntry;
}

/** Flags indicating which MCP clients to deploy to. */
export interface DeployTargetFlags {
  antigravity: boolean;
  claude: boolean;
  /** Sprint 28a (D1). */
  codex: boolean;
  copilotCli: boolean;
  cursor: boolean;
  vscode: boolean;
}

/** Source configuration for the JAWATA runtime. */
export type RuntimeSource =
  | {
      kind: "managed";
    }
  | {
      kind: "localJar";
      jarPath: string;
    };

/** Record of a registered project. */
export interface ProjectRecord {
  id: string;
  name: string;
  projectPath: string;
  /** Sprint 10 v0.10.4: logical workspace identifier. Multiple projects
   * sharing this name run as one MCP service. */
  workspaceName: string;
  /** Legacy v0.10.3 field. Kept on disk for one release cycle for
   * migration purposes; ignored at runtime. */
  assignedPort?: number;
}

/** Input for adding a new project. */
export interface AddProjectInput {
  name: string;
  projectPath: string;
  /** Sprint 10 v0.10.4: target workspace. Empty/missing → "workspace-default". */
  workspaceName: string;
}

/** Input for updating manager settings. */
export interface UpdateSettingsInput {
  updatePolicy: UpdatePolicy;
  autoCheckForUpdates: boolean;
  dataRoot: string;
  globalRuntimeSource: RuntimeSource;
  useSystemTray: boolean;
  /** Sprint 14 (v0.14.0): manager auto-launches at session login when true.
   * v0.14.1 (bugs.md #7) extends the semantic: also restores the workspaces
   * that were running at last shutdown. */
  autostartOnBoot: boolean;
  mcpClientPaths: McpClientPaths;
  mcpMergeMode: McpMergeMode;
  mcpBackupBeforeWrite: boolean;
  deployTargets: DeployTargetFlags;
  /** Optional override of the GitHub repo (owner/repo) for the runtime release stream. */
  releaseRepo?: string | null;
  /** Sprint 21a: Memory-view settings — optional so older saves preserve them. */
  autoSeedOnDeploy?: boolean | null;
  experienceStoreMode?: string | null;
  memoryRoots?: string[] | null;
  backupRetention?: number | null;
  /** Send 0 to go back to the resident's default; omit to leave the stored value alone. */
  experienceBackupDepth?: number | null;
  /** Send "" for the engine's default folder, "off" to write no files; omit to leave the stored value alone. */
  experienceStoriesDir?: string | null;
}

// ===== Sprint 21a (item F): Knowledge view =====

/** Per-workspace knowledge-store overview (resident stats or unreachable+error). */
export interface KnowledgeWorkspaceStatus {
  workspace: string;
  url: string;
  reachable: boolean;
  stats?: {
    total?: number;
    by_status?: Record<string, number>;
    by_language?: Record<string, number>;
    store?: { file?: string; bytes?: number };
  } | null;
  error?: string | null;
}

/** Record of an installed managed runtime. */
export interface ManagedRuntimeRecord {
  version: string;
  installDir: string;
  jarPath: string;
  assetName: string;
  installedAt: string;
}

/** Status of the current release and available updates. */
export interface ReleaseStatus {
  kind: ReleaseStatusKind;
  latestVersion?: string | null;
  defaultVersion?: string | null;
  checkedAt?: string | null;
  updateAvailable: boolean;
  detail: string;
}

/** Status of a specific project's runtime. Sprint 10 v0.10.4: multiple
 * projects sharing a `workspaceName` reflect the same underlying jawata
 * process — same PID, same workspace dir. */
export interface RuntimeStatusRecord {
  projectId: string;
  phase: RuntimePhase;
  /** Sprint 10 v0.10.4: workspace this project belongs to. */
  workspaceName: string;
  transport: string;
  pid?: number | null;
  workspaceDir: string;
  logPath: string;
  runtimeLabel: string;
  resolvedJarPath: string;
  serviceMode: string;
  detail: string;
  /** Whether the service is live: running or starting. The backend's answer, written beside `phase` from the same value, so a
   * screen reads this and never spells the rule out (S19-10b). */
  live: boolean;
  /** R-A7: the workspace this project waits for in a fleet start; null when it does not wait. */
  waitingFor?: string | null;
  /** R-A7: the seconds left of the active wait's limit; null for a row that waits behind the active wait, or when it does not wait. */
  secondsLeft?: number | null;
  /** R-A7: the limit of the active wait in seconds; null when it does not wait. */
  waitLimitSecs?: number | null;
}

/** Comprehensive dashboard state for the manager application. */
export interface ManagerDashboard {
  bootstrap: BootstrapStatus;
  settings: ManagerSettings;
  releaseStatus: ReleaseStatus;
  /** 28h S2a: "downloading engine X" or "engine X installed, takes effect when the services restart", each with the time it began; none when the studio is doing nothing to the engine. */
  engineActivity?: string | null;
  installedRuntime?: ManagedRuntimeRecord | null;
  projects: ProjectRecord[];
  runtimeStatuses: Record<string, RuntimeStatusRecord>;
  /** Sprint 10 v0.10.4: a workspace name to pre-fill in the "Add project"
   * form. Surfaces an existing workspace if one exists; null/undefined
   * means the UI falls back to a fresh name. */
  suggestedWorkspaceName?: string | null;
  servicesInventory: ServicesInventory;
  /** Each workspace's per-resident launch settings. */
  workspaceRuntimeSettings: WorkspaceRuntimeSetting[];
  /** 28k Stage 20: the Eclipse workspaces, running or not. Facts only: an Eclipse row has no switch. */
  eclipseWorkspaces: EclipseWorkspaceRow[];
}

/** One project of an Eclipse workspace, as the note an Eclipse with the jawata plug-in leaves lists it. */
export interface EclipseProject {
  name: string;
  path: string;
  open: boolean;
}

/** One Eclipse workspace as the list and the tray show it. `running` is the ONE verdict both read (decided in
 * the backend from the note's pid and process start time); a row carries no action: it is shown, never switched. */
export interface EclipseWorkspaceRow {
  id: string;
  name: string;
  path?: string | null;
  running: boolean;
  /** Written by a newer jawata: named, and its projects are not read. */
  newerJawata: boolean;
  statusText: string;
  projects: EclipseProject[];
}

/** One workspace's per-resident launch settings, as the Settings view needs
 * them. studio#28 created this for the heap ceiling; studio#29 added the debug
 * agent. Both are fixed when the JVM starts and neither can be changed on a
 * running one, which is why they travel as one row. */
export interface WorkspaceRuntimeSetting {
  workspaceName: string;
  /** What the user chose, or null if they never chose. */
  maxHeapMb?: number | null;
  /** What the resident will actually launch with — the choice, or the default.
   * Computed in the backend from the same function the launcher uses, so this
   * number and the resident's `-Xmx` cannot drift apart. */
  effectiveMaxHeapMb: number;
  /** studio#29: whether this workspace's resident launches with a debug agent. */
  debuggable: boolean;
  /** The JDWP port it listens on when it does — loopback only. Null whenever
   * `debuggable` is false, because the port IS the toggle. */
  debugPort?: number | null;
  /** z35: the workspace's own plans folder; null when none is named. */
  plansFolder?: string | null;
}

/** Inventory of available runtime services. */
export interface ServicesInventory {
  available: boolean;
  services: string[];
  detail: string;
}

/** Summary of a cleanup operation. */
export interface CleanupSummary {
  target: string;
  deletedFiles: number;
  deletedDirs: number;
  failedPaths: string[];
  detail: string;
}

/** Result of probing available services. */
export interface ServiceProbeResult {
  ok: boolean;
  services: ProbeServiceEntry[];
  detail: string;
  durationMs: number;
  rawProtocolError?: string | null;
}

/** Entry for a probed service. */
export interface ProbeServiceEntry {
  name: string;
  description?: string | null;
}

/** Status of a deployment to a specific client. */
export type DeployClientStatus = "success" | "skipped" | "failed";

/** Result of a deployment to a specific client. */
export interface DeployClientResult {
  client: string;
  targetPath: string;
  status: DeployClientStatus;
  message: string;
  backupPath?: string | null;
  changedSections: string[];
  validationErrors: string[];
  previewContent?: string | null;
}

/** Input for deploying MCP configuration to agents. */
export interface DeployToAgentsInput {
  mode: DeployMode;
  targetClients?: string[] | null;
}

/** Result of deploying MCP configuration to agents. */
export interface DeployToAgentsResult {
  mode: DeployMode;
  ok: boolean;
  detail: string;
  durationMs: number;
  clients: DeployClientResult[];
}

/** Context for the quit prompt dialog. */
export interface QuitPromptContext {
  runningServices: number;
  trayEnabled: boolean;
  /** True when the store is a shared one or a directory: the dialog then offers compact and quit. */
  storeCompactable: boolean;
}

/** Action to take when quitting the application. */
export type QuitAction = "cancel" | "hideToTray" | "stopAndQuit" | "quit" | "compactAndQuit" | "cancelCompaction";

/** Sprint 10 v0.10.4: input for moving a project to a different workspace. */
export interface SetProjectWorkspaceInput {
  projectId: string;
  workspaceName: string;
}

/** Sprint 10 v0.10.4: input for renaming a workspace. */
export interface RenameWorkspaceInput {
  oldName: string;
  newName: string;
}

/** Sprint 10 v0.10.4: input for renaming a project's display name. */
export interface RenameProjectInput {
  projectId: string;
  name: string;
}

/** Candidate project found during workspace discovery. */
export interface WorkspaceProjectCandidate {
  name: string;
  projectPath: string;
  kind: string;
}

/** Input for importing projects from a workspace. */
export interface WorkspaceImportInput {
  /** `.code-workspace` source. Ignored when scanFolder is set. */
  workspaceFile: string;
  /** Sprint 16: autoscan source — the backend re-scans this folder and
   * imports the selected candidates from it. Takes precedence. */
  scanFolder?: string;
  selectedPaths: string[];
  /** Sprint 10 v0.10.4: target workspace for the imported projects.
   * Empty/missing → "workspace-default". */
  workspaceName: string;
}

/** Result of importing projects from a workspace. */
export interface WorkspaceImportResult {
  added: ProjectRecord[];
  skipped: string[];
}

/** The three lists of the engine's permission file, and the file they are in. */
export interface Permissions {
  file: string;
  allow: string[];
  deny: string[];
  environment: string[];
  /** "ask" (the default, also when the file has no key) or "allow". */
  shellWithoutHooks: string;
}

/** One recurring failure shape: `<tool>/<kind>/<code>`. Shapes only — the pile
 * carries no paths, symbol names or message text, so neither does this. */
export interface FieldErrorShape {
  shape: string;
  tool: string;
  kind: string;
  code: string;
  count: number;
  /** Already filed. The nudge stops and the badge stops counting it. */
  posted: boolean;
  clients: string[];
  versions: string[];
  worstLatencyBucket: number;
}

/** What one workspace's `pile.jsonl` says. */
export interface FieldPileFold {
  /** False when nothing has been recorded here yet — NOT the same as zero failures. */
  present: boolean;
  contract?: number | null;
  totalEvents: number;
  failures: number;
  successes: number;
  /** Ranked by recurrence, highest first. */
  shapes: FieldErrorShape[];
  /** Unposted shapes that recurred at least three times. */
  badge: number;
  unreadableLines: number;
}

/** The `/report` tile's state: the two switches, the reminder's REASON, the history. */
export interface FieldSeatLaneState {
  seat: string;
  /** The in-session pointer switch. Distinct from `silenced`. */
  nudges: boolean;
  /** The periodic reminder's go-silent checkbox. */
  silenced: boolean;
  /** "off by your choice" | "on" — never inferred by the view. */
  reminderReason: string;
  strikes: number;
  remindersShown: number;
  lastRemindedAtMillis: number;
  nudgedShapes: string[];
  postedShapes: string[];
  /** False when neither switch has ever been touched — both are defaults, not choices. */
  stateFilePresent: boolean;
}

/** One hook channel's reach: what fired, what came out, and why it did not. */
export interface FieldChannelReach {
  role: string;
  fired: number;
  emitted: number;
  suppressed: Record<string, number>;
  /** The store answered and nothing came out. */
  dead: boolean;
  /** Nothing came out and every suppression was a legitimate absence. */
  legitimatelyQuiet: boolean;
}

/** Where the agent used JAWATA and where it reached for the shell instead. */
export interface FieldUtilization {
  jawataCalls: number;
  shellFallbacks: number;
  slips: number;
  ungroundedReads: number;
  /** null when nothing has been observed — an empty denominator is not 100 %. */
  percent?: number | null;
  /** R1: the denominator is hook-scoped. Always rendered WITH the number. */
  caveat: string;
  observerPresent: boolean;
}

/** One resident's canary reading: a real recall and a real compiler question. */
export interface FieldCanaryResult {
  workspace: string;
  url: string;
  recallOk: boolean;
  recallDetail: string;
  compilerOk: boolean;
  compilerDetail: string;
  green: boolean;
  /** The resident answered CORRECTLY, with PROJECT_LOADING — still importing. */
  loading: boolean;
  /** When the unbroken loading run began; null whenever it is not loading. */
  loadingSinceMillis: number | null;
  checkedAtMillis: number;
  /** How long the store's own answer took. Measured, not asserted. */
  recallMillis: number;
}

/**
 * "unknown" is never rendered as healthy — it means nothing has been probed yet.
 * "loading" is a cold start still importing: not green, and not an alarm (#16).
 */
export type FieldCanaryHealth = "unknown" | "green" | "loading" | "degraded";

/**
 * What the recall gate saw this install. `coverage` rides WITH the numbers for
 * the same reason `FieldUtilization.caveat` does: a zero here means NOT
 * OBSERVED (Cursor fires neither event; Windows cannot read the payload), and
 * a bare row of zeros would read as "the agent never ignored anything".
 */
export interface FieldRecallSignals {
  present: boolean;
  applied: number;
  rejected: number;
  /** OBSERVE mode: what the gate WOULD have held. Promotion is decided on it. */
  wouldBlock: number;
  blocked: number;
  skipped: number;
  unavailable: number;
  coverage: string;
}

/**
 * Stage 5a. `recallOk` is binary and the failure was not — 3459 seconds of a
 * read parked in a socket poll, with the port answering throughout.
 */
export type FieldStoreHealth = "unknown" | "healthy" | "slow" | "unavailable";

export interface FieldStoreHealthReport {
  health: FieldStoreHealth;
  /** The dashboard word for the variant — a separate binding from the variant. */
  word: string;
  worstWorkspace: string;
  slowestMillis: number;
  /** Derived from the hook's own budget, not chosen. */
  slowAboveMillis: number;
  /** Why the threshold is there. Rendered WITH the verdict. */
  why: string;
}

export interface FieldWorkspaceStatus {
  workspace: string;
  fieldDir: string;
  pile: FieldPileFold;
  lane: FieldSeatLaneState;
}

export interface FieldStatus {
  utilization: FieldUtilization;
  channels: FieldChannelReach[];
  deadChannels: string[];
  legitimatelyQuietChannels: string[];
  /** The silence logs that actually existed. Empty = no hook has ever run here. */
  silenceLogsRead: string[];
  workspaces: FieldWorkspaceStatus[];
  /** Machine-wide: unposted recurring shapes across every workspace. */
  badge: number;
  canary: FieldCanaryResult[];
  canaryHealth: FieldCanaryHealth;
  store: FieldStoreHealthReport;
  recall: FieldRecallSignals;
}


/**
 * Stage 9 (G6b): what an import could not resolve, per project.
 *
 * The studio used to DISCARD the whole `health_check` body — `residentAnswers`
 * was a bare boolean — so the engine's classpath honesty had no consumer at
 * all. `projects` lists only the NON-ZERO rows; empty means every project
 * resolved everything, which is a different fact from `reachable: false`.
 */
export interface ProjectResolution {
  projectKey: string;
  /** The project's path on disk, as the resident reports it — the exact join
   *  key for a consumer that knows projects by path rather than by key. */
  projectPath: string;
  unresolved: number;
  /** The refactoring guard, as the resident computes it — NOT derived here. */
  healthy: boolean;
  /** WHY it cannot be read, in the resident's own words. Null when healthy. */
  problem?: string | null;
  /** What the reader can DO about it, in the resident's own words. */
  remedy?: string | null;
}

/**
 * jawata-studio#37: THE ONE normalizer for the project-path join key.
 *
 * The dashboard row and the resident's per-project verdict are joined on
 * {@link ProjectResolution.projectPath} — which that field's own doc calls "the exact join
 * key for a consumer that knows projects by path rather than by key", and a dashboard row
 * is exactly such a consumer. The two spellings must not miss each other over a trailing
 * separator, and a missed join renders as silence, which is indistinguishable from
 * "healthy" — the defect one level up from the one being fixed.
 *
 * Deliberately minimal: it normalizes PUNCTUATION, not identity. It does not resolve
 * symlinks or relative segments, because a join that quietly guesses would be worse than
 * one that misses loudly.
 *
 * Here rather than in each caller, so the store and the component cannot drift apart on
 * what counts as the same path.
 */
export function projectPathKey(path: string): string {
  return path.replace(/[\\/]+$/, "");
}

export interface ResolutionStatus {
  workspace: string;
  url: string;
  reachable: boolean;
  projects: ProjectResolution[];
  projectCount: number;
  /** FALSE means at least one project cannot be READ — worse than unresolved
   *  dependencies, because every whole-workspace answer is then incomplete. */
  healthy: boolean;
  /** The resident's warning text; it names the consequence a colour cannot. */
  warning?: string | null;
  error?: string | null;
}

/** Whether a workspace can be READ, as its resident last reported it.
 *
 *  Separate from the service state on purpose: "the process is running" and
 *  "the workspace can be read" are two different facts, and the engine keeps
 *  them apart. */
export interface WorkspaceReadability {
  workspace: string;
  readable: boolean;
}

/** One seat, as the seats view shows it. Everything is read from the seat's own file and the
 * settings beside it; nothing here is a copy. */
export interface SeatRow {
  name: string;
  /** The command a person types, with its slash (`/refactor`); `null` for a seat without one. */
  command: string | null;
  /** True for the seats that run inside `/sprint` rather than on a command of their own. */
  pipeline: boolean;
  purpose: string;
  /** The short explanation a person reads of the seat, one line; falls back to `purpose` when the seat file has none. */
  about: string;
  /** The seat file's own tool list as written; a category entry starts with `@` and the engine expands it. */
  tools: string[];
  fires: string;
  /** The agent program a hire of this seat starts (`claude-code`, `codex`, `cursor`, `copilot`). */
  brain: string;
  /** The model asked of that brain — a name a test run answered with; `null` = its own default. */
  model: string | null;
  /** The context size at which a hire of this seat is replaced; `null` for a conversation, which is not replaced. */
  limit: string | null;
  /** True for a seat a person calls by command or in `/sprint`: typed, it runs on their agent. */
  runsInAgent: boolean;
  enabled: boolean;
  /** Whether the seat has a command a deploy writes. A driven seat has none: "off" would remove
   * nothing, so the view offers the toggle only where it does something. */
  deployable: boolean;
  customised: boolean;
  /** Whether the seat's tools list holds an own editor (Edit, Write, MultiEdit, NotebookEdit or @editors), so the seat may change files. The view warns that a brain cannot be restricted from writing only where it does not. */
  editsFiles: boolean;
}

export interface SeatsView {
  seats: SeatRow[];
  /** Malformed seat files and an unreadable settings file. Never swallowed. */
  errors: string[];
  /** The brains the principal and btw can run on. */
  acpBrains: string[];
  /** The brains the chat could run on if their adapter were installed, each with the command that installs it. */
  missingAdapters: { brain: string; install: string }[];
  /** The saved seat configurations, the one last saved or picked, and whether the shown choices differ from it. */
  configurations: string[];
  current: string | null;
  changed: boolean;
  /** 28h-bugfixes D1: the roles that run on the person's own text (in `own/`), with its date and what this release's text lists that it lacks. */
  ownTexts: OwnText[];
  /** True while no seat file is deployed: the page says nothing is deployed yet. */
  nothingDeployed: boolean;
}

/** A role that runs on the person's own text. */
export interface OwnText {
  seat: string;
  /** The day the own text was last written, YYYY-MM-DD. */
  date: string;
  /** Tools this release's text of the role lists that the own text does not. */
  missingTools: string[];
}

/** One setting per request, so a call cannot name two at once. */
export type SeatChange =
  | { setting: "enabled"; value: boolean }
  /** Send only after `brainProbe` answered for this brain and model. */
  | { setting: "brain"; brain: string; model: string | null }
  | { setting: "reset" }
  /** The size at which a hire is replaced: 256k, 512k, 768k or none. */
  | { setting: "limit"; value: string }
  /** 28h D51: where the seat sits in the workflow. Refused with the engine's reasons when the tree would break a rule. */
  | { setting: "workflow"; parent: string; role: string; escalatesTo: string | null }
  /** Takes the seat back to the signed place. */
  | { setting: "workflowDefault" }
  /** 28h-bugfixes D1: the role leaves its own text (kept as a copy) and runs on this release's text. */
  | { setting: "takeRelease" };

/** What one test run through a brain showed. */
export interface ProbeResult {
  brain: string;
  model: string | null;
  ok: boolean;
  answer: string | null;
  /** The models the run reported using, most expensive first; empty where the brain names none. */
  modelsUsed: string[];
  /** The cost the brain reported (Claude Code only); `null` where it reports none. */
  costUsd: number | null;
  seconds: number;
  /** The brain's own words when the run failed. */
  error: string | null;
  loginCommand: string;
}

/** One agent program as this machine has it now — read off the program itself. */
export interface BrainStatus {
  id: string;
  label: string;
  installed: boolean;
  version: string | null;
  login: "loggedIn" | "notLoggedIn" | "unknown";
  /** The program's own words when it is not logged in, or why the check could not answer. */
  reason: string | null;
  /** What to type in a terminal to log in. */
  loginCommand: string;
  /** The models the program names for itself; `null` where it names none. */
  models: string[] | null;
  /** Whether a hire can start this brain at all. */
  hirable: boolean;
  /** Whether a hire passes this brain a model; the others choose their own. */
  takesModel: boolean;
  /** Whether a compaction size chosen for main or btw takes effect on it (the engine's description of the program); null when the engine does not say. */
  takesCompactionSize: boolean | null;
  /** Whether this brain's writes are held only by an instruction to the model, not by a mechanism. */
  writesHeldByInstruction: boolean;
}

/** Where one seat sits in the tree of who hires whom (28h, D51). */
export interface WorkflowRow {
  name: string;
  /** What the person types for the seat, with its slash. */
  command: string | null;
  parent: string;
  role: string;
  escalatesTo: string | null;
  /** The signed tree's own place; absent for a seat the signed tree does not know. */
  signed: { parent: string; role: string; escalatesTo: string | null } | null;
  /** Whether the person placed the seat. */
  placed: boolean;
  /** Why the seat has no place in the tree (the signed tree does not know it and it is not placed); null when it has one. */
  noPlaceReason: string | null;
  /** A seat of the default tree that has no seat file: shown, and not movable. */
  noFile: boolean;
}

export interface WorkflowView {
  rows: WorkflowRow[];
  /** Every name a seat may report to or escalate to. */
  places: string[];
  /** What the engine would refuse of the tree as it stands. */
  refusals: string[];
  errors: string[];
  /** True while no seat file is deployed: the page says nothing is deployed yet. */
  nothingDeployed: boolean;
}

/**
 * A jawata workspace that holds only some of an editor workspace's projects (28h Stage 21 (j)). The studio opens its
 * window with this question and changes nothing until it is answered.
 */
export interface EditorUpdatePrompt {
  /** The id of the editor workspace (the name of the file the editor reads). */
  id: string;
  workspace: string;
  /** Projects of the editor's folders the workspace already has. */
  existing: string[];
  /** Projects of the editor's folders the workspace lacks and "Update workspace" adds. */
  missing: string[];
  /** Projects of the editor's folders that belong to another workspace and stay there. */
  elsewhere: string[];
  folders: string[];
}
