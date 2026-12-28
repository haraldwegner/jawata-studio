// Sprint 28l S7r step 6: the studio's own page of its 16 screens, for a host that shows them in a webview (the jawata
// chat's Screens view in VS Code and jawata-ide). It is built by scripts/build-webview-page.sh into one script and one
// style sheet; the host ships those files, never the Svelte source.
//
// The page imports no adapter. The host puts what it gives the screens on the page before this script runs, as
// `window.jawataScreensHost`; the page reads it once, gives the port to the screens and mounts them in `#root`.
import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import StartupProblemView from "./lib/components/StartupProblem.svelte";
import { setHost, type Host } from "./lib/api/port";

/** What a webview host puts on the page before the page script runs. */
export interface ScreensPageHost {
  /** The port, the event subscription and the folder picker, as `setHost` takes them. */
  host: Host;
  /** The tabs the host draws itself, by tab name; the others keep their Svelte copy. */
  hostScreens?: Record<string, (node: HTMLElement) => void | { destroy?: () => void }>;
  /** The heading and window title the host names. */
  title?: string;
  /** Whether the line naming the studio version and the runtime is shown. */
  showStudioLine?: boolean;
  /** The startup problem the host was told; a text mounts the problem screen instead of the App. */
  problem?: string | null;
}

declare global {
  interface Window {
    jawataScreensHost?: ScreensPageHost;
  }
}

const given = window.jawataScreensHost;
const target = document.getElementById("root");
if (!given) throw new Error("the screens page found no window.jawataScreensHost: the host puts it on the page before the page script");
if (!target) throw new Error("the screens page has no #root element");

setHost(given.host);
if (given.problem) {
  mount(StartupProblemView, { target, props: { problem: given.problem } });
} else {
  const props: Record<string, unknown> = {};
  if (given.hostScreens) props.hostScreens = given.hostScreens;
  if (given.title !== undefined) props.title = given.title;
  if (given.showStudioLine !== undefined) props.showStudioLine = given.showStudioLine;
  mount(App, { target, props });
}
