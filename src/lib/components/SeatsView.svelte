<script lang="ts">
  // Sprint 28g (D19 / D20): the seats view — what a PERSON decides with, and nothing else.
  //
  // Harald, 2026-10-12, on the 4.4.0 view: *"it means that a human can look at it and take
  // decisions, change config"* · *"What could be interesting from human perspective in tools and
  // gates? This is not at users discretion at all."* · *"The explanations are to short, we have
  // an on/off switch so he must know"* · *"The brain is necessary and we can show already here,
  // because we want to select once we have ACP"* · *"The seats' name is not architect but
  // "/refactor" and this info is mandatory architect (/refactor)"* · *"We need the mouseovers."*
  //
  // So each seat shows: its name WITH how it is called · what it does, long enough to decide on
  // the switch · when it is used · its brain · the switch, and Reset when there is something to
  // reset. Every one of them has a mouseover saying what it means or what changing it does.
  // Tools, gates and the schedule are not shown: no person acts on them, and no schedule runs.
  //
  // On is offered only where it does something (a seat with a command). There is no choice of which agents get a seat's command: every agent
  // that can carry one gets it (his ruling 2026-11-24, 28h z59: *"I don't want the fucking checkboxes"*). A change is written and the seat
  // part of a deploy runs at once, so a toggle never waits on a second button somewhere else (C11-4: only the seat commands, not every
  // client's MCP configuration).
  import { createEventDispatcher, onMount } from "svelte";
  import { adapterNotice } from "../adapterNotice";
  import { canConnect, selectedValue, settleBrainChoice } from "../seatBrainChoice";
  import { commandHint, commandShown, nameHint, needsLogin, notPassedText, seatGroups, seatWarnings, testedText, toolEntries } from "../seatLayout";
  import { brainCheckError } from "../seatErrors";
  import { loginFailures, type LoginFailure } from "../loginFailures";
  import {
    brainConnect,
    brainProbe,
    brainsStatus,
    conversationModels,
    seatChange,
    seatConfigApply,
    seatConfigSave,
    seatsView,
    type BrainStatus,
    type ProbeResult,
    type SeatChange,
    type SeatRow,
    type SeatsView,
  } from "../api/tauri";

  export let disabled = false;

  const dispatch = createEventDispatcher<{ changed: void }>();

  let view: SeatsView | null = null;
  /** What every agent program on this machine says about itself — asked of the programs, never a
   * list kept here. */
  let brains: BrainStatus[] = [];
  let brainsChecking = false;
  /** Per seat: the test run in progress (true) or the last one's result. */
  let testing: Record<string, boolean> = {};
  let lastTest: Record<string, ProbeResult> = {};
  let loadError = "";
  let actionError = "";
  let busy = false;
  /** D56 (f): per conversation brain, the model names its own session offers, asked once per page; the default
   * model of main and btw is chosen from these, because they are the names the engine accepts. */
  let sessionModels: Record<string, string[]> = {};
  async function load() {
    try {
      view = await seatsView();
      void checkBrains(view);
      void readSessionModels(view);
      loadError = "";
    } catch (error) {
      loadError = String(error);
    }
  }

  /** Asks every agent program on this machine whether it is installed and logged in. Runs after
   * the list is shown, so a slow program never holds the page. */
  async function checkBrains(current: SeatsView) {
    brainsChecking = true;
    try {
      brains = await brainsStatus([]);
    } catch (error) {
      actionError = brainCheckError(String(error), current.errors);
    } finally {
      brainsChecking = false;
    }
  }

  /** Brains whose own login the person started from here; the note beside the choice then says what to do next. */
  let connecting: Record<string, boolean> = {};

  /** Starts the brain's own login: the program opens the browser, the person signs in and gives its permission there. The studio
   * cannot do that step and does not see its result, so "Check again" asks the program whether it is logged in now. */
  async function connect(brain: BrainStatus) {
    actionError = "";
    failedLogins = failedLogins.filter((f) => f.brain !== brain.id);
    try {
      await brainConnect(brain.id);
      connecting = { ...connecting, [brain.id]: true };
    } catch (error) {
      actionError = `${brain.label}: ${String(error)}`;
    }
  }

  /** A login started from here that ended in failure is said on the page, and the Connect button comes back. */
  let failedLogins: LoginFailure[] = [];

  onMount(() => {
    const show = () => {
      const taken = loginFailures.take();
      for (const failure of taken) connecting = { ...connecting, [failure.brain]: false };
      failedLogins = [...failedLogins.filter((f) => !taken.some((t) => t.brain === f.brain)), ...taken];
    };
    show();
    return loginFailures.onFailure(show);
  });

  async function checkAgain(brain: BrainStatus) {
    connecting = { ...connecting, [brain.id]: false };
    await checkBrains(view as SeatsView);
  }

  async function readSessionModels(current: SeatsView) {
    for (const brain of current.acpBrains ?? []) {
      if (sessionModels[brain]) continue;
      try {
        // The engine leaves out the brain's own default (Cursor's Auto, Claude's Default); the first entry offers it.
        sessionModels = { ...sessionModels, [brain]: await conversationModels(brain) };
      } catch {
        // A brain whose session could not be opened offers its default only; the row says nothing more.
      }
    }
  }

  /** What a role's own control was answered with, shown in its row: the top of the page is out of view for a lower role. */
  let rowError: Record<string, string> = {};

  /** Applies one change; answers the engine's sentence when it refused or failed, and "" when the change was saved. */
  async function apply(seat: SeatRow, change: SeatChange): Promise<string> {
    if (busy) return "another change of this page is still being saved";
    busy = true;
    actionError = "";
    said = "";
    rowError = { ...rowError, [seat.name]: "" };
    try {
      view = await seatChange(seat.name, change);
      dispatch("changed");
      return "";
    } catch (error) {
      rowError = { ...rowError, [seat.name]: String(error) };
      return String(error);
    } finally {
      busy = false;
    }
  }

  /** 28h-bugfixes D1: moves a role between its own text and this release's text. */
  async function applyRoleText(seat: string, change: SeatChange) {
    if (busy) return;
    busy = true;
    actionError = "";
    try {
      view = await seatChange(seat, change);
      dispatch("changed");
    } catch (error) {
      actionError = String(error);
    } finally {
      busy = false;
    }
  }

  /** Selects the filled-in name, so that typing replaces it. */
  const selectName = (input: HTMLInputElement) => {
    input.focus();
    input.select();
  };

  /** The name being typed after "Save as…", or null while nothing is being saved. */
  let newName: string | null = null;
  let said = "";

  /** Stores the picked configuration's choices; the next hire reads them. */
  async function pickConfiguration(name: string, select?: HTMLSelectElement) {
    if (busy || !name) return;
    busy = true;
    actionError = "";
    said = "";
    try {
      view = await seatConfigApply(name);
      said = `The next hire uses “${name}”.`;
      dispatch("changed");
    } catch (error) {
      actionError = String(error);
      await load();
      if (select) select.value = view?.current ?? "";
    } finally {
      busy = false;
    }
  }

  async function saveConfiguration() {
    const name = (newName ?? "").trim();
    if (busy) return;
    if (!name) {
      said = "Give it a name first.";
      return;
    }
    busy = true;
    actionError = "";
    try {
      view = await seatConfigSave(name);
      said = `Saved “${name}”.`;
      newName = null;
    } catch (error) {
      actionError = String(error);
    } finally {
      busy = false;
    }
  }

  /** One dropdown entry: a brain a hire can start and is installed here, with one of the models it
   * names for itself, or its own default. The value is `brain|model` (empty model = default). */
  interface BrainOption {
    value: string;
    label: string;
  }

  /** The two seats a person talks to directly; each runs on a brain the engine can start for a conversation. */
  const CONVERSATION = ["main", "btw"];
  const isConversation = (seat: SeatRow) => CONVERSATION.includes(seat.name);

  /** The model names the Brain list holds for a seat's saved brain; `_models` is passed so a select is drawn again when the names arrive. */
  function modelsOf(seat: SeatRow, _models: Record<string, string[]> = sessionModels): string[] | undefined {
    if (isConversation(seat) || view?.acpBrains.includes(seat.brain)) return sessionModels[seat.brain];
    return brains.find((b) => b.id === seat.brain)?.models ?? undefined;
  }

  // `_models` is passed so the list is drawn again when a brain's model names arrive.
  function brainOptions(seat: SeatRow, _models: Record<string, string[]> = sessionModels): BrainOption[] {
    const options: BrainOption[] = [];
    if (!seat.brain) options.push({ value: "|", label: "not set" });
    if (isConversation(seat)) {
      for (const b of brains.filter((x) => view?.acpBrains.includes(x.id))) {
        options.push({ value: `${b.id}|`, label: `${b.label} — its default model` });
        for (const m of sessionModels[b.id] ?? []) options.push({ value: `${b.id}|${m}`, label: `${b.label} — ${m}` });
      }
      // The select picks the listed model the saved one stands for (selectedValue); a line saying the choice is not available is added only
      // when this machine offers nothing of the brain at all (his words, 2026-11-17).
      if (!options.some((o) => o.value.startsWith(`${seat.brain}|`))) {
        options.unshift({
          value: `${seat.brain}|${seat.model ?? ""}`,
          label: `${brainLabel(seat.brain)} — ${seat.model ?? "its default model"} (not available on this machine)`,
        });
      }
      return options;
    }
    for (const b of brains.filter((x) => x.hirable && x.installed)) {
      options.push({
        value: `${b.id}|`,
        label: `${b.label} — ${b.takesModel ? "its default model" : "chooses its own model"}`,
      });
      if (b.takesModel) {
        // 28h D57 (c): a brain the chat also runs on is offered the engine's one catalogue, what its own session offers, so every seat
        // is offered the list main is; only a brain with no session of its own falls back to the models its check read.
        const models = view?.acpBrains.includes(b.id) ? sessionModels[b.id] : b.models;
        for (const m of models ?? []) options.push({ value: `${b.id}|${m}`, label: `${b.label} — ${m}` });
      }
    }
    // The select picks the listed model the saved one stands for (selectedValue). The saved brain is shown with a note only when this machine
    // offers nothing of it at all, because it is not installed or cannot be hired.
    if (!options.some((o) => o.value.startsWith(`${seat.brain}|`))) {
      const b = brains.find((x) => x.id === seat.brain);
      options.unshift({
        value: `${seat.brain}|${seat.model ?? ""}`,
        label: `${b?.label ?? seat.brain} — ${seat.model ?? "its default model"} (not available on this machine)`,
      });
    }
    return options;
  }

  /** Test first, save only if the brain answered: a choice that cannot run is never stored. */
  async function chooseBrain(seat: SeatRow, select: HTMLSelectElement) {
    // what the box showed: the listed model the saved name stands for, not the saved name itself, which the list may not hold
    const saved = selectedValue(seat.brain, seat.model, modelsOf(seat, sessionModels));
    const [brain, model] = select.value.split("|");
    said = "";
    rowError = { ...rowError, [seat.name]: "" };
    testing = { ...testing, [seat.name]: true };
    try {
      // A conversation brain's model names are its session's, not its command line's, so its test run uses its default model;
      // the engine moves the session to the chosen model, and stays on the default if the account lacks it.
      const outcome = await settleBrainChoice({
        saved,
        chosen: select.value,
        test: () => brainProbe(brain, isConversation(seat) ? null : model || null),
        save: () => apply(seat, { setting: "brain", brain, model: model || null }),
      });
      if (outcome.tested) lastTest = { ...lastTest, [seat.name]: outcome.tested };
      rowError = { ...rowError, [seat.name]: outcome.error };
      select.value = outcome.selected; // a choice that did not answer, or that the engine refused, is not shown as made
    } finally {
      testing = { ...testing, [seat.name]: false };
    }
  }

  function brainLabel(id: string): string {
    return brains.find((b) => b.id === id)?.label ?? id;
  }

  const BRAIN_HINT = "Typed as a command, a seat runs on your own agent; this is the brain a HIRE of it starts: the agent program and the model, logged in with your account on this machine. Choosing one first runs a one-word test through it (Claude Code: under a cent, measured) and is saved only if it answers. The list is read from the programs installed here.";
  const CONVERSATION_BRAIN_HINT = "The brain and model a new conversation with this seat starts on. The models listed are the ones that brain's own session offers; the chat can change the model of a running conversation. Choosing one first runs a one-word test through the brain and is saved only if it answers.";
  const RESET_HINT = "Puts this role back to what this studio ships: its command switched on, the default compaction size, its place in the workflow, and no agent or model, so pick one before the next hire. Your changed file is kept beside it as a backup.";
  const SIZES = [["256k", "256k"], ["512k", "512k"], ["768k", "768k"], ["none", "no limit"]];
  const SIZE_HINT = "At this size a hired agent finishes its step and reports, and its lead hires a fresh one for what is left. No limit: the agent compacts itself.";
  const CONVERSATION_SIZE_HINT = "At this size the conversation compacts: its agent sums up what was said so far and goes on from that summary, because long contexts cost more and work worse. No limit: it compacts where its agent program does by itself. A model whose window is smaller than the size compacts at its window. Takes effect at the next new conversation.";
  const PICK_HINT = "Picking a configuration replaces what the roles below show. The next hire uses it. Running hires are not changed.";
  const ROLE_TEXTS_HINT = "A role normally runs on the text this studio release ships, and every deploy writes it new. A role listed here runs on your own text instead.";
  const OWN_TEXT_HINT = "This role runs on your own text, not on this release's. The engine reads it first; the deploy never changes it.";
  const MISSING_TOOLS_HINT = "Tools this release's text of the role lists that your own text does not. A hire of this role is refused these tools until you take the release's text or add them to your own.";
  const TAKE_RELEASE_HINT = "The role runs on this release's text again, and every later release's. Your own text is kept as a copy in the seats folder's backups folder.";
  const SAVE_HINT = "Stores every role's model and compaction size, as shown, under a name. An existing name is overwritten.";
  onMount(() => {
    void load();
    // A choice made in the chat or in Agent Control is the same entry. The page reads it again without being asked.
    const timer = setInterval(() => { void refreshChoices(); }, 1000);
    return () => clearInterval(timer);
  });

  async function refreshChoices() {
    try {
      const next = await seatsView();
      view = view ? { ...view, ...next, acpBrains: view.acpBrains, missingAdapters: view.missingAdapters } : next;
    } catch {
      // The last reading stays. The next pass says why, if the page is opened again.
    }
  }

  $: groups = view ? seatGroups(view.seats) : [];
