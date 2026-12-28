<script lang="ts">
  /** The heading and window title; a host names its own (28l U1k, d96046e). The studio app passes none. */
  export let title = 'jawata-studio';
  /** Whether the line naming the studio version and the runtime is shown; a host may hide it (28l U5k, db4afca).
   * The studio app passes none, so the line stays. */
  export let showStudioLine = true;
  import { onDestroy, onMount } from "svelte";
  import { followEditorTheme } from "./lib/editorTheme";
  import { onEvent as listen } from "./lib/api/port";
  import ContextMenu from "./lib/components/ContextMenu.svelte";
  import ProjectForm from "./lib/components/ProjectForm.svelte";
  import ProjectList from "./lib/components/ProjectList.svelte";
  import WorkspaceList from "./lib/components/WorkspaceList.svelte";
  import RuntimeSettings from "./lib/components/RuntimeSettings.svelte";
  import MemoryView from "./lib/components/MemoryView.svelte";
  import FieldView from "./lib/components/FieldView.svelte";
  import SeatsView from "./lib/components/SeatsView.svelte";
  import WorkflowView from "./lib/components/WorkflowView.svelte";
  import HelpView from "./lib/components/HelpView.svelte";
  import EngineBar from "./lib/components/EngineBar.svelte";
  import ConfirmDialog from "./lib/components/ConfirmDialog.svelte";
  import QuitDialog from "./lib/components/QuitDialog.svelte";
  import { endedDecision, firstDialog, progressLine, quitExits, runInOrder } from "./lib/quitDialog";
  import EditorUpdatePrompt from "./lib/components/EditorUpdatePrompt.svelte";
  import { createAppStore } from "./lib/stores/app";
  import {
    getQuitPromptContext,
    performQuitAction,
    type UpdateSettingsInput
  } from "./lib/api/port";
  import { formatManagerVersionForUi, getManagerAppVersion } from "./lib/appVersion";
  import { confirmDestructive } from "./lib/dialog";
  import { LOGIN_FAILED_EVENT, loginFailures, type LoginFailure } from "./lib/loginFailures";
  import { loadPinned, savePinned } from "./lib/pinnedWorkspaces";
  import { heldButtons } from "./lib/holds";
  import { visibleError } from "./lib/noEngineBanner.ts";

  const appStore = createAppStore();
  let managerAppVersion = "";
  const MIN_LEFT_PANEL_WIDTH = 260;
  const MAX_LEFT_PANEL_WIDTH = 560;
  const MIN_RIGHT_PANEL_WIDTH = 420;
  const SPLITTER_WIDTH = 12;

  let currentView: "dashboard" | "memory" | "field" | "seats" | "workflow" | "comments" | "settings" | "help" = "dashboard";
  /** The seam of a host that shows its own copy of a tab: a host passes a function per tab it draws itself (28l S7a, fb058a8;
   * comments, c5080ac). The studio app passes none, so every tab keeps its Svelte copy. */
  export let hostScreens: Partial<Record<"memory" | "field" | "seats" | "workflow" | "comments", (node: HTMLElement) => void | { destroy?: () => void }>> = {};
  function hostMount(node: HTMLElement, name: "memory" | "field" | "seats" | "workflow" | "comments") {
    const action = hostScreens[name];
    return action ? action(node) : undefined;
  }
  /** Sprint 10 v0.10.4: which workspace the Register Project / Import
   * forms add to. Owned at App.svelte so the Workspaces card and the
   * forms stay in sync. Defaults to the first existing workspace if
   * one exists, else empty (prompts the user to create one). */
  let activeWorkspaceName: string = "";
  /** Workspaces that exist in the UI but have no projects yet —
   * typically just-created via "+ New workspace…". They aren't in
   * projects.json, so the window keeps their names (across restarts)
   * until a project is added or they are deleted. */
  let pinnedEmptyWorkspaces = loadPinned(window.localStorage);
  $: savePinned(window.localStorage, pinnedEmptyWorkspaces);
  let leftPanelWidth = 320;
  let isDraggingSplitter = false;
  let isCompactLayout = false;
  let dashboardLayoutEl: HTMLElement | null = null;
  let splitterPointerId: number | null = null;
  let dragStartX = 0;
  let dragStartWidth = 0;
  let lastDashboardWidth = 0;
  let unlistenQuitRequested: (() => void) | undefined;

  type ContextMenuItem = {
    label: string;
    onSelect: () => void;
    danger?: boolean;
    disabled?: boolean;
  };
  /** Global context menu (text-field Copy/Cut/Paste/Select all).
   * Per-component menus stopPropagation so they never reach this. */
  let globalContextMenu: { x: number; y: number; items: ContextMenuItem[] } | null = null;

  function isEditableTextTarget(el: EventTarget | null): el is HTMLInputElement | HTMLTextAreaElement {
    if (!(el instanceof HTMLElement)) return false;
    if (el.tagName === "TEXTAREA") return true;
    if (el.tagName === "INPUT") {
      const type = (el as HTMLInputElement).type;
      return type === "text" || type === "search" || type === "url" || type === "email" || type === "number" || type === "password" || type === "tel" || type === "";
    }
    return false;
  }

  function handleGlobalContextMenu(event: MouseEvent) {
    // Always suppress the default OS/browser menu (back/forward/inspect-element noise).
    event.preventDefault();
    const target = event.target;
    if (!isEditableTextTarget(target)) {
      // Not an editable field → no menu at all.
      globalContextMenu = null;
      return;
    }
    const input = target;
    const items: ContextMenuItem[] = [
      {
        label: "Cut",
        disabled: input.disabled || input.readOnly || input.selectionStart === input.selectionEnd,
        onSelect: () => document.execCommand("cut"),
      },
      {
        label: "Copy",
        disabled: input.selectionStart === input.selectionEnd,
        onSelect: () => document.execCommand("copy"),
      },
      {
        label: "Paste",
        disabled: input.disabled || input.readOnly,
        onSelect: () => document.execCommand("paste"),
      },
      {
        label: "Select all",
        onSelect: () => input.select(),
      },
    ];
    globalContextMenu = { x: event.clientX, y: event.clientY, items };
  }

  $: workspacesWithProjects = Array.from(
    new Set(($appStore.projects ?? []).map((p) => p.workspaceName))
  ).sort();
  /** All workspaces the UI knows about — those with projects plus any
   * pinned empties (newly-created via the "+ New workspace…" inline
   * action). Sorted alphabetically, deduped. */
  $: knownWorkspaces = (() => {
    const all = new Set<string>(workspacesWithProjects);
    for (const name of pinnedEmptyWorkspaces) all.add(name);
    if (activeWorkspaceName) all.add(activeWorkspaceName);
    return Array.from(all).filter((s) => s.length > 0).sort();
  })();
  // Default the active workspace once we have data: prefer the manager's
  // suggestion (most recent), else the first existing, else stays empty.
  $: if (!activeWorkspaceName) {
    if ($appStore.suggestedWorkspaceName) {
      activeWorkspaceName = $appStore.suggestedWorkspaceName;
    } else if (workspacesWithProjects.length > 0) {
      activeWorkspaceName = workspacesWithProjects[0];
    }
  }
  // When projects.json picks up a newly-active workspace (the user
  // actually added a project to it), drop it from the pinned-empty set.
  $: for (const name of workspacesWithProjects) {
    if (pinnedEmptyWorkspaces.has(name)) {
      pinnedEmptyWorkspaces.delete(name);
      pinnedEmptyWorkspaces = pinnedEmptyWorkspaces;
    }
  }

  function activateWorkspace(name: string) {
    activeWorkspaceName = name;
    // If the workspace has no projects yet, pin it so it stays visible
    // when the user switches to a different workspace and back.
    if (!workspacesWithProjects.includes(name)) {
      pinnedEmptyWorkspaces.add(name);
      pinnedEmptyWorkspaces = pinnedEmptyWorkspaces;
    }
  }

  // v3.0.1 (dogfood, Harald hit this 3-4x): deleting a workspace WIPES it
  // fully — its runtime, every project in it, and its JDT analysis data.
  // The delete-workspace control sits next to the deploy/redeploy controls,
  // so it was mis-hit when the intent was "remove deploy to agent and
  // redeploy". Every other destructive action already confirms; these did
  // not. Guard each delete behind an explicit, consequence-naming confirm.
  /** Delete every workspace: its service, its projects and their analysis data. "Delete all" lives
   * on the Workspaces panel since 2026-10-22, and its one confirm NAMES every workspace it takes. */
  async function deleteAllWorkspaces() {
    const names = [...knownWorkspaces];
    if (names.length === 0) return;
    const projectsTotal = ($appStore.projects ?? []).length;
    if (
      !(await confirmDestructive(
        `Delete ALL ${names.length} workspace${names.length === 1 ? "" : "s"}: ${names.join(", ")}?\n\n` +
          `This removes their ${projectsTotal} project${projectsTotal === 1 ? "" : "s"} and all ` +
          `analysis data, and cannot be undone. Your project source files on disk are NOT deleted.`,
      ))
    ) {
      return;
    }
    for (const name of names) {
      await appStore.deleteWorkspaceEntry(name);
    }
    pinnedEmptyWorkspaces.clear();
    pinnedEmptyWorkspaces = pinnedEmptyWorkspaces;
    activeWorkspaceName = "";
  }

  function confirmDeleteWorkspace(name: string): Promise<boolean> {
    const count = ($appStore.projects ?? []).filter(
      (p) => p.workspaceName === name,
    ).length;
    const scope =
      count > 0
        ? `its ${count} project${count === 1 ? "" : "s"} and their analysis data`
        : "its analysis data";
    return confirmDestructive(
      `Delete the ENTIRE workspace "${name}"?\n\n` +
        `This removes its running service, ${scope}, and cannot be undone. ` +
        `Your project source files on disk are NOT deleted. ` +
        `To only change agent deployment, use the deploy controls instead.`,
    );
  }
  $: held = heldButtons({ isBusy: $appStore.isBusy, startBusy: $appStore.startBusy, startRunning: $appStore.startRunning, deployBusy: $appStore.deployBusy ?? false });
  $: runtimeSource = $appStore.settings?.globalRuntimeSource;
  $: runtimeSubtitle = (() => {
    const ver =
      managerAppVersion.length > 0
        ? formatManagerVersionForUi(managerAppVersion)
        : "…";
    const prefix = `jawata-studio ${ver} | `;
    if (runtimeSource?.kind === "localJar") {
      const jarPath = runtimeSource.jarPath?.trim() ?? "";
      if (!jarPath) {
        return `${prefix}JAWATA local JAR (path not set)`;
      }
      const jarName = jarPath.split(/[\\/]/).pop() ?? jarPath;
      return `${prefix}JAWATA local JAR ${jarName}`;
    }

    if ($appStore.installedRuntime?.version) {
      return `${prefix}JAWATA ${$appStore.installedRuntime.version}${
        $appStore.releaseStatus?.updateAvailable
          ? ` (update: ${$appStore.releaseStatus.latestVersion ?? "available"})`
          : ""
      }`;
    }
    return `${prefix}JAWATA runtime not downloaded`;
  })();
  // Sprint 10 v0.10.4: workspace + project count summary, shown next to
  // the runtime subtitle so the user sees managed scope at a glance.
  $: workspaceSubtitle = (() => {
    const wsCount = knownWorkspaces.length;
    const projCount = $appStore.projects?.length ?? 0;
    if (wsCount === 0 && projCount === 0) return "no workspaces yet";
    return `${wsCount} workspace${wsCount === 1 ? "" : "s"} · ${projCount} project${projCount === 1 ? "" : "s"}`;
  })();
  $: runtimeSubtitleTitle =
    runtimeSource?.kind === "localJar" && runtimeSource.jarPath?.trim()
      ? runtimeSource.jarPath
      : runtimeSubtitle;

  onMount(followEditorTheme);
  // A login can fail long after the Seats page was left: the app hears it, the page shows it.
  onMount(() => {
    const stop = listen<LoginFailure>(LOGIN_FAILED_EVENT, (payload) => loginFailures.failed(payload));
    return () => {
      void stop.then((off) => off()).catch(() => {});
    };
  });
  onMount(() => {
    void getManagerAppVersion().then((v) => {
      managerAppVersion = v;
    });
    appStore.load();
    void subscribeQuitRequested();

    if (typeof window !== "undefined") {
      const mediaQuery = window.matchMedia("(max-width: 960px)");
      const updateCompact = () => {
        const wasCompact = isCompactLayout;
        isCompactLayout = mediaQuery.matches;
        if (wasCompact && !isCompactLayout) {
          lastDashboardWidth = getDashboardWidth();
          applyClampedWidth();
          return;
        }
        lastDashboardWidth = getDashboardWidth();
      };
      updateCompact();
      window.addEventListener("resize", handleWindowResize);
      mediaQuery.addEventListener("change", updateCompact);

      return () => {
        window.removeEventListener("resize", handleWindowResize);
        mediaQuery.removeEventListener("change", updateCompact);
      };
    }
  });

  onDestroy(() => {
    stopSplitterDrag();
    unlistenQuitRequested?.();
    unlistenQuitRequested = undefined;
  });

  interface QuitPromptPayload {
    source: "tray" | "window";
    runningServices: number;
    trayEnabled: boolean;
  }

  async function subscribeQuitRequested() {
    unlistenQuitRequested = await listen<QuitPromptPayload>(
      "jawata://quit-requested",
      async (payload) => {
        await handleQuitPrompt(payload);
      }
    );
  }

  /** Labels of the three-exit quit dialog while it is open; empty when no quit dialog is shown. */
  let quitLabels: string[] = [];
  /** The last COMPACT line of the running compaction, shown as its progress. */
  let quitProgress = "";
  /** The COMPACT lines of the running compaction so far. */
  let quitLines: string[] = [];
  /** The last line of a compaction that failed, shown with Quit and Cancel. */
  let quitFailure = "";
  /** True while the studio waits for a compaction, so Cancel stops it. */
  let quitCompacting = false;
  /** True when the person pressed Cancel during the compaction, so its exit 3 is not a failure. */
  let quitCancelledByPerson = false;
  let unlistenCompaction: (() => void) | undefined;
  let unlistenCompactionEnded: (() => void) | undefined;

  /** Subscribes to the compaction's progress and end while a compaction runs. */
  async function subscribeCompaction() {
    unlistenCompaction = await listen<string>("jawata://store-compaction", (line) => {
      quitLines = [...quitLines, line];
      quitProgress = progressLine(quitLines);
    });
    unlistenCompactionEnded = await listen<{ exitCode: number; last: string }>(
      "jawata://store-compaction-ended",
      (end) => {
        quitCompacting = false;
        unlistenCompaction?.();
        unlistenCompactionEnded?.();
        const decision = endedDecision(end.exitCode, quitCancelledByPerson, end.last);
        quitCancelledByPerson = false;
        quitFailure = decision.failure;
        quitLabels = decision.labels;
      }
    );
  }

  /** Does the button the person pressed in the three-exit quit dialog. */
  function chooseQuit(label: string) {
    if (label === "Cancel") {
      if (quitCompacting) {
        quitCompacting = false;
        quitCancelledByPerson = true;
        void performQuitAction("cancelCompaction");
      }
      quitLabels = [];
      quitFailure = "";
      return;
    }
    if (label === "Quit" || label === "Stop and quit") {
      quitLabels = [];
      void performQuitAction(label === "Quit" ? "quit" : "stopAndQuit");
      return;
    }
    quitCompacting = true;
    quitLines = [];
    quitProgress = "";
    quitFailure = "";
    quitLabels = ["Cancel"];
    // The listeners are set up before the engine is asked to compact, so no line or end is missed.
    void runInOrder(subscribeCompaction, () => performQuitAction("compactAndQuit"));
  }

  async function handleQuitPrompt(payload: QuitPromptPayload) {
    const running = payload.runningServices;
    const context = await getQuitPromptContext();
    const first = firstDialog(payload.source === "tray" ? "tray" : "window", running, payload.trayEnabled, context.storeCompactable);

    if (first === "three-exits") {
      quitLabels = quitExits(running, context.storeCompactable) ?? [];
      quitFailure = "";
      return;
    }
    if (first === "quit-confirm") {
      if (await confirmDestructive("Do you really want to shut down jawata-studio?")) {
        await performQuitAction("quit");
      }
      return;
    }
    if (first === "tray-stop") {
      const stopAndQuit = await confirmDestructive(
        `Quit will stop ${running} running MCP service(s). Press OK to stop services and quit.`
      );
      if (stopAndQuit) {
        await performQuitAction("stopAndQuit");
        return;
      }
      if (payload.trayEnabled && (await confirmDestructive("Keep services running and hide window to tray instead?"))) {
        await performQuitAction("hideToTray");
      }
      return;
    }

    if (first === "hide-to-tray") {
      if (await confirmDestructive("MCP services are still running. Hide to tray and keep them running?")) {
        await performQuitAction("hideToTray");
        return;
      }
      if (context.storeCompactable) {
        quitLabels = quitExits(running, true) ?? [];
        quitFailure = "";
        return;
      }
    }
    if (await confirmDestructive(`Quit and stop ${running} running MCP service(s)?`)) {
      await performQuitAction("stopAndQuit");
    }
  }

  function handleSettingsSave(event: CustomEvent<UpdateSettingsInput>) {
    appStore.updateManagerSettings(event.detail);
  }

  function clampLeftPanelWidth(width: number): number {
    if (isCompactLayout) {
      return leftPanelWidth;
    }

    const layoutWidth = dashboardLayoutEl?.clientWidth ?? window.innerWidth;
    const maxAllowedByLayout = Math.max(
      MIN_LEFT_PANEL_WIDTH,
      layoutWidth - MIN_RIGHT_PANEL_WIDTH - SPLITTER_WIDTH
    );
    const maxWidth = Math.min(MAX_LEFT_PANEL_WIDTH, maxAllowedByLayout);
    return Math.max(MIN_LEFT_PANEL_WIDTH, Math.min(width, maxWidth));
  }

  function getDashboardWidth(): number {
    if (typeof window === "undefined") {
      return 0;
    }
    return dashboardLayoutEl?.clientWidth ?? window.innerWidth;
  }

  function applyClampedWidth() {
    if (isCompactLayout || currentView !== "dashboard") {
      return;
    }
    const clamped = clampLeftPanelWidth(leftPanelWidth);
    if (clamped !== leftPanelWidth) {
      leftPanelWidth = clamped;
    }
  }

  function stopSplitterDrag() {
    if (!isDraggingSplitter) {
      return;
    }
    isDraggingSplitter = false;
    splitterPointerId = null;
    window.removeEventListener("pointermove", handleSplitterPointerMove);
    window.removeEventListener("pointerup", handleSplitterPointerUp);
    window.removeEventListener("pointercancel", handleSplitterPointerUp);
  }

  function handleSplitterPointerMove(event: PointerEvent) {
    if (!isDraggingSplitter) {
      return;
    }
    const delta = event.clientX - dragStartX;
    leftPanelWidth = clampLeftPanelWidth(dragStartWidth + delta);
  }

  function handleSplitterPointerUp(event: PointerEvent) {
    if (splitterPointerId !== null && event.pointerId !== splitterPointerId) {
      return;
    }
    stopSplitterDrag();
    lastDashboardWidth = getDashboardWidth();
  }

  function handleSplitterPointerDown(event: PointerEvent) {
    if (isCompactLayout) {
      return;
    }
    event.preventDefault();
    splitterPointerId = event.pointerId;
    dragStartX = event.clientX;
    dragStartWidth = leftPanelWidth;
    isDraggingSplitter = true;
    leftPanelWidth = clampLeftPanelWidth(leftPanelWidth);
    window.addEventListener("pointermove", handleSplitterPointerMove);
    window.addEventListener("pointerup", handleSplitterPointerUp);
    window.addEventListener("pointercancel", handleSplitterPointerUp);
  }

  function handleWindowResize() {
    if (isCompactLayout || currentView !== "dashboard") {
      lastDashboardWidth = getDashboardWidth();
      return;
    }

    const nextWidth = getDashboardWidth();
    if (nextWidth <= 0) {
      return;
    }

    if (lastDashboardWidth <= 0) {
      lastDashboardWidth = nextWidth;
      applyClampedWidth();
      return;
    }

    const scaledWidth = (leftPanelWidth / lastDashboardWidth) * nextWidth;
    const clamped = clampLeftPanelWidth(scaledWidth);
    if (clamped !== leftPanelWidth) {
      leftPanelWidth = clamped;
    }
    lastDashboardWidth = nextWidth;
  }

  $: if (currentView === "dashboard") {
    applyClampedWidth();
    const width = getDashboardWidth();
    if (width > 0) {
      lastDashboardWidth = width;
    }
  }
