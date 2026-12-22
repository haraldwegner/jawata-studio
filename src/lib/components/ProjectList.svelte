<script lang="ts">
  import { afterUpdate } from "svelte";
  import type {
    DeployTargetFlags,
    DeployMode,
    DeployToAgentsResult,
    ProjectRecord,
    ProjectResolution,
    RuntimeStatusRecord
  } from "../api/tauri";
  // jawata-studio#37: the SAME normalizer the store keys with — one rule, one place, so
  // the two sides of the join cannot drift on what counts as the same path.
  import { projectPathKey } from "../api/tauri";
  import ContextMenu from "./ContextMenu.svelte";
  import { deployStatusLines } from "../deployStatus";
  import { deployLabels } from "../deployLabels";
  import { heldButtons } from "../holds";
  import { deriveWorkspacePhase, phaseWord, workspaceWait, type Phase } from "../workspacePhase";
  import { rowUnreadableTitle, unreadableTitle } from "../unreadableTitle";

  interface ContextMenuItem {
    label: string;
    onSelect: () => void;
    danger?: boolean;
    disabled?: boolean;
  }

  export let projects: ProjectRecord[] = [];
  export let runtimeStatuses: Record<string, RuntimeStatusRecord> = {};
  export let projectErrors: Record<string, string> = {};
  export let selectedProjectId: string | undefined;
  export let disabled = false;

  export let onSelect: (projectId: string) => void;
  export let onStart: (projectId: string) => void;
  export let onStop: (projectId: string) => void;
  export let onDelete: (projectId: string) => void;
  export let onStartAll: () => void;
  export let onStopAll: () => void;
  /** Sprint 14 (v0.14.0): stop every workspace, wait for each to
   * settle, then start them all again — single click that gives a
   * clean restart instead of racing stop/start. */
  export let onReloadAll: () => void;
  /** Sprint 10 v0.10.4: move a project to a different (existing or new) workspace. */
  export let onSetWorkspace: (projectId: string, workspaceName: string) => void;
  export let onRenameProject: (projectId: string, name: string) => void;
  export let onRenameWorkspace: (oldName: string, newName: string) => void;
  export let onDeleteWorkspace: (workspaceName: string) => void;
  /** All workspaces the UI knows about — for the Move dropdown and
   * for rendering empty workspace cards (newly-created without
   * projects). Owner is App.svelte. */
  export let knownWorkspaces: string[] = [];
  /** jawata-studio#24: the resident's own verdict per workspace. A row said
   *  RUNNING in green for a project whose directory was gone, because that dot
   *  reports the SERVICE and the service was genuinely up. This is the other
   *  fact, kept separate rather than merged into the phase — the engine keeps
   *  them apart and merging here would invent a coupling it does not have.
   *  A workspace absent from this map has not been observed yet, which is NOT
   *  the same as unreadable. */
  export let workspaceReadable: Record<string, boolean> = {};
  /** jawata-studio#37: the resident's PER-PROJECT verdict, keyed by projectPath and
   *  holding only the projects it cannot read. The workspace badge says SOMETHING in this
   *  workspace is unreadable; without this a reader cannot tell WHICH project, so a
   *  five-project workspace with one failure showed five green `running` rows — four
   *  correct and one a lie, indistinguishable. A project absent from this map has not been
   *  reported unreadable, which is NOT the same as confirmed healthy. */
  export let projectUnhealthy: Record<string, ProjectResolution> = {};
  /** The engine's warning for each workspace it cannot read, by workspace name; it names the cause and the remedy. */
  export let workspaceWarnings: Record<string, string> = {};
  export let onDeploy: (mode: DeployMode, targetClients?: string[]) => void;
  export let deployTargetDefaults: DeployTargetFlags = {
    antigravity: true,
    claude: true,
    codex: true,
    copilotCli: true,
    cursor: true,
    vscode: true
  };
  export let deployBusy = false;
  /** B4: a start runs under its own flag; Deploy, Remove, Stop and Stop all stay usable while it runs. */
  export let startBusy = false;
  /** The backend's fact that a start runs, read by the status poll. */
  export let startRunning = false;
  /** Starts the named workspaces in one backend call; the backend joins a start already running for them. */
  export let onStartWorkspaces: (workspaceNames: string[]) => void;
  $: held = heldButtons({ isBusy: disabled, startBusy, startRunning, deployBusy });
  export let deployError: string | undefined;
  export let lastDeployResult: DeployToAgentsResult | undefined;

  /** Sprint 28 (v3.6.0): each option carries BOTH names on purpose. `key`
   * indexes the camelCase `DeployTargetFlags` the settings API speaks; `id`
   * is the snake_case client id the deploy backend matches on. They differ
   * for exactly one client — `claudeDesktop` vs `claude_desktop` — and
   * sending the wrong one made Claude Desktop the only client that could
   * never be deployed: the backend lowercases and then drops any id it does
   * not recognise, so the run reported "Skipped: not selected in this deploy
   * run" for a box the user had ticked. Single-word clients hid the bug
   * because both spellings coincide. */
  const deployTargetOptions: Array<{ key: keyof DeployTargetFlags; id: string; label: string; covers?: string }> = [
    { key: "antigravity", id: "antigravity", label: "Antigravity" },
    { key: "claude", id: "claude", label: "Claude Code" },
    /* Sprint 28a (D1). This array is not a display convenience — it is the
       ONLY thing that reaches the backend. runDeployWithTargets always sends
       an explicit target list built from it, and the backend treats a present
       list as authoritative, so a client missing here is a client that can
       never be deployed no matter what the settings say. Adding the three
       backend adapters without this line shipped exactly that: three clients
       that took the "Skipped: not selected in this deploy run" branch on
       every run. Found by the C2 adversarial audit; the claim it disproved
       was that they "deploy through the backend defaults", which the default
       is never consulted to make true. */
    { key: "codex", id: "codex", label: "Codex" },
    { key: "copilotCli", id: "copilot_cli", label: "Copilot CLI" },
    { key: "cursor", id: "cursor", label: "Cursor-Grok" },
    /* Sprint 28h Stage 21 (c): ONE entry for VS Code. The backend reads this id and also writes the chat's agent
       setting, jawata Java's server setting and the two settings that let an extension start the studio, installs
       the two extensions through every editor command on PATH (code, codium, code-oss) and turns off VS Code's AI features;
       Red Hat's Java extension and the extensions that need it are removed, since jawata Java has its own Testing view and
       debugger (D56 (b)). Remove takes out what the deploy installed and wrote. */
    {
      key: "vscode",
      id: "vscode",
      label: "VS Code",
      covers:
        "VS Code is the host of the jawata chat, not an agent: installs the editor extensions jawata chat and jawata Java through each " +
        "editor command on PATH (`code`, `codium`, `code-oss`), writes their settings and turns off VS Code's built-in Copilot, which is " +
        "given no jawata tools (an entry an earlier deploy gave it is taken out). " +
        "Removes Language Support for Java by Red Hat and the extensions that need it, because jawata Java brings its own Testing view " +
        "and debugger. Remove takes out the two jawata extensions and the settings; it does not install Red Hat's back."
    }
  ];

  let rowRefs: Record<string, HTMLElement> = {};
  let lastAutoScrolledSelection: string | undefined;
  let showDeployTargetPicker = false;
  let pendingDeployMode: DeployMode = "deploy";
  /** The mode of the run this panel started and that still holds the busy flag; null when none (a seat deploy started elsewhere holds the flag too). */
  let runningDeployMode: DeployMode | null = null;
  $: if (!deployBusy) runningDeployMode = null;
  $: labels = deployLabels(deployBusy, runningDeployMode);
  let deployTargetsDraft: DeployTargetFlags = { ...deployTargetDefaults };

  /** Sprint 10 v0.10.4: workspace-grouping state. */
  /** Workspaces collapsed in the UI. Default: all expanded. */
  let collapsedWorkspaces: Record<string, boolean> = {};
  /** Which workspace is being renamed inline (null = none). */
  let renamingWorkspace: string | null = null;
  let renameDraft = "";
  let renameError = "";
  /** Which project's "Move…" dropdown is open (null = none). One row
   * at a time; clicking Move on another row replaces the open one. */
  let movingProjectId: string | null = null;
  /** Selection in the Move dropdown. Special value `"__new__"` means
   * the user is typing a new workspace name in moveNewName. */
  let moveSelection = "";
  let moveNewName = "";

  /** Currently-open right-click context menu. Closed = null. */
  let contextMenu: { x: number; y: number; items: ContextMenuItem[] } | null = null;

  /** Sprint-10 polish (G.1): cross-workspace multi-select. Holds project
   * IDs only; reactive Set replacement (`selectedProjectIds = new Set(...)`)
   * triggers Svelte updates. */
  let selectedProjectIds = new Set<string>();
  /** Anchor row for shift-click range selection. Null until first click. */
  let selectionAnchorId: string | null = null;
  /** Bulk-action "Move to" dropdown open state. */
  let bulkMoveOpen = false;
  let bulkMoveSelection = "";
  let bulkMoveNewName = "";

  function clearSelection() {
    selectedProjectIds = new Set();
    selectionAnchorId = null;
    bulkMoveOpen = false;
  }

  /** Flat list of project IDs in render order — used for shift-click
   * range computation. */
  function flatProjectIds(): string[] {
    const ids: string[] = [];
    for (const ws of groupedWorkspaces) {
      for (const p of ws.projects) ids.push(p.id);
    }
    return ids;
  }

  function toggleProjectSelection(id: string, event: MouseEvent) {
    const next = new Set(selectedProjectIds);
    if (event.shiftKey && selectionAnchorId) {
      const ids = flatProjectIds();
      const a = ids.indexOf(selectionAnchorId);
      const b = ids.indexOf(id);
      if (a !== -1 && b !== -1) {
        const [from, to] = a <= b ? [a, b] : [b, a];
        for (let i = from; i <= to; i++) next.add(ids[i]);
      } else {
        next.add(id);
      }
    } else {
      if (next.has(id)) next.delete(id);
      else next.add(id);
      selectionAnchorId = id;
    }
    selectedProjectIds = next;
  }

  $: selectionCount = selectedProjectIds.size;
  $: selectedProjects = projects.filter((p) => selectedProjectIds.has(p.id));

  function bulkMoveCommit() {
    const target =
      bulkMoveSelection === "__new__" ? bulkMoveNewName.trim() : bulkMoveSelection;
    if (!target) return;
    for (const p of selectedProjects) {
      if (p.workspaceName === target) continue;
      onSetWorkspace(p.id, target);
    }
    clearSelection();
  }

  function bulkStart() {
    onStartWorkspaces([...new Set(selectedProjects.map((p) => p.workspaceName))]);
    clearSelection();
  }

  function bulkStop() {
    for (const p of selectedProjects) onStop(p.id);
    clearSelection();
  }

  /** Sprint-10 polish (G.2): drag-drop state. `draggingProjectIds` is
   * the snapshot of IDs being dragged (selection or single row);
   * `dragOverWorkspace` is the workspace card currently under the
   * cursor (for the highlight). */
  let draggingProjectIds = new Set<string>();
  let dragOverWorkspace: string | null = null;

  const DND_MIME = "application/x-jawata-projects";

  function handleProjectDragStart(event: DragEvent, project: ProjectRecord) {
    if (disabled) return;
    const ids = selectedProjectIds.has(project.id)
      ? Array.from(selectedProjectIds)
      : [project.id];
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData(DND_MIME, JSON.stringify(ids));
    }
    draggingProjectIds = new Set(ids);
  }

  function handleProjectDragEnd() {
    draggingProjectIds = new Set();
    dragOverWorkspace = null;
  }

  function handleWorkspaceDragOver(event: DragEvent) {
    // Required to allow drop. Indicating "move" here updates the cursor.
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    event.preventDefault();
  }

  function handleWorkspaceDragEnter(event: DragEvent, workspaceName: string) {
    event.preventDefault();
    dragOverWorkspace = workspaceName;
  }

  function handleWorkspaceDragLeave(event: DragEvent) {
    // Only clear when the cursor leaves the *element* (not when it
    // enters a child). relatedTarget === null on cross-window leaves.
    const target = event.currentTarget as HTMLElement | null;
    const next = event.relatedTarget as Node | null;
    if (!target || !next || !target.contains(next)) {
      dragOverWorkspace = null;
    }
  }

  function handleWorkspaceDrop(event: DragEvent, workspaceName: string) {
    event.preventDefault();
    dragOverWorkspace = null;
    const raw = event.dataTransfer?.getData(DND_MIME);
    if (!raw) return;
    let ids: string[];
    try {
      ids = JSON.parse(raw);
    } catch {
      return;
    }
    if (!Array.isArray(ids)) return;
    const idSet = new Set(ids);
    for (const project of projects) {
      if (!idSet.has(project.id)) continue;
      if (project.workspaceName === workspaceName) continue;
      onSetWorkspace(project.id, workspaceName);
    }
    clearSelection();
    handleProjectDragEnd();
  }

  /** When the project list shrinks (delete, workspace delete) drop any
   * stale IDs from the selection so the bar count stays truthful. */
  $: if (selectedProjectIds.size > 0) {
    const valid = new Set(projects.map((p) => p.id));
    let mutated = false;
    const next = new Set<string>();
    for (const id of selectedProjectIds) {
      if (valid.has(id)) next.add(id);
      else mutated = true;
    }
    if (mutated) {
      selectedProjectIds = next;
      if (next.size === 0) selectionAnchorId = null;
    }
  }

  /** Inline rename state for a project's display name (h3 → input). */
  let renamingProjectId: string | null = null;
  let projectRenameDraft = "";

  function startRenameProject(project: ProjectRecord) {
    renamingProjectId = project.id;
    projectRenameDraft = project.name;
  }

  function commitRenameProject(project: ProjectRecord) {
    const trimmed = projectRenameDraft.trim();
    if (trimmed.length > 0 && trimmed !== project.name) {
      onRenameProject(project.id, trimmed);
    }
    renamingProjectId = null;
    projectRenameDraft = "";
  }

  function cancelRenameProject() {
    renamingProjectId = null;
    projectRenameDraft = "";
  }

  function handleProjectRenameKeydown(event: KeyboardEvent, project: ProjectRecord) {
    if (event.key === "Enter") {
      event.preventDefault();
      commitRenameProject(project);
    } else if (event.key === "Escape") {
      event.preventDefault();
      cancelRenameProject();
    }
  }

  /** Where a context menu goes. The menu key or Shift+F10 on a focused control fires `contextmenu` with no
   * pointer, and some engines then report (0, 0), which would drop the menu in the window's corner; place it
   * under the focused element instead. */
  function menuPosition(event: MouseEvent): { x: number; y: number } {
    if (event.clientX === 0 && event.clientY === 0 && event.currentTarget instanceof HTMLElement) {
      const box = event.currentTarget.getBoundingClientRect();
      return { x: box.left + 16, y: box.bottom };
    }
    return { x: event.clientX, y: event.clientY };
  }

  /** True when any of the projects is live, as the backend says (`live` is its answer for running or starting; S19-10b). The
   *  statuses are passed in, so a template that calls this re-runs when they change. */
  function anyLive(
    list: ReadonlyArray<{ id: string }>,
    statuses: Record<string, RuntimeStatusRecord>,
  ): boolean {
    return list.some((project) => statuses[project.id]?.live === true);
  }

  /** True when any project of the workspace is running or starting. The statuses are passed in, so a
   *  template that calls this re-runs when they change (S19-48: one Start or Stop button by state). */
  function workspaceIsUp(
    list: ProjectRecord[],
    statuses: Record<string, RuntimeStatusRecord>,
  ): boolean {
    return anyLive(list, statuses);
  }

  function openProjectContextMenu(event: MouseEvent, project: ProjectRecord) {
    event.preventDefault();
    event.stopPropagation();
    if (disabled) return;
    const projectWorkspaceLive = anyLive(
      projects.filter((p) => p.workspaceName === project.workspaceName),
      runtimeStatuses,
    );
    contextMenu = {
      ...menuPosition(event),
      items: [
        { label: "Start project", disabled: held.start, onSelect: () => onStart(project.id) },
        { label: "Stop project", disabled: held.stop, onSelect: () => onStop(project.id) },
        { label: "Rename project", disabled: held.listEdit, onSelect: () => startRenameProject(project) },
        { label: "Move to workspace…", disabled: held.listEdit, onSelect: () => openMoveDropdown(project) },
        {
          // A project leaves only a stopped workspace (his rule on running workspaces, 2026-10-22).
          label: projectWorkspaceLive ? "Delete project (stop its workspace first)" : "Delete project",
          danger: true,
          disabled: projectWorkspaceLive || held.listEdit,
          onSelect: () => onDelete(project.id),
        },
      ],
    };
  }

  function openWorkspaceContextMenu(
    event: MouseEvent,
    workspace: { name: string; projects: ProjectRecord[] },
  ) {
    event.preventDefault();
    event.stopPropagation();
    if (disabled) return;
    const workspaceRuns = anyLive(workspace.projects, runtimeStatuses);
    contextMenu = {
      ...menuPosition(event),
      items: [
        { label: "Start workspace", disabled: held.start, onSelect: () => startWorkspace(workspace.projects) },
        { label: "Stop workspace", disabled: held.stop, onSelect: () => stopWorkspace(workspace.projects) },
        { label: "Rename workspace", disabled: held.listEdit, onSelect: () => startRenameWorkspace(workspace.name) },
        {
          // A running workspace cannot be deleted (his ruling 2026-10-22): stop it first.
          label: workspaceRuns ? "Delete workspace (stop it first)" : "Delete workspace",
          danger: true,
          disabled: workspaceRuns || held.listEdit,
          onSelect: () => handleDeleteWorkspace(workspace.name, workspace.projects.length),
        },
      ],
    };
  }

  function closeContextMenu() {
    contextMenu = null;
  }

  function registerRow(node: HTMLElement, projectId: string) {
    rowRefs[projectId] = node;
    return {
      destroy() {
        delete rowRefs[projectId];
      }
    };
  }

  // D56 (b): the last run as two lines, the editor extensions and the jawata servers per agent, by name (deployStatus.ts).
  $: deployStatus = lastDeployResult ? deployStatusLines(lastDeployResult) : undefined;

  function openDeployTargetPicker(mode: DeployMode) {
    pendingDeployMode = mode;
    deployTargetsDraft = { ...deployTargetDefaults };
    showDeployTargetPicker = true;
  }

  function closeDeployTargetPicker() {
    showDeployTargetPicker = false;
  }

  function runDeployWithTargets() {
    const selectedTargets = deployTargetOptions
      .filter((option) => deployTargetsDraft[option.key])
      .map((option) => option.id);
    runningDeployMode = pendingDeployMode;
    onDeploy(pendingDeployMode, selectedTargets);
    closeDeployTargetPicker();
  }

  function runActionLabel(mode: DeployMode): string {
    return mode === "delete" ? "Remove from selected" : "Deploy to selected";
  }

  function extractProjectError(status?: RuntimeStatusRecord): string | null {
    if (!status) {
      return null;
    }

    const detail = status.detail?.trim();
    if (!detail) {
      return status.phase === "failed" ? "Runtime failed to start." : null;
    }

    const lowered = detail.toLowerCase();
    if (
      status.phase === "failed" ||
      lowered.includes("address already in use") ||
      lowered.includes("port already in use")
    ) {
      return detail;
    }

    return null;
  }

  /** Sprint 10 v0.10.4: open the inline Move dropdown for a project.
   * Replaces the old window.prompt() — we already know the workspace
   * names from `knownWorkspaces` so the user picks rather than types. */
  function openMoveDropdown(project: ProjectRecord) {
    movingProjectId = project.id;
    // Default to the first workspace that isn't this project's current.
    const others = knownWorkspaces.filter((n) => n !== project.workspaceName);
    moveSelection = others[0] ?? "__new__";
    moveNewName = "";
  }

  function cancelMove() {
    movingProjectId = null;
    moveSelection = "";
    moveNewName = "";
  }

  function commitMove(project: ProjectRecord) {
    let target =
      moveSelection === "__new__" ? moveNewName.trim() : moveSelection;
    if (!target || target === project.workspaceName) {
      cancelMove();
      return;
    }
    onSetWorkspace(project.id, target);
    cancelMove();
  }

  function toggleWorkspaceCollapsed(name: string, currentlyCollapsed: boolean) {
    // Flip the *visible* state, not the override map slot. Without
    // this, the first click on a workspace that's collapsed only
    // because of its default ("stopped" phase auto-collapses) just
    // sets the override to the same value the default already
    // computed — so nothing visibly changes until the second click.
    collapsedWorkspaces = {
      ...collapsedWorkspaces,
      [name]: !currentlyCollapsed
    };
  }

  function startRenameWorkspace(name: string) {
    renamingWorkspace = name;
    renameDraft = name;
    renameError = "";
  }

  function cancelRenameWorkspace() {
    renamingWorkspace = null;
    renameDraft = "";
    renameError = "";
  }

  function commitRenameWorkspace() {
    if (renamingWorkspace === null) return;
    const trimmed = renameDraft.trim();
    if (trimmed.length === 0) {
      renameError = "Workspace name cannot be empty.";
      return;
    }
    if (trimmed === renamingWorkspace) {
      cancelRenameWorkspace();
      return;
    }
    onRenameWorkspace(renamingWorkspace, trimmed);
    cancelRenameWorkspace();
  }

  function handleRenameKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      commitRenameWorkspace();
    } else if (event.key === "Escape") {
      event.preventDefault();
      cancelRenameWorkspace();
    }
  }

  function handleDeleteWorkspace(name: string, _projectCount: number) {
    // Finding #8: App raises the single native confirm (confirmDeleteWorkspace);
    // window.confirm() does not render in the webview, so this delegates.
    onDeleteWorkspace(name);
  }

  function startWorkspace(workspaceProjects: ProjectRecord[]) {
    // One backend call for the workspace: the backend joins its members to one start.
    onStartWorkspaces([...new Set(workspaceProjects.map((project) => project.workspaceName))]);
  }

  function stopWorkspace(workspaceProjects: ProjectRecord[]) {
    // Each per-project stop_runtime call removes that project from the
    // workspace's member set. The last leaver kills the workspace process.
    for (const project of workspaceProjects) {
      onStop(project.id);
    }
  }

  /** Reduce a list of per-project phases to a single workspace phase.
   *
   * MIXED IS ITS OWN ANSWER. This used to collapse anything mixed into
   * "starting", which is painted amber — so two workspaces running and one
   * deliberately stopped was reported the same way as something being wrong.
   * Harald, dogfooding v4.2.3: "amber does not make sense for a mixed setup
   * either ... some are running" is a state of its own.
   *
   * Same answers as the tray, in the same order of precedence; the rule itself
   * lives in `../workspacePhase.ts` (with its tests), where a workspace waiting
   * its turn in a fleet start reads "waiting to start" (2b_0 C2b finding 1). */

  $: phases = projects.map((project) => runtimeStatuses[project.id]?.phase ?? "stopped");
  $: aggregatePhase = deriveWorkspacePhase(phases as Phase[]);
  $: aggregateLabel =
    aggregatePhase === "running"
      ? "all running"
      : aggregatePhase === "stopped"
        ? "all stopped"
        : aggregatePhase === "queued"
          ? "waiting to start"
        : aggregatePhase === "failed"
          ? "degraded"
          // The RUNNING count alone. It first read "33 of 230 running", and the 230
          // is already on screen a line below in the Projects pill — so the badge
          // was spending its width restating a number the reader could see, next
          // to the one thing it is actually for.
          : `${runningProjects} running`;
  $: totalProjects = projects.length;
  $: runningProjects = projects.filter((project) => runtimeStatuses[project.id]?.phase === "running").length;
  $: stoppedProjects = totalProjects - runningProjects;

  /** Sprint 10 v0.10.4: group projects by workspace_name and compute
   * per-workspace aggregate status. Includes every workspace from
   * `knownWorkspaces` even when it has zero projects (so a newly-
   * created empty workspace is visible on both sides). Sorted
   * alphabetically. Defensively dedupes by project.id. */
  $: groupedWorkspaces = (() => {
    const seenIds = new Set<string>();
    const byName: Record<string, ProjectRecord[]> = {};
    // Seed every known workspace (so empties are rendered too).
    for (const name of knownWorkspaces) {
      byName[name] = [];
    }
    for (const project of projects) {
      if (seenIds.has(project.id)) continue;
      seenIds.add(project.id);
      const name = project.workspaceName || "workspace-default";
      if (!byName[name]) {
        byName[name] = [];
      }
      byName[name].push(project);
    }
    const order = Object.keys(byName).sort();
    return order.map((name) => {
      const ws_projects = byName[name];
      const ws_phases = ws_projects.map(
        (p) => (runtimeStatuses[p.id]?.phase ?? "stopped") as Phase
      );
      const ws_running = ws_projects.filter(
        (p) => runtimeStatuses[p.id]?.phase === "running"
      ).length;
      return {
        name,
        projects: ws_projects,
        phase: deriveWorkspacePhase(ws_phases),
        wait: workspaceWait(ws_projects.map((p) => runtimeStatuses[p.id])),
        runningCount: ws_running,
        // Explicitly `=== false`: "not observed" must never read as "unreadable".
        unreadable: workspaceReadable[name] === false,
      };
    });
  })();

  $: totalWorkspaces = groupedWorkspaces.length;
  $: runningWorkspaces = groupedWorkspaces.filter((w) => w.phase === "running").length;
  $: stoppedWorkspaces = groupedWorkspaces.filter((w) => w.phase === "stopped").length;
  $: selectedDeployTargetCount = deployTargetOptions.filter((option) => deployTargetsDraft[option.key]).length;

  afterUpdate(() => {
    if (!selectedProjectId || selectedProjectId === lastAutoScrolledSelection) {
      return;
    }
    const target = rowRefs[selectedProjectId];
    if (!target) {
      return;
    }
    target.scrollIntoView({ block: "nearest", behavior: "smooth" });
    lastAutoScrolledSelection = selectedProjectId;
  });
