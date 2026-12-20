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

/** The wait of a workspace queued in a fleet start, from the status's typed fields (R-A7; the detail text is never parsed). */
export interface Wait {
  waitingFor?: string | null;
  secondsLeft?: number | null;
  waitLimitSecs?: number | null;
}

/** The word a row shows for a phase: a queued row names the workspace it waits for, with the seconds left when it is the active wait; else "waiting to start". */
export function phaseWord(phase: string | undefined, wait?: Wait): string {
  if (phase === "queued" && wait?.waitingFor) {
    if (typeof wait.secondsLeft === "number" && typeof wait.waitLimitSecs === "number") {
      return `waiting for ${wait.waitingFor}, ${wait.secondsLeft} s of ${wait.waitLimitSecs}`;
    }
    return `waiting for ${wait.waitingFor}`;
  }
  return phase === "queued" ? "waiting to start" : (phase ?? "stopped");
}

/** The wait a workspace row carries: the typed wait of its first waiting project that names one. */
export function workspaceWait(statuses: ({ phase?: string } & Wait | undefined)[]): Wait | undefined {
  for (const status of statuses) {
    if (status?.phase === "queued" && status.waitingFor) {
      return { waitingFor: status.waitingFor, secondsLeft: status.secondsLeft, waitLimitSecs: status.waitLimitSecs };
    }
  }
  return undefined;
}