</script>

<svelte:head>
  <title>{title}</title>
</svelte:head>

<svelte:window on:contextmenu={handleGlobalContextMenu} />

<main class="app-shell full-height-shell">
  <header class="hero panel">
    <div class="header-content">
      <div>
        <h1>{title}</h1>
        {#if showStudioLine}
          <p class="title-subline muted" title={runtimeSubtitleTitle}>{runtimeSubtitle}</p>
        {/if}
        <p class="title-subline muted">{workspaceSubtitle}</p>
      </div>
      <nav class="nav-tabs">
        <button
          class="tab {currentView === 'dashboard' ? 'active' : ''}"
          on:click={() => (currentView = 'dashboard')}
          type="button"
        >
          Dashboard
        </button>
        <button
          class="tab {currentView === 'memory' ? 'active' : ''}"
          on:click={() => (currentView = 'memory')}
          type="button"
        >
          Memory
        </button>
        <button
          class="tab {currentView === 'field' ? 'active' : ''}"
          on:click={() => (currentView = 'field')}
          type="button"
        >
          Reporting
        </button>
        <button
          class="tab {currentView === 'seats' ? 'active' : ''}"
          on:click={() => (currentView = 'seats')}
          type="button"
        >
          Seats
        </button>
        <button
          class="tab {currentView === 'workflow' ? 'active' : ''}"
          on:click={() => (currentView = 'workflow')}
          type="button"
        >
          Workflow
        </button>
        {#if hostScreens.comments}
          <button
            class="tab {currentView === 'comments' ? 'active' : ''}"
            on:click={() => (currentView = 'comments')}
            type="button"
          >
            Comments
          </button>
        {/if}
        <button
          class="tab {currentView === 'settings' ? 'active' : ''}"
          on:click={() => (currentView = 'settings')}
          type="button"
        >
          Settings
        </button>
        <button
          class="tab {currentView === 'help' ? 'active' : ''}"
          on:click={() => (currentView = 'help')}
          type="button"
        >
          Help
        </button>
      </nav>
    </div>
  </header>

  {#if visibleError($appStore.error) !== undefined}
    <div class="banner error">
      <span>{visibleError($appStore.error)}</span>
      <button on:click={() => appStore.clearError()} type="button">Dismiss</button>
    </div>
  {/if}

  {#if currentView === 'dashboard'}
    <section class="dashboard-main">
      <section class="dashboard-content">
        <section
          bind:this={dashboardLayoutEl}
          class={`layout dashboard-layout ${isDraggingSplitter ? "is-resizing" : ""}`}
          style={`--left-panel-width: ${leftPanelWidth}px;`}
        >
          <div class="dashboard-column dashboard-column-stack">
            <WorkspaceList
              activeWorkspaceName={activeWorkspaceName}
              disabled={held.listEdit}
              navDisabled={held.other}
              knownWorkspaces={knownWorkspaces}
              onSelect={activateWorkspace}
              onRename={(oldName, newName) => appStore.renameWorkspaceEntry(oldName, newName)}
              onDeleteAll={deleteAllWorkspaces}
              onDelete={async (name) => {
                if (!(await confirmDeleteWorkspace(name))) return;
                appStore.deleteWorkspaceEntry(name);
                pinnedEmptyWorkspaces.delete(name);
                pinnedEmptyWorkspaces = pinnedEmptyWorkspaces;
                if (activeWorkspaceName === name) {
                  activeWorkspaceName = workspacesWithProjects.find((n) => n !== name) ?? "";
                }
              }}
              onProjectsDropped={(workspaceName, projectIds) => {
                for (const id of projectIds) {
                  appStore.setProjectWorkspaceEntry(id, workspaceName);
                }
              }}
              eclipseWorkspaces={$appStore.eclipseWorkspaces ?? []}
              onForgetEclipse={(path) => appStore.forgetEclipseWorkspace(path)}
              projects={$appStore.projects ?? []}
              runtimeStatuses={$appStore.runtimeStatuses ?? {}}
            />
            <ProjectForm
              projectCount={($appStore.projects ?? []).length}
              ready={!!$appStore.settings}
              activeWorkspaceName={activeWorkspaceName}
              disabled={held.other}
              on:imported={() => appStore.load()}
            />
          </div>

          <div
            aria-hidden={isCompactLayout}
            class="dashboard-splitter"
            on:pointerdown={handleSplitterPointerDown}
            role="separator"
            tabindex="-1"
          ></div>

          <div class="dashboard-column">
            <ProjectList
              disabled={$appStore.isBusy}
              startBusy={$appStore.startBusy}
              onSelect={(projectId) => appStore.selectProject(projectId)}
              onStart={(projectId) => appStore.startProject(projectId)}
              onStartWorkspaces={(workspaceNames) => appStore.startWorkspaces(workspaceNames)}
              startRunning={$appStore.startRunning ?? false}
              onStartAll={() => appStore.startAllProjects()}
              onStop={(projectId) => appStore.stopProject(projectId)}
              onStopAll={() => appStore.stopAllProjects()}
              onReloadAll={() => appStore.reloadAllProjects()}
              onDelete={async (projectId) => {
                // Every deletion asks first, naming what it removes (his ruling 2026-10-22).
                const project = ($appStore.projects ?? []).find((p) => p.id === projectId);
                const last =
                  ($appStore.projects ?? []).filter((p) => p.workspaceName === project?.workspaceName)
                    .length === 1;
                if (
                  !(await confirmDestructive(
                    `Delete the project "${project?.name ?? projectId}" from workspace ` +
                      `"${project?.workspaceName ?? "?"}"?\n\n` +
                      `It leaves the workspace and its analysis data is removed.` +
                      (last ? ` It is the workspace's last project, so the workspace goes too.` : ``) +
                      ` Your source files at ${project?.projectPath ?? "its folder"} are NOT deleted.`,
                  ))
                ) {
                  return;
                }
                appStore.deleteProjectEntry(projectId);
              }}
              onDeploy={(mode, targetClients) => appStore.deployToAgents(mode, targetClients)}
              onSetWorkspace={(projectId, workspaceName) => appStore.setProjectWorkspaceEntry(projectId, workspaceName)}
              onRenameProject={(projectId, name) => appStore.renameProjectEntry(projectId, name)}
              onRenameWorkspace={(oldName, newName) => appStore.renameWorkspaceEntry(oldName, newName)}
              onDeleteWorkspace={async (name) => {
                if (!(await confirmDeleteWorkspace(name))) return;
                appStore.deleteWorkspaceEntry(name);
                pinnedEmptyWorkspaces.delete(name);
                pinnedEmptyWorkspaces = pinnedEmptyWorkspaces;
                if (activeWorkspaceName === name) {
                  activeWorkspaceName = workspacesWithProjects.find((n) => n !== name) ?? "";
                }
              }}
              knownWorkspaces={knownWorkspaces}
              deployTargetDefaults={$appStore.settings?.deployTargets ?? { antigravity: true, claude: true, codex: true, copilotCli: true, cursor: true, vscode: true }}
              deployBusy={$appStore.deployBusy ?? false}
              deployError={$appStore.deployError}
              lastDeployResult={$appStore.lastDeployResult}
              projects={$appStore.projects ?? []}
              projectErrors={$appStore.projectErrors ?? {}}
              runtimeStatuses={$appStore.runtimeStatuses ?? {}}
              workspaceReadable={$appStore.workspaceReadable ?? {}}
              projectUnhealthy={$appStore.projectUnhealthy ?? {}}
              workspaceWarnings={$appStore.workspaceWarnings ?? {}}
              selectedProjectId={$appStore.selectedProjectId}
            />
          </div>
        </section>
      </section>

    </section>
  {:else if currentView === 'settings'}
    <section class="dashboard-main">
      {#if $appStore.settings}
        <RuntimeSettings
          bootstrap={$appStore.bootstrap}
          disabled={held.other}
          installedRuntime={$appStore.installedRuntime}
          lastCleanupSummary={$appStore.lastCleanupSummary}
          lastServiceProbe={$appStore.lastServiceProbe}
          releaseStatus={$appStore.releaseStatus}
          engineActivity={$appStore.engineActivity}
          serviceProbeBusy={$appStore.serviceProbeBusy ?? false}
          serviceProbeError={$appStore.serviceProbeError}
          saveMessage={$appStore.settingsSaveMessage}
          saveStatus={$appStore.settingsSaveStatus ?? "idle"}
          settings={$appStore.settings}
          workspaceRuntimeSettings={$appStore.workspaceRuntimeSettings ?? []}
          on:setWorkspaceHeapBound={(event) =>
            appStore.setWorkspaceHeapBound(event.detail.workspaceName, event.detail.maxHeapMb)}
          on:setWorkspaceDebuggable={(event) =>
            appStore.setWorkspaceDebuggable(event.detail.workspaceName, event.detail.debuggable)}
          on:setWorkspacePlansFolder={(event) =>
            appStore.setWorkspacePlansFolder(event.detail.workspaceName, event.detail.folder)}
          on:cleanGeneratedData={() => appStore.cleanAllGeneratedData()}
          on:cleanLogs={() => appStore.cleanAllLogs()}
          on:cleanWorkspaces={() => appStore.cleanAllWorkspaces()}
          on:clearCleanupSummary={() => appStore.clearCleanupSummary()}
          on:clearServiceProbeError={() => appStore.clearServiceProbeError()}
          on:download={() => appStore.downloadLatestRuntime()}
          on:edited={() => appStore.markSettingsEdited()}
          on:probeServices={() => appStore.probeServices()}
          on:redetectMcpPaths={() => appStore.redetectMcpClientPaths()}
          on:refresh={() => appStore.load()}
          on:save={handleSettingsSave}
        />
      {:else}
        <section class="panel stack">
          <h2>Settings</h2>
          <p class="muted">Loading settings...</p>
        </section>
      {/if}
    </section>
  {:else if currentView === 'memory' && hostScreens.memory}
    <section class="dashboard-main">
      <div use:hostMount={'memory'}></div>
    </section>
  {:else if currentView === 'memory'}
    <section class="dashboard-main">
      {#if $appStore.settings}
        <MemoryView
          disabled={held.other}
          settings={$appStore.settings}
          on:refresh={() => appStore.load()}
        />
      {:else}
        <section class="panel stack">
          <h2>Memory / Database</h2>
          <p class="muted">Loading settings...</p>
        </section>
      {/if}
    </section>
  {:else if currentView === 'field' && hostScreens.field}
    <section class="dashboard-main">
      <div use:hostMount={'field'}></div>
    </section>
  {:else if currentView === 'field'}
    <!-- Sprint 28b (D2/D10): the field view. Passive — it renders the local
         recording and carries the /report tile's two switches. -->
    <section class="dashboard-main">
      <FieldView disabled={held.other} />
    </section>
  {:else if currentView === 'seats' && hostScreens.seats}
    <section class="dashboard-main">
      <div use:hostMount={'seats'}></div>
    </section>
  {:else if currentView === 'seats'}
    <!-- Sprint 28g (D19/D20): the seats view. A change is written by the view, then the SEAT
         part of a deploy runs so it reaches the agents' directories — not a full deploy, which
         rewrote every client's MCP configuration and started a store load per toggle (C11-4). -->
    <section class="dashboard-main">
      <SeatsView
        disabled={held.other || held.deploy}
        on:changed={() => appStore.deploySeats()}
      />
    </section>
  {:else if currentView === 'workflow' && hostScreens.workflow}
    <section class="dashboard-main">
      <div use:hostMount={'workflow'}></div>
    </section>
  {:else if currentView === 'workflow'}
    <!-- Sprint 28h, S18a (D51): who hires whom. Written like a seat setting, then the seat part of
         a deploy runs so the three lines reach the seat files the engine reads. -->
    <section class="dashboard-main">
      <WorkflowView
        disabled={held.other || held.deploy}
        on:changed={() => appStore.deploySeats()}
      />
    </section>
  {:else if currentView === 'comments' && hostScreens.comments}
    <section class="dashboard-main">
      <div use:hostMount={'comments'}></div>
    </section>
  {:else if currentView === 'help'}
    <section class="dashboard-main">
      <HelpView
        engineVersion={runtimeSource?.kind === "localJar"
          ? "local jar"
          : ($appStore.installedRuntime?.version ?? "")}
      />
    </section>
  {/if}
  <EngineBar installed={runtimeSource?.kind === "localJar" ? null : ($appStore.installedRuntime?.version ?? null)} />
</main>

<ConfirmDialog />
<QuitDialog labels={quitLabels} progress={quitProgress} failure={quitFailure} onChoose={chooseQuit} />
<EditorUpdatePrompt />

{#if globalContextMenu}
  <ContextMenu
    items={globalContextMenu.items}
    onClose={() => (globalContextMenu = null)}
    x={globalContextMenu.x}
    y={globalContextMenu.y}
  />
{/if}
