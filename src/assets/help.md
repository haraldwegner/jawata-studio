# jawata-studio Help

**jawata-studio** runs one JAWATA service per **workspace** (a named group of Java projects) and writes the connection into your AI agents (Antigravity, Claude Code, Codex, GitHub Copilot CLI, Cursor-Grok, VS Code), so they get compiler-accurate understanding of your code.

Every change an agent makes through jawata comes back with an undo handle: ask it to run `refactoring(action=undo, undoChangeId=…)` to put the code back.

Hover any control for what it does.

## Build a workspace

This is the job the studio is for. Five steps, all on the Dashboard:

1. **Create the workspace.** In **Workspaces** (left), click **+ New workspace…**, type a name, press Enter. Click a workspace to make it the one new projects join; it is highlighted.
2. **Add its projects.** Open **Add projects** (left).
   - **From a folder:** type or **Browse** to a Java project's folder, or a folder that holds several. The search starts at once (Enter also starts it) and lists every Maven, Gradle or Eclipse project under it, the folder itself included. Untick what you do not want, then **Import selected**.
   - **A plain source folder** with no Maven, Gradle or Eclipse file is not found by the search. Then **Add this folder as a project** adds it as it is.
   - **From a `.code-workspace` file or an IntelliJ project:** **Browse** to the file (for IntelliJ, the project folder or its `.idea/modules.xml`), **Discover**, then **Import selected**. Each IntelliJ module is offered: one with a Maven or Gradle build as that project, one without when its `.iml` names a source folder that exists.

   ![The Add projects panel with a folder to search](/help/01-add-projects.png)

   ![The projects found, ticked, with Import selected](/help/02-found-projects.png)

3. **Check what landed.** In **Managed Projects** (right), open the workspace's card: each project shows its name and its folder. A project belongs to exactly one workspace, and the studio refuses to register the same folder twice, or a folder inside or above a project of another workspace. Drag a project onto another workspace on the left to move it: the old workspace loses it. An editor window is served by the workspaces whose folders share a folder with the window's folders; a window with no Java project is served by the studio's own engine. Right-click a project to start, stop, rename, move or delete it; right-click a workspace to start, stop, rename or delete it.

   ![A workspace card opened to show its projects](/help/03-workspace-card.png)

4. **Start it.** **Start workspace** on its card (it reads **Stop workspace** while the workspace runs), or **Start all**. The badge turns **RUNNING** once the service has loaded every project; hover it for the detail.

   ![Workspaces running, with Stop workspace on each card and the Agent deploy panel below](/help/04-running-and-agent-deploy.png)

5. **Connect your agents.** In the **Agent deploy** panel under Managed Projects, **Deploy to agents** writes the jawata entries into the agents' config files. Restart or reload an agent to pick them up. **Remove from agents** takes exactly those entries out again.

   ![Deploy to agents: choose the agents, then Deploy to selected](/help/05-deploy-picker.png)

**Deleting.** Every delete asks first and names what it removes; your source files on disk are never deleted. A running or starting workspace cannot be deleted, and neither can one of its projects: stop the workspace first. **Delete all workspaces** is at the bottom of the Workspaces panel.

## Dashboard

Everything above. **Reload all** stops every service and starts it again.

## Memory

The knowledge store behind what your agents recall. The top line says how many entries it holds and how big it is; the table names the store file and the workspaces that share it. **Load** reads your memory files into it, **Back up now** takes a copy, **Clean up** drops aged discarded entries and merges duplicates; **More** holds Reload status, Export, Import, Restore, Curation and Wipe. **Status** says what the last action did. **What the store holds** counts the entries of each kind, the pattern library's cures and how far the cataloguer has got. **Memory sources and store settings** sets which folders Load reads and how many backups are kept.

![Memory: the store, its buttons and what it holds](/help/06-memory.png)

## Reporting

