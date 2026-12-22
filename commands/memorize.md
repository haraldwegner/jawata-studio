---
name: memorize
kind: command
purpose: Extract what this session actually learned, review it cold, and record it to the store — which stamps the review and writes the story file when a reader accepts it
---
Bare `/memorize`: find what this session learned that is durable and reusable, ROUTE it, and report. `/memorize <something>`: take exactly that as the candidate and start at step 1.

**EXPECT ZERO.** A session of a million tokens commonly yields nothing storable, and *no candidates* is the right answer far more often than it has been given. The store reached ~2,500 entries; routed against these criteria about fifty survive. Whatever this command was doing, it stored roughly fifty times too much. Never produce an entry because producing one feels like working.

A candidate is **durable** (still true next month), **reusable** (someone not in this session could hit it), and **not already known** — recall it first; if the store or a standing rule already has it, it is not a candidate.

## STEP 1 — the story list, and this is the cheap gate

Before writing anything, print ONE LINE per candidate saying what STORY it is:

    1. the amend quantity is the total, not the remainder — from the rejected order
    2. a superseded note does not know it was superseded
    — nothing else worth storing from this session

Then let him look. The expensive correction is the one that arrives after a full entry exists and turns out to be about the wrong thing: in one review session twenty of those landed, and almost every one was visible in a single line. Silence means proceed — this is a chance to redirect, not an approval loop.

## STEP 2 — route it. The store is NOT the default

Ask **when must this fire?** and take the cheapest rung that still fires:

- **hook** — decidable from the artifact, enforceable with no judgement. Propose the diff.
- **seat check** — fires at a known point (a design review, a spec audit, a checkpoint). Propose the wording, naming the FAILURE SHAPE to refuse rather than the outcome to want.
- **standing rule** — must hold always and cannot be mechanised. SCARCE: every rule is read on every task forever. Justify the cost or drop a rung.
- **store** — someone would ask for it, OR it is knowledge applied by judgement that nothing can enforce.

**That last clause matters.** Most knowledge cannot be enforced and that is not a defect in it. You cannot hook *use this pattern*; a reader searches for applicable ones and which to take, or none, is an architecture decision. The store is that knowledge's home, not its consolation prize.

A non-store destination produces a PROPOSAL with a diff and waits. Never a silent edit. Name the file.

## STEP 3 — write it, against `docs/story-template.md`

The rules that carry the most weight, so you do not have to open the file for an ordinary entry:

- **Tell it as a case is argued — the Minto triad: Situation → Complication → Solution, and whether it worked.** Each part has a FIELD, so it is queryable rather than buried: `situation:` (the setting and task), `cause:` (the COMPLICATION — the diagnosis the solution addresses; `complication:` is the same key), the claim + cure (the solution), `verdict:` (worked / failed_avoid / unproven). The cause is NOT the symptom: a symptom is the observable (a fast heartbeat), the cause is the problem behind it (running / a heart attack / a virus) — one symptom, many causes, and the solution binds to the cause. A story whose cause is missing cannot tell a reader whether it transfers to THEIR problem, and the review seat will list it as repair work.
- **Quote the claim from the source; do not restate it.** Every factual error in a fold came from paraphrase. Paraphrasing is confined to the situation.
- **Widen the claim until a reader can no longer answer *is that me?* by inspection, then step back.** *On Alpaca, read the status with a REST GET* is evaluable. *Where acknowledgements go over a websocket with no delivery guarantee, read the status with a GET* is wider and still evaluable — the right rung. *Confirm state before acting* is a tautology that matches everything and helps nobody.
- **Say the situation out loud.** Dictate it before typing it. If nobody would say the sentence, it is assembly.
- **Keep the domain's own nouns and its real word.** Point at each noun and name the thing it replaced. *Cleanup pass, in-flight job, the map* were orders, a broker and our record of them.
- **Keep the incident's numbers OUT of the situation.** 0.28 and forty minutes are evidence for the body.
- **A principle owes a boundary that NAMES a neighbour and does not TEACH it.** If a reader would act on the paragraph, it is a second entry at a different scope.
- **The why is a claim too.** It carries its provenance — the source, a document you can name, a measurement you ran, or the literal word *unsourced*. There is no fifth option, and a humbler invented why is still invented. Abstention means writing no why at all.
- One CLAIM = one entry. A note carrying several claims at several scopes becomes several entries.

