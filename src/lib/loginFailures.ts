/**
 * A brain login that was started from the Seats page and ended in failure (28h-C27-53).
 *
 * The failure arrives as one event, minutes later perhaps, when the person may be on another page. The Seats page is not there then to hear
 * it, so the app hears it and keeps it until the page takes it (review 2026-11-26).
 *
 * Pure and dependency free, so that it is testable with `npm test`.
 */

export interface LoginFailure {
  brain: string;
  why: string;
}

export const LOGIN_FAILED_EVENT = "jawata://brain-login-failed";

export function createLoginFailures() {
  let waiting: LoginFailure[] = [];
  const listeners = new Set<() => void>();
  return {
    /** Keeps a failure; a later one of the same brain replaces it. */
    failed(failure: LoginFailure): void {
      waiting = [...waiting.filter((w) => w.brain !== failure.brain), failure];
      listeners.forEach((tell) => tell());
    },
    /** What has not been shown yet, and from now on has. */
    take(): LoginFailure[] {
      const taken = waiting;
      waiting = [];
      return taken;
    },
    onFailure(tell: () => void): () => void {
      listeners.add(tell);
      return () => {
        listeners.delete(tell);
      };
    },
  };
}

export const loginFailures = createLoginFailures();
