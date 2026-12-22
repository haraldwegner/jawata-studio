<script lang="ts">
  import type { EclipseWorkspaceRow, ProjectRecord, RuntimeStatusRecord } from "../api/tauri";
  import ContextMenu from "./ContextMenu.svelte";

  type ContextMenuItem = {
    label: string;
    onSelect: () => void;
    danger?: boolean;
    disabled?: boolean;
  };

  export let projects: ProjectRecord[] = [];
  /** The Eclipse workspaces, running or not (28k Stage 20). They are shown, never switched: the rows below carry
   * no switch, no start and no stop, and the backend row holds the one verdict (`running`) that the tray reads too. */
  export let eclipseWorkspaces: EclipseWorkspaceRow[] = [];
  export let runtimeStatuses: Record<string, RuntimeStatusRecord> = {};
  export let activeWorkspaceName: string;
  export let disabled = false;
  /** Holds only the controls that change nothing a running start walks: the row's switch button and "+ New workspace…".
   * `disabled` keeps Rename, Delete, Delete all and the context menu. */
  export let navDisabled = false;
  export let onSelect: (workspaceName: string) => void;
  /** Optional: rename a workspace on the left. When omitted the icon
   * is hidden. */
  export let onRename: ((oldName: string, newName: string) => void) | undefined = undefined;
  /** Optional: delete a workspace on the left. When omitted the icon
   * is hidden. */
  export let onDelete: ((name: string) => void) | undefined = undefined;
  /** Optional: delete every workspace. Lives here, beside the workspaces it removes
   * (his ruling 2026-10-22), and is greyed while any workspace runs. */
  export let onDeleteAll: (() => void) | undefined = undefined;
  /** Optional: stop listing an Eclipse workspace that is not running (right-click on its row). Nothing is
   * stopped or deleted. */
  export let onForgetEclipse: ((path: string) => void) | undefined = undefined;
  /** Optional: drop handler for projects dragged from ProjectList onto
   * a workspace row. When omitted the rows are not drop targets. */
  export let onProjectsDropped:
    | ((workspaceName: string, projectIds: string[]) => void)
    | undefined = undefined;

  const DND_MIME = "application/x-jawata-projects";
  let dragOverRowName: string | null = null;

  function rowDragOver(event: DragEvent) {
    if (!onProjectsDropped) return;
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    event.preventDefault();
  }

  function rowDragEnter(event: DragEvent, name: string) {
    if (!onProjectsDropped) return;
    event.preventDefault();
    dragOverRowName = name;
  }

  function rowDragLeave(event: DragEvent) {
    if (!onProjectsDropped) return;
    const target = event.currentTarget as HTMLElement | null;
    const next = event.relatedTarget as Node | null;
    if (!target || !next || !target.contains(next)) {
      dragOverRowName = null;
    }
  }

  function rowDrop(event: DragEvent, name: string) {
    if (!onProjectsDropped) return;
    event.preventDefault();
    dragOverRowName = null;
    const raw = event.dataTransfer?.getData(DND_MIME);
    if (!raw) return;
    let ids: string[];
    try {
      ids = JSON.parse(raw);
    } catch {
      return;
    }
    if (!Array.isArray(ids) || ids.length === 0) return;
    onProjectsDropped(name, ids);
  }
  /** All workspaces the UI knows about, including pinned empty ones
   * (newly-created via "+ New workspace…" with no projects yet).
   * Sorted, deduped — owner is App.svelte. */
  export let knownWorkspaces: string[] = [];

  /** Unsaved name for the "+ New workspace" inline input. Bound to the
   * input only when isCreating === true. */
  let isCreating = false;
  let newName = "";

  type Phase = "running" | "stopped" | "starting" | "partial";
  /** Reduce a (count, running) tally to the workspace's aggregate phase.
   *
   * The same collapse ProjectList had, one file over: mixed became "starting",
   * which is amber, so a partly-running workspace was reported as though
   * something were wrong. Empty → stopped; all running → running; none
   * running → stopped; SOME running → partial. */
  function derivePhase(count: number, running: number): Phase {
    if (count === 0) return "stopped";
    if (running === count) return "running";
    if (running === 0) return "stopped";
    return "partial";
  }

  /** Per-workspace summary derived from the union of `knownWorkspaces`
   * and `projects`: every known workspace renders a row, even if it has
   * no projects yet. */
  $: workspaceSummary = (() => {
    const byName: Record<
      string,
      { count: number; running: number; live: number }
    > = {};
    for (const name of knownWorkspaces) {
      byName[name] = { count: 0, running: 0, live: 0 };
    }
    for (const project of projects) {
      const name = project.workspaceName || "workspace-default";
      if (!byName[name]) {
        byName[name] = { count: 0, running: 0, live: 0 };
      }
      byName[name].count += 1;
      const status = runtimeStatuses[project.id];
      if (status?.phase === "running") {
        byName[name].running += 1;
      }
      // LIVE is the backend's answer (running or starting; a cold import can take minutes, and a starting workspace is as
      // undeletable as a running one): the screens read the flag and never spell the rule out (S19-10b).
      if (status?.live) {
        byName[name].live += 1;
      }
    }
    return Object.keys(byName)
      .sort()
      .map((name) => ({
        name,
        count: byName[name].count,
        running: byName[name].running,
        live: byName[name].live,
        phase: derivePhase(byName[name].count, byName[name].running),
      }));
  })();

  $: anyRunning = workspaceSummary.some((ws) => ws.live > 0);

  function startCreate() {
    isCreating = true;
    newName = "";
  }

  function commitCreate() {
    const trimmed = newName.trim();
    if (trimmed.length === 0) {
      isCreating = false;
      return;
    }
    onSelect(trimmed);
    isCreating = false;
    newName = "";
  }

  function cancelCreate() {
    isCreating = false;
    newName = "";
  }

  function handleNewKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      commitCreate();
    } else if (event.key === "Escape") {
      event.preventDefault();
      cancelCreate();
    }
  }

  function promptRename(name: string) {
    if (!onRename) return;
    const next = window.prompt(`Rename workspace "${name}" to:`, name);
    if (next && next.trim().length > 0 && next.trim() !== name) {
      onRename(name, next.trim());
    }
  }

  function confirmDelete(name: string, _count: number) {
    // Finding #8: the confirmation is a single native dialog raised in App
    // (confirmDeleteWorkspace). window.confirm() is a no-op in the webview,
    // so this delegates and lets App own the one real prompt.
    onDelete?.(name);
  }

  /** What the hover says about an Eclipse row: whose it is, and that studio only shows it. */
  function eclipseTitle(ew: EclipseWorkspaceRow): string {
    const where = ew.path ? ` (${ew.path})` : "";
    const names = ew.projects.map((p) => p.name).join(", ");
    return (
      `Eclipse workspace${where}. Studio shows it and cannot start or stop it: open or close it in Eclipse. Right-click a workspace that is not running to forget it.` +
      (names ? ` Projects: ${names}.` : "")
    );
  }

  function openEclipseContextMenu(event: MouseEvent, ew: EclipseWorkspaceRow) {
    event.preventDefault();
    event.stopPropagation();
    if (disabled || ew.running || !ew.path || !onForgetEclipse) return;
    const path = ew.path;
    contextMenu = {
      x: event.clientX,
      y: event.clientY,
      items: [{ label: "Forget this workspace", onSelect: () => onForgetEclipse?.(path) }],
    };
  }

  /** Currently-open right-click context menu. Closed = null. */
  let contextMenu: { x: number; y: number; items: ContextMenuItem[] } | null = null;

  function openWorkspaceContextMenu(
    event: MouseEvent,
    ws: { name: string; count: number; live: number },
  ) {
    event.preventDefault();
    event.stopPropagation();
    if (disabled) return;
    const items: ContextMenuItem[] = [];
    if (onRename) {
      items.push({ label: "Rename workspace", onSelect: () => promptRename(ws.name) });
    }
    if (onDelete) {
      items.push({
        label: ws.live > 0 ? "Delete workspace (stop it first)" : "Delete workspace",
        danger: true,
        disabled: ws.live > 0,
        onSelect: () => confirmDelete(ws.name, ws.count),
      });
    }
    if (items.length === 0) return;
    contextMenu = { x: event.clientX, y: event.clientY, items };
  }