## STEP 4 — review it

Call `experience(kind=review, type=…, summary=…, situation=…, verdict=…, details=…, symptoms=[…])`.

It returns what the deterministic gate says and a `prompt`. **Hand that prompt to an agent with NO session context and nothing else** — no background, no explanation, not your reasoning. Read its `VERDICT:` line.

The reader CANNOT check a fact. An entry can be fluent, correctly scoped and false, and it will pass; that is what the provenance rule bounds, not this step.

## STEP 5 — compare, and only one branch reaches him

| you | the reader | what happens |
|---|---|---|
| keep | keep | record it. One line reported. |
| drop | drop | drop it. One line reported. |
| keep | drop | **ASK HIM** — the one-line story, both verdicts, one question |
| drop | keep | **ASK HIM** — same |

Two agents agreeing is the common case and costs him nothing. A disagreement is exactly where a human should look, which is why this gate is conditional and therefore affordable.

## STEP 6 — RECORD IT. The store is the store, and it writes the file itself

**Record to the store. Do not write a markdown file by hand.** This instruction is the REVERSE of what stood here until Sprint 28f, and the reversal is the point: the store used to be rebuilt from a file substrate, so a direct record wrote a row nothing could ever put back, and every agent was told to author a file instead. The store now takes a backup before every destructive verb and writes durably, so the database is the truth and the folder is its export.

1. `experience(kind=record, type=…, summary=…, situation=…, verdict=…, details=…, symptoms=[…])`. It lands as a **candidate** — stored, findable, and vouching for nothing yet.
2. When the cold reader in STEP 4 PASSED it, accept it: `experience(kind=promote, id=<the id>, status=accepted)`. That transition is what moves the row into the lane that vouches for answers.
3. **The store writes the story file at that moment**, if a stories folder is configured, and stamps the row with the date the review happened. You never write that stamp, and that is deliberate — it is the one field `wipe_and_import`'s gate trusts, and a field a gate trusts must not be written by the thing it gates. Nothing you can do at step 6 can forge it.

**`experience(kind=load, path=…, recursive=true)` is for bringing files IN, never for saving.** It merges — it rewrites rows in place and removes nothing — so it is the right verb for a folder of notes somebody wrote by hand, or for a stories folder restored from git. It is not how you save what you just learned.

**NEVER `wipe_and_import` to add one entry.** That verb rebuilds the whole store from a root and retires every file-derived source the root no longer holds; reaching for it to add ONE file is how a routine save becomes a mass deletion, which is the accident the verb was renamed to make visible.

`lesson` and `failure_mode` are experiences: they owe a `situation` and a `verdict` (`worked` / `failed_avoid` / `unproven`), or the gate refuses them. A `domain_fact` owes NEITHER, and nor does an `api_contract`, a `naming_convention` or a `reference` — they never turned out any way at all, and inventing a verdict for one makes retrieval rank on fiction.

**Project state does not go in the store at all.** A sprint phase, a release announcement, "X is executing" — those are true on the day and false a month later, and nothing retires them. They go to the client's own file memory.

## When a compaction ran without a story list

A compaction is never held for a missing story list. When one ran without it, the hook says so in the new context and names a file. Write STEP 1's story list there: one line per candidate, or the single line `nothing worth storing`. The hook records the file to the discussion lane at the end of a turn and removes it. Nothing is stored in the store by this.

## What the run reports

    ── 2 candidates from this session ──
    1. the amend quantity is the total, not the remainder
    2. a superseded note does not know it was superseded

    stored   2  (the reader agreed on both)
    proposed 1  hook: refuse a commit authored by an agent → hooks/pre-commit
    asked    0

**Then echo the FULL TEXT of every story you stored — frontmatter and body, not a summary of it.** This command was pressed for months in the belief that it extracted a useful story, while it stored one compressed line; the only reason that could go unnoticed is that its report never showed what went in. A one-line confirmation of a one-line entry looks exactly like a one-line confirmation of a good one. Print each file's path beside its text, so the claim can be checked against the artifact rather than taken.

An empty run reports `no candidates — nothing in this session was durable and reusable`, and stores nothing. That is a good outcome, not a failed one.