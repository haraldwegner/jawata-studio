/**
 * The mouseover of a workspace's "cannot be read" badge: the engine's own warning, which names the cause and the remedy; without one, the
 * consequence only, never a guessed cause (28h z74).
 */
export function unreadableTitle(warning: string | null | undefined): string {
  return warning || "This workspace cannot be read. Refactorings are refused while this is true.";
}

/**
 * The mouseover of a project row's "cannot be read" badge, or null for a row that gets none (28h z74). A row the engine reported gets the
 * engine's reason for it. When the workspace cannot be read and the engine reported none of its rows, which is what it does when every
 * project failed to load, each row gets the workspace's own warning.
 */
export function rowUnreadableTitle(
  verdict: { problem?: string | null; remedy?: string | null } | undefined,
  workspace: { unreadable: boolean; anyRowReported: boolean; warning?: string | null }
): string | null {
  if (verdict) {
    return `${verdict.problem ?? "This project cannot be read."}${verdict.remedy ? "\n\n" + verdict.remedy : ""}`;
  }
  return workspace.unreadable && !workspace.anyRowReported ? unreadableTitle(workspace.warning) : null;
}
