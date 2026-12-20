/**
 * Which buttons a page state holds (B4): while a start runs, Deploy, Remove, Stop and Stop all stay usable; the other buttons are held.
 */

export interface HoldState {
  isBusy: boolean;
  startBusy: boolean;
  deployBusy: boolean;
}

export interface Holds {
  start: boolean;
  startAll: boolean;
  reloadAll: boolean;
  stop: boolean;
  stopAll: boolean;
  deploy: boolean;
  remove: boolean;
  other: boolean;
}

export function heldButtons(state: HoldState): Holds {
  const starting = state.isBusy || state.startBusy;
  const deploying = state.isBusy || state.deployBusy;
  return {
    start: starting,
    startAll: starting,
    reloadAll: starting,
    stop: state.isBusy,
    stopAll: state.isBusy,
    deploy: deploying,
    remove: deploying,
    other: starting,
  };
}
