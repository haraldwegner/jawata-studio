/** The labels of the three-exit quit dialog, or null when the store cannot be compacted (the old two-button path). */
export function quitExits(running: number, storeCompactable: boolean): string[] | null {
  if (!storeCompactable) {
    return null;
  }
  return running > 0 ? ['Cancel', 'Stop and quit', 'Stop, compact and quit'] : ['Cancel', 'Quit', 'Compact and quit'];
}

/** What the dialog shows when a compaction ends: its labels (empty closes it) and the failure line shown with them. */
export type EndedDecision = { labels: string[]; failure: string };

/** The first dialog a quit shows: the three exits, the hide-to-tray question, or one of the old questions. */
export type FirstDialog = 'three-exits' | 'hide-to-tray' | 'tray-stop' | 'quit-confirm' | 'stop-confirm';

/** Decides what the dialog shows when a compaction ends: exit 0 or a run the person cancelled closes it; any other failure shows Quit and Cancel with its last line. */
export function endedDecision(exitCode: number, cancelledByPerson: boolean, last: string): EndedDecision {
  if (exitCode === 0 || (exitCode === 3 && cancelledByPerson)) {
    return { labels: [], failure: '' };
  }
  return { labels: ['Quit', 'Cancel'], failure: last };
}

/** Runs the listener step to its end, then the action step, so the action is never asked before its listeners exist. */
export async function runInOrder(listen: () => Promise<void>, act: () => Promise<void>): Promise<void> {
  await listen();
  await act();
}

/** Decides the first dialog of a quit: with a compactable store a window quit with services and the tray on keeps its hide question and every other quit, the tray's too, shows the three exits; without one, the old path. */
export function firstDialog(source: 'window' | 'tray', running: number, trayEnabled: boolean, storeCompactable: boolean): FirstDialog {
  if (!storeCompactable) {
    if (running <= 0) return 'quit-confirm';
    if (source === 'tray') return 'tray-stop';
    return trayEnabled ? 'hide-to-tray' : 'stop-confirm';
  }
  if (source === 'window' && running > 0 && trayEnabled) return 'hide-to-tray';
  return 'three-exits';
}

/** The line the progress shows while a compaction runs: the last COMPACT line given, or nothing. */
export function progressLine(lines: string[]): string {
  const compact = lines.filter((line) => line.startsWith('COMPACT '));
  return compact.length > 0 ? compact[compact.length - 1] : '';
}
