/**
 * The word of a workspace on the Dashboard, from the phases of its projects (moved out of ProjectList.svelte, 28h-bugfixes 2b_0, so it is
 * testable with the node runner, `npm test`).
 *
 * The rule: failed is a fault whatever else is true; all running is running; some running is partial; nothing running and a project waiting
 * its turn in a fleet start is queued ("waiting to start", the tray's word: it is on its way up, not switched off, 2b_0 C2b finding 1);
 * otherwise nothing running is stopped.
 */

export type Phase = "running" | "stopped" | "starting" | "failed" | "partial" | "queued";

/** The workspace's phase from its projects' phases. */
export function deriveWorkspacePhase(phases: Phase[]): Phase {
  if (phases.length === 0) return "stopped";
  if (phases.some((p) => p === "failed")) return "failed";
  if (phases.every((p) => p === "running")) return "running";
  if (phases.some((p) => p === "running")) return "partial";
  if (phases.some((p) => p === "queued")) return "queued";
  return "stopped";
}

/** The word a row shows for a phase: a workspace waiting its turn in a fleet start reads as the tray says it ("waiting to start"). */
export function phaseWord(phase: string | undefined, detail?: string): string {
  if (phase === "queued" && detail && detail.startsWith("waiting for ")) return detail;
  return phase === "queued" ? "waiting to start" : (phase ?? "stopped");
}

/** The detail a workspace row carries: the detail of its first waiting project that has one. */
export function workspaceDetail(statuses: ({ phase?: string; detail?: string } | undefined)[]): string | undefined {
  for (const status of statuses) {
    if (status?.phase === "queued" && status.detail) return status.detail;
  }
  return undefined;
}