What jawata recorded about itself on this machine: shapes only (tool, error code, counts), never paths or text. The sentence on top says whether anything needs a look, and the line under it counts the failure shapes (kinds of error that repeat): how many are recorded, how many are filed and how many are still to report. A shape is worth reporting when it was seen 3 or more times and is not yet filed. **Details** lists every shape, most repeated first, and what happened when agents asked the memory store for knowledge. Type `/report` in any agent to file one from your own GitHub account.

![Reporting: the sentence, the totals, and Details closed](/help/07-reporting.png)

## Seats

A seat is a narrow role an agent takes when you type its command, such as `/refactor` or `/debug`. The switch beside each takes its command out of your agents. Open a row for when it is meant to be used, which agent program and model a hire of it starts, which of your agents get its command, and **Reset to shipped**.

![Seats: one row opened](/help/08-seats-row.png)

## Workflow

Who hires whom, drawn as an org chart: each seat sits under the seat that hires it, and the seats with nothing under them stand in one column below their parent. The chart opens **Locked**, so there is nothing to fill in. **Unlock** it to change the tree: drag a seat onto another seat and everything under it moves along; click a seat's role (lead, worker or reviewer) to change it; right-click a seat for where its failures go and for **Back to default**. A move the engine would refuse snaps back and says why. **Helpers** beside the principal are not hired: each one's mouseover says what starts it. A seat you moved has a coloured border, and **Back to default** at the top returns every seat to the default tree.

## Comments

The review marks of one Markdown file: comments, suggested additions and suggested removals, written in the critic marks `{>> <<}`, `{++ ++}` and `{-- --}`. **Open…** chooses a `.md` or `.markdown` file; the page then shows the file's text with each mark drawn as a callout, a comment with a speech balloon, an addition as inserted text and a removal as struck-through text, and it says so when the document holds no comments or changes. A comment has **Resolve**, which takes it out of the file. An addition or a removal has **Accept** and **Reject**: accepting an addition keeps its text and accepting a removal deletes it, and rejecting does the opposite. Each button changes only its own mark, writes the file at once and reads it again; an error from reading or writing is shown above the text. The text always comes from the file you chose. The studio's own window passes no Comments screen, so the tab appears only where a host that hosts the page supplies one.

## Settings

**Engine**: whether the engine updates itself (**Update policy**), a link to the studio's releases, and **Test services**, which checks that the engine answers; **Advanced** holds where the engine is downloaded from or a local jar to use instead. A newer engine is looked for when the studio starts and after you stop or reload (at most every ten minutes); it is started once on its own and compared with the tool list this studio expects before it replaces the engine you use. If it differs, the old engine stays and Settings says how it differs; a new engine takes effect at the next start. **Agents**: which agents Deploy writes to, with each one's config file shown in the table (under **Advanced**: merge mode and a backup before each write). Cursor-Grok and Antigravity receive jawata's tools but not its guard, and neither can be kept from writing files, so the Seats page warns for a seat that must not change code. **This machine**: the data folder, tray, autostart, per-workspace memory limits, and cleanup.

![Settings, Engine: update policy and the updates link](/help/09-settings-engine.png)

![Settings, Agents: which agents Deploy writes to and each one's config file](/help/10-settings-agents.png)

![Settings, This machine: data folder, tray, autostart and the memory limit of each workspace](/help/11-settings-machine.png)

## The tray and updates

Install or update on Linux with `curl -fsSL https://jawata.org/install.sh | bash`; the other platforms are in the [README](https://github.com/haraldwegner/jawata-studio#installation). A newer studio is announced on the Releases page, linked from Settings → Engine. The tray needs a StatusNotifierItem host on Linux; vanilla GNOME needs `gnome-shell-extension-appindicator` once. The tray menu opens with Open dashboard, then the studio and engine versions, then your workspaces with the health of your services in their line.

![The tray menu](/help/12-tray.png)

## If something fails

Settings → This machine shows where the settings and logs are. **Remove from agents** and **Deploy to agents** again rewrite the entries. Keep **backup before MCP config write** on until you trust your layout.