</script>

<!-- The app's own view skeleton, copied from the Memory and Reporting views rather than styled
     here: `runtime-settings-root` is the class that makes the middle of the page SCROLL (the
     shell row is fixed-height), and its absence left every seat below the first screen
     unreachable in 4.4.0. Each seat is a `settings-section` panel in the shared two-column
     `settings-grid`; seats are of similar height, so the pairs line up. -->
<section class="panel stack runtime-settings-root seats-root">
  <h2>Seats</h2>
  {#if loadError}
    <p class="project-error">{loadError}</p>
  {/if}
  {#each failedLogins as failure (failure.brain)}
    <p class="project-error">{brains.find((b) => b.id === failure.brain)?.label ?? failure.brain}: its login failed. {failure.why}</p>
  {/each}
  {#if actionError}
    <p class="project-error">{actionError}</p>
  {/if}
  {#if view && view.errors.length > 0}
    {#each view.errors as error}
      <p class="project-error">{error}</p>
    {/each}
  {/if}
  {#if view && view.nothingDeployed}
    <p class="hint">Nothing is deployed yet: the roles appear here after you press "Deploy to agents".</p>
  {/if}

  {#if view}
    <div class="seat-config">
      <label title={PICK_HINT}>
        <span>Configuration</span>
        <select
          value={view.current ?? ""}
          disabled={disabled || busy || view.configurations.length === 0}
          on:change={(e) => pickConfiguration(e.currentTarget.value, e.currentTarget)}
        >
          {#if !view.current}
            <option value="">{view.configurations.length === 0 ? "none saved" : "pick one"}</option>
          {/if}
          {#each view.configurations as name}
            <option value={name}>{name}{name === view.current && view.changed ? "  (changed, not saved)" : ""}</option>
          {/each}
        </select>
      </label>
      {#if newName === null}
        <button type="button" disabled={disabled || busy} title={SAVE_HINT} on:click={() => { newName = view?.current ?? ""; said = ""; }}>Save as…</button>
      {:else}
        <input
          class="seat-config-name"
          bind:value={newName}
          use:selectName
          aria-label="Name for this configuration"
          placeholder="Name"
          title="The name to save under. Enter saves, Escape cancels."
          on:input={() => (said = "")}
          on:keydown={(e) => { if (e.key === "Enter") void saveConfiguration(); if (e.key === "Escape") newName = null; }}
        />
        <button type="button" disabled={disabled || busy} title={SAVE_HINT} on:click={saveConfiguration}>Save</button>
        <button type="button" title="Closes this without saving." on:click={() => { newName = null; said = ""; }}>Cancel</button>
      {/if}
      <span class="muted">{said}</span>
    </div>
    {#if view.ownTexts.length > 0}
      <section class="seat-group role-texts">
        <h3 title={ROLE_TEXTS_HINT}>Role texts that are not this release's</h3>
        {#each view.ownTexts as own (own.seat)}
          <div class="role-text">
            <span class="seat-name" title={OWN_TEXT_HINT}>{own.seat}</span>
            <span title={OWN_TEXT_HINT}>runs on your own text of {own.date || "an unknown day"}</span>
            {#if own.missingTools.length > 0}
              <span class="project-error" title={MISSING_TOOLS_HINT}>lacks {own.missingTools.join(", ")}</span>
            {/if}
            <button type="button" disabled={disabled || busy} title={TAKE_RELEASE_HINT} on:click={() => applyRoleText(own.seat, { setting: "takeRelease" })}>Take the release's text</button>
          </div>
        {/each}
      </section>
    {/if}
    {#each groups as group (group.title)}
      <section class="seat-group">
        <h3 title={group.hint}>{group.title}</h3>
        {#each group.seats as seat (seat.name)}
          {@const status = brains.find((b) => b.id === seat.brain)}
          {@const shown = commandShown(seat)}
          {@const warnings = seatWarnings(status, seat.editsFiles, seat.limit, isConversation(seat))}
          <details class="fold seat-row" class:seat-off={!seat.enabled}>
            <summary>
              <span class="seat-head">
                <span class="seat-name" title={nameHint(seat)}>{seat.name}</span>
                {#if shown && shown.isSwitch}
                  <!-- The command is its own switch (28h D58 (g)): the click changes it and does not open the row. -->
                  <button
                    type="button"
                    class="seat-command"
                    class:off={!seat.enabled}
                    aria-pressed={seat.enabled}
                    disabled={disabled || busy}
                    title={commandHint(seat)}
                    on:click|preventDefault|stopPropagation={() => apply(seat, { setting: "enabled", value: !seat.enabled })}
                  >{shown.text}</button>
                {:else if shown}
                  <!-- A command the seat cannot be switched by (not deployable) is shown as plain text: no button, no click. -->
                  <span class="seat-command-text">{shown.text}</span>
                {/if}
                {#if status && status.installed && status.login === "notLoggedIn"}
                  <span class="project-error" title="This seat's brain is not connected, so a hire or a chat on it will not start. Open the seat and press Connect.">not connected</span>
                {/if}
              </span>
              <span class="seat-text muted">{seat.about || seat.purpose}</span>
            </summary>

            <div class="seat-body">
                <p class="seat-purpose">{seat.purpose}</p>
                <dl class="seat-facts">
                  <dt>Tools</dt>
                  <dd>
                    {#if seat.tools.length === 0}
                      <span class="muted">none</span>
                    {:else}
                      {#each toolEntries(seat.tools) as tool}
                        <span
                          class="seat-tool"
                          class:seat-tool-category={tool.category}
                          title={tool.category ? "A category: a named list of tools, expanded by the engine" : undefined}>{tool.name}</span>
                      {/each}
                    {/if}
                  </dd>
                </dl>
                <div class="seat-controls">
                  {#if brains.length === 0}
                    <span class="seat-model muted">
                      Model {brainsChecking ? "— checking which agent programs this machine has…" : (seat.brain ? brainLabel(seat.brain) : view.errors.length > 0 ? "— not known: the engine is not answering" : "— no model set")}
                    </span>
                  {:else}
                  <label class="seat-model" title={isConversation(seat) ? CONVERSATION_BRAIN_HINT : BRAIN_HINT}>
                    <span>Model</span>
                    <select
                      class="seat-brain"
                      value={selectedValue(seat.brain, seat.model, modelsOf(seat, sessionModels))}
                      disabled={disabled || busy || testing[seat.name]}
                      on:change={(e) => chooseBrain(seat, e.currentTarget)}
                    >
                      {#each brainOptions(seat, sessionModels) as option (option.value)}
                        <option value={option.value}>{option.label}</option>
                      {/each}
                    </select>
                  </label>
                  {/if}
                  {#if seat.limit !== null}
                    <label class="seat-size" title={isConversation(seat) ? CONVERSATION_SIZE_HINT : SIZE_HINT}>
                      <span>Compaction size</span>
                      <select
                        value={seat.limit}
                        disabled={disabled || busy}
                        on:change={(e) => apply(seat, { setting: "limit", value: e.currentTarget.value })}
                      >
                        {#each SIZES as [value, label]}
                          <option {value}>{label}</option>
                        {/each}
                      </select>
                    </label>
                  {/if}
                  <button
                    type="button"
                    disabled={disabled || busy || !seat.customised}
                    on:click={() => apply(seat, { setting: "reset" })}
                    title={RESET_HINT}
                  >
                    Reset to default
                  </button>
                </div>
                {#if warnings.length > 0}
                  <p class="seat-warn" title={warnings.join(" ")}>⚠ {warnings.join(" ")}</p>
                {/if}
                {#if rowError[seat.name]}
                  <span class="project-error seat-note">{rowError[seat.name]}</span>
                {/if}
                {#if testing[seat.name]}
                  <span class="seat-note">Testing — one word through the brain…</span>
                {:else if lastTest[seat.name]}
                  {@const t = lastTest[seat.name]}
                  {#if t.ok}
                    <span class="seat-note">{testedText(t)}</span>
                  {:else}
                    <span class="project-error seat-note">{notPassedText(t, brainLabel(t.brain))}</span>
                    <span class="seat-note">
                      {#if needsLogin(brains.find((b) => b.id === t.brain))}To log in, run <code>{t.loginCommand}</code> in a terminal, then choose it again.{/if}
                      The previous choice is kept.
                    </span>
                  {/if}
                {/if}
                {#if !testing[seat.name] && status && canConnect(status)}
                  {#if status.login === "notLoggedIn"}
                    <span class="project-error seat-note">{status.label} is not connected{status.reason ? `: ${status.reason}` : ""}</span>
                  {:else}
                    <span class="seat-note muted">{status.label} cannot say whether it is connected.</span>
                  {/if}
                  {#if connecting[status.id]}
                    <span class="seat-note">
                      The login of {status.label} was started: finish it in your browser, then
                      <button class="seat-connect" on:click={() => checkAgain(status)} title="Asks {status.label} whether it is logged in now.">Check again</button>
                    </span>
                  {:else}
                    <span class="seat-note">
                      <button
                        class="seat-connect"
                        disabled={disabled}
                        on:click={() => connect(status)}
                        title="Starts {status.label}'s own login ({status.loginCommand}). Your browser opens: sign in and give it permission there. Until then a seat set to {status.label} cannot be hired."
                      >Connect {status.label}</button>
                    </span>
                  {/if}
                {:else if status && !status.installed}
                  <span class="project-error seat-note">{status.reason}</span>
                {/if}
                {#if isConversation(seat)}
                  {#each view.missingAdapters ?? [] as missing (missing.brain)}
                    {@const notice = adapterNotice(brainLabel(missing.brain), missing)}
                    <span class="seat-note" title="The chat talks to a brain through its agent adapter. The studio downloads no agent program: you run the command, then open this tab again.">
                      {notice.before} <code>{notice.command}</code> {notice.after}
                    </span>
                  {/each}
                {/if}
            </div>
          </details>
        {/each}
      </section>
    {/each}
  {:else if !loadError}
    <p class="muted">Loading seats...</p>
  {/if}
</section>

<style>
  .role-text {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.5rem;
    margin: 0.25rem 0;
  }
  .seat-group {
    display: grid;
    gap: 0.5rem;
  }
  .seat-group h3 {
    margin: 0.6rem 0 0;
    color: var(--text-soft);
  }
  /* 28h D58 (g): the left column holds only the role's name and its command; the description, the controls and the warning share the
     right column. S19-44: the fold sign and the name sit level with the first line of the description. */
  .seat-row > summary {
    flex-wrap: wrap;
    row-gap: 0.2rem;
    align-items: flex-start;
  }
  .seat-head {
    flex: 0 0 19rem;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem 0.5rem;
  }
  .seat-name {
    font-weight: 600;
  }
  .seat-command {
    border-radius: 999px;
    border-color: rgba(var(--accent-rgb), 0.45);
    background: transparent;
    color: var(--accent-soft);
    font-weight: 500;
    padding: 0 0.6rem;
  }
  .seat-command.off {
    border-color: var(--line);
    color: var(--muted);
    text-decoration: line-through;
  }
  .seat-command-text {
    color: var(--muted);
    cursor: default;
    padding: 0 0.6rem;
  }
  .seat-text {
    flex: 1 1 22rem;
    font-weight: 400;
  }
  .seat-off .seat-name,
  .seat-off .seat-text {
    opacity: 0.6;
  }
  /* The controls fill the width under the description and start at its left edge: the row's own padding and fold sign, the name
     column and the gap after it. Measured in the rendered page: the description starts 21.45rem in. */
  .seat-body {
    margin: 0.5rem 0.9rem 0.7rem 21.45rem;
    display: grid;
    gap: 0.4rem;
  }
  .seat-facts {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.2rem 0.8rem;
    margin: 0;
  }
  .seat-facts dd {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
  }
  .seat-tool {
    font-family: monospace;
    font-size: 0.9em;
  }
  .seat-tool-category {
    color: var(--accent-soft);
  }
  .seat-controls {
    display: flex;
    gap: 0.9rem;
    align-items: center;
  }
  .seat-model {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    gap: 0.5rem;
    align-items: center;
    color: var(--muted);
  }
  .seat-brain {
    flex: 1;
    min-width: 0;
  }
  .seat-size {
    flex: 0 0 auto;
    white-space: nowrap;
    display: flex;
    gap: 0.5rem;
    align-items: center;
    color: var(--muted);
  }
  .seat-config {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
  }
  .seat-config input.seat-config-name {
    width: 16rem;
  }
  .seat-config label {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 600;
  }
  .seat-controls button {
    flex: 0 0 auto;
  }
  .seat-warn {
    margin: 0;
    color: var(--warn);
    font-size: 0.9rem;
  }
  .seat-note {
    display: block;
  }
  @media (max-width: 900px) {
    .seat-head {
      flex-basis: 100%;
    }
    .seat-body {
      margin-left: 0;
    }
    .seat-controls {
      flex-wrap: wrap;
    }
  }
</style>
