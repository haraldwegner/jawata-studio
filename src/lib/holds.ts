/**
 * Which buttons a page state holds (B4, C1.1-4 F3). While a start runs, Start, Start all and Reload all are held, and so are the list edits
 * (Delete, Move and Rename of a workspace or a project, because a start walks that list). Stop, Stop all, Deploy and Remove stay usable.
 * Everything else (Add project, the settings, the field view, Seats, Workflow) stays usable while a start runs.
 */

export interface HoldState {
  isBusy: boolean;
  startBusy: boolean;
  /** The backend's fact that a start runs (from the status poll), so a start the tray or the launch restore began holds the same buttons. */
  startRunning?: boolean;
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
  listEdit: boolean;
  other: boolean;
}

export function heldButtons(state: HoldState): Holds {
  const starting = state.isBusy || state.startBusy || state.startRunning === true;
  const deploying = state.isBusy || state.deployBusy;
  return {
    start: starting,
    startAll: starting,
    reloadAll: starting,
    stop: state.isBusy,
    stopAll: state.isBusy,
    deploy: deploying,
    remove: deploying,
    listEdit: starting,
    other: state.isBusy,
  };
}
