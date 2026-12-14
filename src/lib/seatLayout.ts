// How the Seats page is laid out (28h D58 (g), the mockup he decided on 2026-11-27). Dependency free, so `npm test` holds it.

const CONVERSATION = ["main", "btw"];
const LEADS = ["pm", "chief-engineer", "test-manager"];
const WORKERS = ["developer", "senior-developer", "test-writer", "tester"];
const WATCHERS = ["observer"];

interface Placed {
  name: string;
  command: string | null;
  pipeline: boolean;
}

export interface SeatGroup<T> {
  title: string;
  hint: string;
  seats: T[];
}

/** The roles in their groups, in the decided order; a group nothing is in is left out. Every role lands in exactly one group. */
export function seatGroups<T extends Placed>(seats: T[]): SeatGroup<T>[] {
  const named = (names: string[]) => names.flatMap((n) => seats.filter((s) => s.name === n));
  const byName = (list: T[]) => [...list].sort((a, b) => a.name.localeCompare(b.name));
  const fixed = [...CONVERSATION, ...LEADS, ...WORKERS, ...WATCHERS];
  const rest = seats.filter((s) => !fixed.includes(s.name));
  return [
    {
      title: "Who you talk to",
      hint: "The principal is the agent you talk to in the jawata chat. btw is the side discussion in the panel on the right. The model chosen here is what the next conversation runs on.",
      seats: named(CONVERSATION),
    },
    {
      title: "Leads",
      hint: "They plan and hand work out: the project manager, the chief engineer and the test manager. You can also call them with their command.",
      seats: named(LEADS),
    },
    {
      title: "Specialists you can call yourself",
      hint: "Each does one job. Type its command in your agent's chat, or let a lead hire it.",
      seats: byName(rest.filter((s) => !s.pipeline)),
    },
    {
      title: "Workers hired by their leads",
      hint: "They carry out what a lead instructs and report back to it.",
      seats: named(WORKERS),
    },
    {
      title: "Watches the workers",
      hint: "jawata puts it on a worker's steps and tells the lead when one did not run as instructed.",
      seats: named(WATCHERS),
    },
    {
      title: "Inside /sprint",
      hint: "The two steps of /sprint. They have no command of their own.",
      seats: byName(rest.filter((s) => s.pipeline)),
    },
  ].filter((group) => group.seats.length > 0);
}

/** The one agent program seen to report how full its context is, which a compaction size is acted on by (28h D58 (c)). */
const REPORTS_CONTEXT = "claude-code";

/** What the one warning line under a role says about the agent it is set to and its compaction size; empty when there is nothing to warn about. */
export function seatWarnings(
  brain: { id?: string; label: string; writesHeldByInstruction: boolean; takesCompactionSize?: boolean | null } | undefined,
  editsFiles: boolean,
  limit: string | null = null,
  conversation = false,
): string[] {
  if (!brain) return [];
  const warnings = brain.writesHeldByInstruction && !editsFiles ? [`${brain.label} cannot be restricted from writing.`] : [];
  if (conversation) {
    // 28h-bugfixes D3: main and btw compact at their size only on a program the engine describes as taking one; an engine that does not say is not guessed
    if (limit !== null && limit !== "none" && brain.takesCompactionSize === false) {
      warnings.push(`${brain.label} takes no compaction size, so this conversation compacts where ${brain.label} does by itself.`);
    }
    return warnings;
  }
  if (limit !== null && limit !== "none" && brain.id !== REPORTS_CONTEXT) {
    warnings.push(`Only Claude Code is checked to report how full its context is, so with ${brain.label} this compaction size may never take effect.`);
  }
  return warnings;
}

/** A tool of a seat's list as written: `category` is true for a category entry (it starts with `@`), which the engine expands. */
export function toolEntries(tools: string[]): { name: string; category: boolean }[] {
  return tools.map((name) => ({ name, category: name.startsWith("@") }));
}

/** The mouseover of a role's name: how it is reached. */
export function nameHint(seat: Placed): string {
  if (seat.name === "btw") return "The side discussion in the panel on the right. You open it there.";
  if (seat.name === "main") return seat.command ? `Your main agent in the jawata chat. Type ${seat.command} to run it in another agent.` : "Your main agent in the jawata chat.";
  if (seat.command) return `Type ${seat.command} in your agent's chat to run this role.`;
  return seat.pipeline
    ? "Runs as one of the two steps of /sprint. It has no command of its own."
    : "Has no command. Another role hires it for a job, gives it a brief, and checks what it returns.";
}

/** The mouseover of a role's command, which is its own switch. */
export function commandHint(seat: { name: string; command: string | null; enabled: boolean }): string {
  if (!seat.enabled) return `Off: ${seat.command} is not in your agents. Click to add it again.`;
  const hired = CONVERSATION.includes(seat.name) ? "" : " A lead can still hire this role.";
  return `On: you can type ${seat.command} in your agents. Click to remove it from them, at once.${hired}`;
}

/** What the Seats row shows of a seat's command: nothing, or the text and whether it is an on/off switch (a deployable seat's). */
export function commandShown(seat: { command: string | null; deployable: boolean }): { text: string; isSwitch: boolean } | null {
  if (!seat.command) return null;
  return { text: seat.command, isSwitch: seat.deployable };
}

/** Whether a failed test is answered with how to log in: only when the program does not say it is logged in. */
export function needsLogin(status: { login: string } | undefined): boolean {
  return !!status && status.login !== "loggedIn";
}

/**
 * What a test run that did not pass says (28h-bugfixes 2e W20c, row 28hb-100). A run that brought an answer back did answer: what failed
 * is in its error, such as an answer from another model than the chosen one. Only a run with no answer says the program did not answer.
 */
export function notPassedText(run: { answer: string | null; error: string | null }, label: string): string {
  if (run.answer) return run.error ? `${label} answered, but the test did not pass: ${run.error}` : `${label} answered, but the test did not pass.`;
  return `${label} did not answer: ${run.error}`;
}

/** What a test run that answered says. */
export function testedText(run: { answer: string | null; seconds: number; modelsUsed: string[]; costUsd: number | null }): string {
  const parts = [`Tested: answered “${run.answer}” in ${run.seconds.toFixed(1)} s`];
  if (run.modelsUsed.length > 0) parts.push(run.modelsUsed[0]);
  if (run.costUsd !== null) parts.push(run.costUsd > 0 && run.costUsd < 0.001 ? "under $0.001" : "$" + run.costUsd.toFixed(3));
  return parts.join(" · ");
}
