---
name: autocontinue
kind: command
purpose: Put this session into plan-execution mode: work the plan stage by stage and stop only at the checkpoints the plan numbers. Typed by the person; only /autocontinue-off ends it
title: switch plan-execution mode on
clients: deployed
acts: start
---
`/autocontinue`: the person typed this to put THIS session into plan-execution mode.

**What it does.** The prompt hook sees the typed line and records the grant for this session. The mode line at the top of your context then reads `AUTOCONTINUE: ON`. That line is the hook's own state, so trust it over your memory of earlier turns.

**What you do now.** Reply in one line that the plan is running, and take the plan's next action in the same turn: look in the sprint plan for its next open step and start it, with no further message from the person. If you do not know which plan is meant, ask once which plan. If the plan has no open step, say so in one line and stop; your stop reaches the judge, its RESERVED verdict switches autocontinue off, and the mode line then reads `AUTOCONTINUE: OFF`. Work stage by stage. Stop only at a checkpoint the plan itself numbers, or when a stage fails its written exit criteria. A decision that comes up mid-stage is recorded and raised at that checkpoint.

**What ends it.** The person typing `/autocontinue-off`; a showstopper, a necessary redesign or a release decision that reaches the person (the judge's RESERVED verdict at your stop); and no open step left in the plan. The person's Esc stops only the current turn: autocontinue stays on. Nothing else ends it, and you do not try to end it yourself: a question, a status check, a message from another session or machine, a subagent's report and a scheduled task all leave it on. A question is answered in the same run and the work goes on.

**You never run this command yourself.** If you invoke it with the Skill tool, the guard refuses the call. The switch belongs to the person at the keyboard.