</script>

<section class="panel stack workspace-list-panel">
  <div class="section-intro">
    <h2 title="Pick a workspace to add new projects to. Projects in one workspace share a single MCP service.">Workspaces</h2>
  </div>

  {#if workspaceSummary.length === 0 && eclipseWorkspaces.length === 0 && !isCreating}
    <p class="muted empty-hint">No workspaces yet. Create one to get started.</p>
  {/if}

  <ul class="workspace-list">
    {#each workspaceSummary as ws (ws.name)}
      <li>
        <div
          class:active={ws.name === activeWorkspaceName}
          class:drag-over={dragOverRowName === ws.name}
          class="workspace-row"
          on:contextmenu={(e) => openWorkspaceContextMenu(e, ws)}
          on:dragenter={(e) => rowDragEnter(e, ws.name)}
          on:dragleave={rowDragLeave}
          on:dragover={rowDragOver}
          on:drop={(e) => rowDrop(e, ws.name)}
          role="presentation"
        >
          <button
            class="workspace-row-select"
            disabled={navDisabled}
            on:click={() => onSelect(ws.name)}
            title="Switch to this workspace (right-click for actions)"
            type="button"
          >
            <span class={`status-lamp ${ws.phase}`}></span>
            <span class="workspace-row-name">{ws.name}</span>
            <span class="workspace-row-meta muted">
              {ws.count} project{ws.count === 1 ? "" : "s"}
              {#if ws.running > 0 && ws.phase !== "running"}
                · {ws.running} running
              {/if}
            </span>
          </button>
          <span class="workspace-row-tools">
            {#if onRename}
              <button
                aria-label={`Rename ${ws.name}`}
                class="workspace-row-icon"
                disabled={disabled}
                on:click|stopPropagation={() => promptRename(ws.name)}
                title="Rename workspace"
                type="button"
              >
                ✎
              </button>
            {/if}
            {#if onDelete}
              <button
                aria-label={`Delete ${ws.name}`}
                class="workspace-row-icon danger"
                disabled={disabled || ws.live > 0}
                on:click|stopPropagation={() => confirmDelete(ws.name, ws.count)}
                title={ws.live > 0
                  ? "A running or starting workspace cannot be deleted. Stop it first."
                  : "Delete this workspace: its service, its projects' registration and their analysis data. Your source files stay. Asks first."}
                type="button"
              >
                ✕
              </button>
            {/if}
          </span>
        </div>
      </li>
    {/each}

    {#each eclipseWorkspaces as ew (ew.id)}
      <li>
        <div
          class="workspace-row workspace-row-eclipse"
          title={eclipseTitle(ew)}
          on:contextmenu={(e) => openEclipseContextMenu(e, ew)}
          role="presentation"
        >
          <span class="workspace-row-select workspace-row-static">
            <span class={`status-lamp ${ew.running ? "running" : "stopped"}`}></span>
            <span class="workspace-row-name">{ew.name}</span>
            <span class="workspace-row-meta muted">
              {#if ew.newerJawata}
                {ew.statusText}
              {:else}
                <span class="eclipse-chip">Eclipse</span>
                {ew.statusText} · {ew.projects.length} project{ew.projects.length === 1 ? "" : "s"}
              {/if}
            </span>
          </span>
        </div>
      </li>
    {/each}

    {#if isCreating}
      <li>
        <div
          class="workspace-row workspace-new-row"
          on:contextmenu|preventDefault|stopPropagation
          role="presentation"
        >
          <span class="status-lamp stopped"></span>
          <input
            bind:value={newName}
            class="workspace-new-input"
            on:blur={commitCreate}
            on:contextmenu|preventDefault|stopPropagation
            on:keydown={handleNewKeydown}
            placeholder="New workspace name"
            title="Type a workspace name. Enter to create, Esc to cancel."
            autofocus
          />
        </div>
      </li>
    {/if}
  </ul>

  {#if !isCreating}
    <button
      class="workspace-add"
      disabled={navDisabled}
      on:click={startCreate}
      on:contextmenu|preventDefault|stopPropagation
      title="Create a new empty workspace"
      type="button"
    >
      + New workspace…
    </button>
  {/if}

  {#if onDeleteAll && workspaceSummary.length > 0}
    <button
      class="workspace-delete-all danger"
      disabled={disabled || anyRunning}
      on:click={onDeleteAll}
      title={anyRunning
        ? "Running workspaces cannot be deleted. Stop all services first."
        : "Delete every workspace: services, project registrations and analysis data. Your source files stay. Asks first, naming each one."}
      type="button"
    >
      Delete all workspaces…
    </button>
  {/if}
</section>

{#if contextMenu}
  <ContextMenu
    items={contextMenu.items}
    onClose={() => (contextMenu = null)}
    x={contextMenu.x}
    y={contextMenu.y}
  />
{/if}