</script>

<div class="project-list-stack">
<section class="panel stack project-list-panel">
  <div class="project-list-header">
    <div>
      <h2>
        Managed Projects
        <span class={`aggregate-pill ${aggregatePhase}`}>
          <span class={`status-lamp ${aggregatePhase}`}></span>
          {aggregateLabel}
        </span>
      </h2>
      <p
        class="summary-line"
        title="A workspace is running when every project in it is running."
      >
        <strong>{runningWorkspaces} of {totalWorkspaces}</strong> workspaces running
      </p>
    </div>
    <div class="project-list-toolbar segmented-actions">
      <button
        disabled={held.startAll || projects.length === 0}
        on:click={() => onStartAll()}
        title="Start every workspace's jawata process"
        type="button"
      >
        Start all
      </button>
      <button
        disabled={held.stopAll || projects.length === 0}
        on:click={() => onStopAll()}
        title="Stop every running jawata process"
        type="button"
      >
        Stop all
      </button>
      <button
        disabled={held.reloadAll || projects.length === 0}
        on:click={() => onReloadAll()}
        title="Stop every jawata process then restart — single round-trip (~30 s max)"
        type="button"
      >
        Reload all
      </button>
    </div>
  </div>

  {#if selectionCount > 0}
    {@const otherWorkspaces = knownWorkspaces}
    <div class="bulk-action-bar" role="toolbar" aria-label="Bulk actions for selected projects">
      <span class="bulk-action-count" title="Number of projects in the current selection">
        {selectionCount} selected
      </span>
      {#if !bulkMoveOpen}
        <button
          class="primary"
          disabled={held.listEdit}
          on:click={() => {
            bulkMoveOpen = true;
            bulkMoveSelection = otherWorkspaces[0] ?? "__new__";
            bulkMoveNewName = "";
          }}
          title="Move every selected project to a chosen workspace"
          type="button"
        >
          Move to workspace…
        </button>
      {:else}
        <select
          bind:value={bulkMoveSelection}
          disabled={held.listEdit}
          title="Pick the destination workspace"
        >
          {#each otherWorkspaces as ws}
            <option value={ws}>{ws}</option>
          {/each}
          <option value="__new__">+ New workspace…</option>
        </select>
        {#if bulkMoveSelection === "__new__"}
          <input
            bind:value={bulkMoveNewName}
            disabled={held.listEdit}
            placeholder="New workspace name"
            title="Type the new workspace name. Enter to apply, Esc to cancel."
            on:keydown={(e) => {
              if (e.key === "Enter") { e.preventDefault(); bulkMoveCommit(); }
              else if (e.key === "Escape") { e.preventDefault(); bulkMoveOpen = false; }
            }}
          />
        {/if}
        <button
          disabled={held.listEdit}
          on:click={bulkMoveCommit}
          title="Apply the move to all selected projects"
          type="button"
        >
          Apply
        </button>
        <button
          disabled={held.listEdit}
          on:click={() => (bulkMoveOpen = false)}
          title="Close the move dropdown without changing the selection"
          type="button"
        >
          Cancel
        </button>
      {/if}
      <button
        disabled={held.start}
        on:click={bulkStart}
        title="Start runtimes for every selected project"
        type="button"
      >
        Start selected
      </button>
      <button
        disabled={held.stop}
        on:click={bulkStop}
        title="Stop runtimes for every selected project"
        type="button"
      >
        Stop selected
      </button>
      <button
        class="bulk-action-clear"
        disabled={held.other}
        on:click={clearSelection}
        title="Clear the current selection"
        type="button"
      >
        ✕
      </button>
    </div>
  {/if}

  {#if projects.length === 0}
    <div class="empty-state">
      No projects registered yet. Configure JAWATA first, then add a Java project on the left.
    </div>
  {:else}
    <div class="stack project-list-scroll">
      {#each groupedWorkspaces as workspace (workspace.name)}
        {@const needsLook =
          workspace.unreadable ||
          workspace.projects.some(
            (p) =>
              projectUnhealthy[projectPathKey(p.projectPath)] ||
              projectErrors[p.id] ||
              extractProjectError(runtimeStatuses[p.id])
          )}
        {@const collapsed =
          collapsedWorkspaces[workspace.name] ??
          ((groupedWorkspaces.length > 1 || workspace.phase === "stopped") && !needsLook)}
        {@const isRenaming = renamingWorkspace === workspace.name}
        <article class="workspace-card" on:contextmenu={(e) => openWorkspaceContextMenu(e, workspace)}>
          <header
            class="workspace-header"
            class:drag-over={dragOverWorkspace === workspace.name}
            on:dragenter={(e) => handleWorkspaceDragEnter(e, workspace.name)}
            on:dragleave={handleWorkspaceDragLeave}
            on:dragover={handleWorkspaceDragOver}
            on:drop={(e) => handleWorkspaceDrop(e, workspace.name)}
            role="presentation"
          >
            <div class="workspace-title">
              <button
                aria-label={collapsed ? "Expand workspace" : "Collapse workspace"}
                class={`workspace-toggle ${collapsed ? "collapsed" : ""}`}
                on:click={() => toggleWorkspaceCollapsed(workspace.name, collapsed)}
                title={collapsed ? "Expand" : "Collapse"}
                type="button"
              >
                <span class="workspace-toggle-icon">▾</span>
              </button>
              {#if isRenaming}
                <input
                  aria-label="Rename workspace"
                  bind:value={renameDraft}
                  class="workspace-rename-input"
                  on:blur={commitRenameWorkspace}
                  on:keydown={handleRenameKeydown}
                  autofocus
                />
              {:else}
                <button
                  aria-label={`Rename workspace ${workspace.name}`}
                  class="workspace-name"
                  disabled={held.listEdit}
                  on:click={() => startRenameWorkspace(workspace.name)}
                  title="Click to rename"
                  type="button"
                >
                  {workspace.name}
                </button>
              {/if}
              <span class={`badge workspace-status ${workspace.phase}`}>
                <span class={`status-lamp ${workspace.phase}`}></span>
                {phaseWord(workspace.phase, workspace.wait)}
              </span>
              {#if workspace.unreadable}
                <!-- jawata-studio#24. Beside the phase, never instead of it: the
                     service really is running, AND the workspace cannot be read.
                     Both are true and the reader needs both. -->
                <span class="badge workspace-status failed" title={unreadableTitle(workspaceWarnings[workspace.name])}>
                  <span class="status-lamp failed"></span>
                  cannot be read
                </span>
              {/if}
              <span class="workspace-meta muted">
                {workspace.projects.length} project{workspace.projects.length === 1 ? "" : "s"}
                {#if workspace.runningCount > 0 && workspace.phase !== "running"}
                  · {workspace.runningCount} running
                {/if}
              </span>
            </div>
            <div class="actions workspace-actions">
              {#if workspaceIsUp(workspace.projects, runtimeStatuses)}
                <button
                  disabled={held.stop}
                  on:click={() => stopWorkspace(workspace.projects)}
                  title="Stop the jawata process for this workspace"
                  type="button"
                >
                  Stop workspace
                </button>
              {:else}
                <button
                  disabled={held.start}
                  on:click={() => startWorkspace(workspace.projects)}
                  title="Start the jawata process for this workspace (loads every project under its name)"
                  type="button"
                >
                  Start workspace
                </button>
              {/if}
            </div>
          </header>
          {#if isRenaming && renameError}
            <p class="project-error">{renameError}</p>
          {/if}
          <!-- Sprint-10 polish: always render the row block; toggle
               visibility via CSS so re-expanding a 30-project workspace
               doesn't pay the per-row mount cost every time. -->
          <div class="workspace-projects stack" class:is-collapsed={collapsed} aria-hidden={collapsed}>
            {#if workspace.projects.length === 0}
              <p class="muted empty-workspace-hint">No projects in this workspace yet. Add one on the left, or move existing projects here from another workspace's "Move…" menu.</p>
            {/if}
              {#each workspace.projects as project (project.id)}
                {@const status = runtimeStatuses[project.id]}
                {@const unreadableRow = rowUnreadableTitle(projectUnhealthy[projectPathKey(project.projectPath)], {
                  unreadable: workspace.unreadable,
                  anyRowReported: workspace.projects.some((p) => projectUnhealthy[projectPathKey(p.projectPath)]),
                  warning: workspaceWarnings[workspace.name]
                })}
                <article
                  class:selected={project.id === selectedProjectId}
                  class:selected-row={selectedProjectIds.has(project.id)}
                  class:dragging={draggingProjectIds.has(project.id)}
                  class="project-card nested"
                  draggable={!held.listEdit}
                  on:contextmenu={(e) => openProjectContextMenu(e, project)}
                  on:dragstart={(e) => handleProjectDragStart(e, project)}
                  on:dragend={handleProjectDragEnd}
                  use:registerRow={project.id}
                >
                  <div class="project-row">
                    <input
                      type="checkbox"
                      class="project-select-checkbox"
                      checked={selectedProjectIds.has(project.id)}
                      disabled={held.other}
                      on:click|stopPropagation={(e) => toggleProjectSelection(project.id, e)}
                      title="Select for bulk action (shift-click to extend range)"
                    />
                    <div class="project-left">
                      {#if renamingProjectId === project.id}
                        <input
                          aria-label="Rename project"
                          bind:value={projectRenameDraft}
                          class="project-rename-input"
                          on:blur={() => commitRenameProject(project)}
                          on:keydown={(e) => handleProjectRenameKeydown(e, project)}
                          title="Press Enter to save, Esc to cancel"
                          autofocus
                        />
                      {:else}
                        <button
                          class="select"
                          on:click={() => onSelect(project.id)}
                          title="Right-click for rename, move and delete."
                          type="button"
                        >
                          <h3>{project.name}</h3>
                        </button>
                      {/if}
                      <!-- The path is shown, not hidden in a mouseover: it is what he reads when he sets a
                           workspace up (his ruling 2026-10-22, undoing S19 F2). -->
                      <p class="path" title={project.projectPath}>{project.projectPath}</p>
                    </div>

                    <div class="project-right">
                      <div class="status-actions">
                        <span
                          class={`badge ${status?.phase ?? "stopped"}`}
                          title={`${status?.detail ?? "stopped"}${status?.pid ? `\nprocess id ${status.pid}` : ""}\nRight-click the project for rename, move and delete.`}
                        >
                          <span class={`status-lamp ${status?.phase ?? "stopped"}`}></span>
                          {phaseWord(status?.phase, status)}
                        </span>
                        {#if unreadableRow}
                          <!-- jawata-studio#37. BESIDE the phase, never instead of it —
                               the same choice studio#24 made one level up, for the same
                               reason: the service really is running AND this project
                               cannot be read. Both are true and the reader needs both.
                               The tooltip carries the resident's own words. -->
                          <span
                            class="badge failed"
                            title={unreadableRow}
                          >
                            <span class="status-lamp failed"></span>
                            cannot be read
                          </span>
                        {/if}
                      </div>
                      <div class="actions row-actions">
                        <button
                          disabled={held.start}
                          on:click={() => onStart(project.id)}
                          title="Start this project (joins the workspace's jawata process)"
                          type="button"
                        >
                          Start
                        </button>
                        <button
                          disabled={held.stop}
                          on:click={() => onStop(project.id)}
                          title="Stop this project (process keeps running for other members; killed when last member leaves)"
                          type="button"
                        >
                          Stop
                        </button>
                      </div>
                    </div>
                  </div>
                  {#if movingProjectId === project.id}
                    {@const otherWorkspaces = knownWorkspaces.filter((n) => n !== project.workspaceName)}
                    <div class="move-dropdown">
                      <span class="move-dropdown-label">Move to:</span>
                      <select
                        bind:value={moveSelection}
                        disabled={held.listEdit}
                        title="Pick a destination workspace for this project"
                      >
                        {#each otherWorkspaces as ws}
                          <option value={ws}>{ws}</option>
                        {/each}
                        <option value="__new__">+ New workspace…</option>
                      </select>
                      {#if moveSelection === "__new__"}
                        <input
                          bind:value={moveNewName}
                          disabled={held.listEdit}
                          placeholder="New workspace name"
                          title="Name the new workspace. Enter to save, Esc to cancel."
                          on:keydown={(e) => {
                            if (e.key === "Enter") { e.preventDefault(); commitMove(project); }
                            else if (e.key === "Escape") { e.preventDefault(); cancelMove(); }
                          }}
                        />
                      {/if}
                      <button
                        disabled={held.listEdit}
                        on:click={() => commitMove(project)}
                        title="Move this project to the selected workspace"
                        type="button"
                      >Save</button>
                      <button
                        disabled={held.listEdit}
                        on:click={cancelMove}
                        title="Cancel the move"
                        type="button"
                      >Cancel</button>
                    </div>
                  {/if}
                  {#if projectErrors[project.id]}
                    <p class="project-error">{projectErrors[project.id]}</p>
                  {:else if extractProjectError(status)}
                    <p class="project-error">{extractProjectError(status)}</p>
                  {/if}
                </article>
              {/each}
            </div>
        </article>
      {/each}
    </div>
  {/if}
</section>

<!-- S19-56 (his word, 2026-10-25): Agent Deploy acts on the agents' config files, Managed Projects on the workspaces' services;
     they are two jobs, so two panels, the second always visible below the list. -->
<section class="panel stack deploy-panel">
  <h2 title="Writes jawata's entries into your agents' config files so they can reach your workspaces, or takes exactly those entries out again.">Agent deploy</h2>
  <div class="deploy-toolbar-wrap">
    <div class="deploy-toolbar deploy-buttons">
    <button
      class="primary"
      class:active={showDeployTargetPicker && pendingDeployMode === "deploy"}
      disabled={held.deploy}
      on:click={() => openDeployTargetPicker("deploy")}
      title="Write the jawata entry of every workspace into the config files of the agents you tick next, and into VS Code (and VSCodium or Code - OSS when they are on PATH) its two extensions and their settings. Copilot is turned off in VS Code. Red Hat's Java extension and the extensions that need it are removed, because jawata Java brings its own Testing view and debugger. Run it again after adding or renaming a workspace; it rewrites only what differs."
      type="button"
    >
      {labels.deployButton}
    </button>
    <button
      class:active={showDeployTargetPicker && pendingDeployMode === "delete"}
      disabled={held.remove}
      on:click={() => openDeployTargetPicker("delete")}
      title="Remove exactly the entries Deploy wrote from the selected agents' config files. Nothing is stopped and no project is removed."
      type="button"
    >
      {labels.removeButton}
    </button>
    </div>
  </div>

  {#if showDeployTargetPicker}
    <div class="deploy-target-picker">
      <p class="hint"><strong>{pendingDeployMode === "delete" ? "Remove from which agents and editor?" : "Deploy to which agents and editor?"}</strong></p>
      <!-- His word, 2026-11-16: the agents get jawata's tools and can be hired as brains; VS Code is the host of the jawata chat
           and gets its extensions. Two jobs, so two lines. -->
      <p class="hint deploy-line-title" title="Each agent gets jawata's tool server, for when you use it yourself. jawata hires it as a brain without that entry.">Agents</p>
      <div class="deploy-target-grid">
        {#each deployTargetOptions.filter((option) => deployTargetDefaults[option.key] && option.key !== "vscode") as option}
          <label class="checkbox-row compact">
            <input
              bind:checked={deployTargetsDraft[option.key]}
              disabled={held.deploy}
              type="checkbox"
            />
            <span title={option.covers}>{option.label}</span>
          </label>
        {/each}
      </div>
      {#each deployTargetOptions.filter((option) => deployTargetDefaults[option.key] && option.key === "vscode") as option}
        <p class="hint deploy-line-title" title="The editor the jawata chat runs in. It gets the two jawata extensions; its own Copilot is switched off.">Editor</p>
        <div class="deploy-target-grid">
          <label class="checkbox-row compact">
            <input
              bind:checked={deployTargetsDraft[option.key]}
              disabled={held.deploy}
              type="checkbox"
            />
            <span title={option.covers}>{option.label}</span>
          </label>
          <span class="hint">installs jawata chat and jawata Java; its own Copilot is switched off</span>
        </div>
      {/each}
      {#if pendingDeployMode === "deploy" && deployTargetsDraft.vscode}
        <!-- His word, 2026-11-16: the person is told BEFORE the deploy that VS Code's Java support changes hands; the other
             agents only get jawata's server entry, which changes nothing they see. -->
        <p class="deploy-warning" title="jawata Java brings the Java language support, the Testing view and the debugger itself, so Red Hat's extension would do the same job twice. Remove does not install Red Hat's back.">
          VS Code: jawata Java takes over Java support. Red Hat's Java extension is removed, with the Extension Pack for Java and the
          extensions that need it (the Java debugger, Maven and Gradle for Java). Untick VS Code to keep them.
        </p>
      {/if}
      <div class="actions compact">
        <button disabled={held.deploy} on:click={closeDeployTargetPicker} type="button">Cancel</button>
        <button
          disabled={held.deploy || selectedDeployTargetCount === 0}
          title={selectedDeployTargetCount === 0 ? "Tick at least one agent first." : undefined}
          on:click={runDeployWithTargets}
          type="button"
        >
          {runActionLabel(pendingDeployMode)}
        </button>
      </div>
    </div>
  {/if}

  {#if labels.status}
    <p class="hint">{labels.status}</p>
  {/if}
  {#if deployError}
    <p class="project-error">{deployError}</p>
  {:else if deployStatus}
    <!-- Sprint 28a 2b (Harald's ruling): the status STAYS — it is informative
         (is it deployed or not). No dismiss, no line per agent; failures are
         named inline. One sentence (his word, 2026-11-16: "Who is going to
         read this?"); D56 (b)'s two lines, what each step did in full, are
         its details. Staleness is handled at the source: starting a new run
         clears the previous result. -->
    <p class={deployStatus.failed ? "project-error" : "hint"}>{deployStatus.summary}</p>
    <details class="fold deploy-details">
      <summary title="What each step of the last run did: which editor extensions were installed or removed, and which agents got jawata's servers.">Details</summary>
      {#each deployStatus.lines as line}
        <p class="hint">{line}</p>
      {/each}
    </details>
  {/if}
</section>
</div>

{#if contextMenu}
  <ContextMenu
    items={contextMenu.items}
    onClose={closeContextMenu}
    x={contextMenu.x}
    y={contextMenu.y}
  />
{/if}
