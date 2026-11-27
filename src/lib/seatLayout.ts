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

/** What the one warning line under a role says about the agent it is set to; empty when there is nothing to warn about. */
export function seatWarnings(brain: { label: string; writesHeldByInstruction: boolean } | undefined, changesCode: boolean): string[] {
  return brain?.writesHeldByInstruction && !changesCode ? [`${brain.label} cannot be restricted from writing.`] : [];
}
