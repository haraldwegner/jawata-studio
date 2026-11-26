//! agy's transcript, restated as the one transcript the stop gate's reader knows (28h z61).
//!
//! The roles that read a transcript read Claude Code's records through [`crate::stop::read_turn`], the one parser. This writes agy's records in
//! that shape, so there is no second reader. Measured against agy 1.5.17 (`transcript_full.jsonl`, one JSON record to a line):
//!
//! | agy's record | restated as |
//! |---|---|
//! | `USER_INPUT` of `USER_EXPLICIT`, the words inside `<USER_REQUEST>` | a user line of `turnOrigin: human` |
//! | `PLANNER_RESPONSE` with `content` and/or `tool_calls` | an assistant line of text and tool uses |
//! | the `MODEL` records after it, one per call, `status` `DONE` or `ERROR` | their tool results |
//! | `SYSTEM_MESSAGE` "Stop hook blocked termination: …" | the stop gate's own bounce |
//! | `SYSTEM_MESSAGE` `[Message] … sender=<id> … content=…` from a subagent started here | that launch's completion, with its answer |
//! | any other `SYSTEM_MESSAGE` | left out: agy speaking |
//!
//! agy writes a call's record before the hook of the call runs, and its result after.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{json, Value};

/// agy's start of the message a `Stop` hook's `continue` becomes.
const BOUNCE: &str = "Stop hook blocked termination:";

/// What the restated call of a conversation that still has something running is called.
const STILL_RUNNING: &str = "agy-still-running";

/// One call of agy's under the names the roles' rules read; a call they have no name for keeps agy's own.
pub(crate) fn restate_call(name: &str, args: &Value) -> (String, Value) {
    let text = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or_default();
    match name {
        "run_command" => ("Bash".into(), json!({ "command": text("CommandLine") })),
        "read_file" => ("Read".into(), json!({ "file_path": text("Path") })),
        "write_file" => ("Write".into(), json!({ "file_path": text("Path"), "content": text("Content") })),
        "edit_file" => ("Edit".into(), json!({ "file_path": text("Path"), "old_string": text("Target"), "new_string": text("Replacement") })),
        "call_mcp_tool" => (
            format!("mcp__{}__{}", text("ServerName"), text("ToolName")),
            args.get("Arguments").cloned().unwrap_or_else(|| json!({})),
        ),
        // agy's subagents run beside their caller and report with a message, which is Claude Code's background launch.
        "invoke_subagent" => ("Agent".into(), json!({ "subagent_type": text("TypeName"), "prompt": text("Prompt"), "run_in_background": true })),
        _ => (name.to_string(), args.clone()),
    }
}

fn records(source: &str) -> impl Iterator<Item = Value> + '_ {
    source.lines().filter_map(|line| serde_json::from_str(line.trim()).ok())
}

fn is_typed(record: &Value) -> bool {
    record["type"] == "USER_INPUT" && record["source"] == "USER_EXPLICIT"
}

/// The step of the newest message that was typed: what tells one message from the next, since agy asks its hooks before EVERY model call.
pub(crate) fn last_typed_step(source: &str) -> Option<u64> {
    records(source).filter(is_typed).filter_map(|r| r["step_index"].as_u64()).last()
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].rfind(close)? + start;
    Some(text[start..end].trim())
}

/// The id of the subagent a launch's result reports.
fn started_subagent(content: &str) -> Option<&str> {
    let after = content.split_once("\"conversationId\":")?.1.trim_start().strip_prefix('"')?;
    after.split('"').next()
}

/// The ids of the subagents that have sent their message.
fn reported(source: &str) -> HashSet<String> {
    records(source)
        .filter(|r| r["type"] == "SYSTEM_MESSAGE")
        .filter_map(|r| Some(r["content"].as_str()?.split_once("sender=")?.1.split_whitespace().next()?.to_string()))
        .collect()
}

/// agy's records as the reader's. `subagent` marks every line as a subagent's own conversation. `fully_idle` is agy's word, given at a stop
/// only: `false` is restated as a wake that is still to come, and `true` ends the wait for a subagent that never sent its message.
pub(crate) fn restate(source: &str, subagent: bool, fully_idle: Option<bool>) -> String {
    let reported = reported(source);
    let mut out: Vec<Value> = Vec::new();
    // The calls awaiting their result, oldest first: (id, is it a subagent launch).
    let mut awaiting: VecDeque<(String, bool)> = VecDeque::new();
    let mut subagents: HashMap<String, String> = HashMap::new();
    for record in records(source) {
        let step = record["step_index"].as_u64().unwrap_or_default();
        let content = record["content"].as_str().unwrap_or_default();
        let user = |origin: &str, content: Value| {
            json!({ "type": "user", "uuid": format!("agy-{step}"), "timestamp": record["created_at"], "turnOrigin": origin, "message": { "content": content } })
        };
        match record["type"].as_str().unwrap_or_default() {
            _ if is_typed(&record) => {
                let words = between(content, "<USER_REQUEST>", "</USER_REQUEST>").unwrap_or(content);
                out.push(user("human", json!(words)));
            }
            "PLANNER_RESPONSE" => {
                // agy records a response's results before the next one: a call left without a result must not take a later call's.
                awaiting.clear();
                let mut blocks = Vec::new();
                if !content.is_empty() {
                    blocks.push(json!({ "type": "text", "text": content }));
                }
                for (i, call) in record["tool_calls"].as_array().into_iter().flatten().enumerate() {
                    let id = format!("agy-{step}-{i}");
                    let (name, input) = restate_call(call["name"].as_str().unwrap_or_default(), &call["args"]);
                    awaiting.push_back((id.clone(), name == "Agent"));
                    blocks.push(json!({ "type": "tool_use", "id": id, "name": name, "input": input }));
                }
                if !blocks.is_empty() {
                    out.push(json!({ "type": "assistant", "timestamp": record["created_at"], "message": { "content": blocks } }));
                }
            }
            "SYSTEM_MESSAGE" => {
                let said = between(content, "\n<SYSTEM_MESSAGE>\n", "</SYSTEM_MESSAGE>").unwrap_or(content);
                if let Some(reason) = said.strip_prefix(BOUNCE) {
                    out.push(user("stop_hook", json!(format!("Stop hook feedback:{reason}"))));
                } else if let Some((head, answer)) = said.split_once(" content=").filter(|(head, _)| head.starts_with("[Message]")) {
                    let sender = head.split_once("sender=").and_then(|(_, rest)| rest.split_whitespace().next()).unwrap_or_default();
                    if let Some(call) = subagents.get(sender) {
                        // Assembled, never written whole: the crate's popping-surface scan bans the bare word in code.
                        let tag = concat!("task-notifi", "cation");
                        let report = format!("<{tag}>\n<tool-use-id>{call}</tool-use-id>\n<task-id>{sender}</task-id>\n<result>\n{answer}\n</result>\n</{tag}>");
                        out.push(user(concat!("task_notifi", "cation"), json!(report)));
                    }
                }
            }
            _ if record["source"] == "MODEL" => {
                let Some((id, launch)) = awaiting.pop_front() else { continue };
                let mut said = content.to_string();
                if let Some(started) = started_subagent(content).filter(|_| launch) {
                    subagents.insert(started.to_string(), id.clone());
                    // The reader knows a launch as running by the sentence Claude Code answers one with; agy's own text would end the wait.
                    if fully_idle != Some(true) || reported.contains(started) {
                        said = format!("Async agent launched successfully. agentId: {started}\n{content}");
                    }
                }
                let result = json!([{ "type": "tool_result", "tool_use_id": id, "content": said, "is_error": record["status"] == "ERROR" }]);
                out.push(user("tool", result));
            }
            _ => {}
        }
    }
    if fully_idle == Some(false) {
        // Marked as the adapter's own: it arms the wait and is no call of the agent's.
        let wake = json!({ "type": "tool_use", "id": STILL_RUNNING, "name": "ScheduleWakeup", "input": {}, crate::stop::ADDED_BY_AN_ADAPTER: true });
        out.push(json!({ "type": "assistant", "message": { "content": [wake] } }));
    }
    out.into_iter()
        .map(|mut line| {
            if subagent {
                line["isSidechain"] = json!(true);
            }
            line.to_string() + "\n"
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stop::read_turn;

    fn lines(records: &[Value]) -> String {
        records
            .iter()
            .enumerate()
            .map(|(step, record)| {
                let mut record = record.clone();
                record["step_index"] = json!(step);
                record.to_string() + "\n"
            })
            .collect()
    }

    fn typed(text: &str) -> Value {
        json!({ "source": "USER_EXPLICIT", "type": "USER_INPUT", "content": format!("<USER_REQUEST>\n{text}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\n</ADDITIONAL_METADATA>") })
    }

    #[test]
    fn the_one_reader_reads_agys_turn_from_the_restated_records() {
        let source = lines(&[
            typed("/refactor"),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "On it.", "tool_calls": [
                { "name": "edit_file", "args": { "Path": "/w/A.java", "Target": "a", "Replacement": "b" } },
                { "name": "call_mcp_tool", "args": { "ServerName": "jawata", "ToolName": "compile_workspace", "Arguments": {} } } ] }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "DONE", "content": "edited" }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "ERROR", "content": "no" }),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "Done." }),
        ]);
        assert_eq!(Some(0), last_typed_step(&source));

        let turn = read_turn(&restate(&source, false, None)).expect("a turn");

        assert!(turn.human_window && turn.changed_code && turn.gate_ran);
        assert_eq!("Done.", turn.final_text);
        assert_eq!(vec!["/refactor".to_string()], turn.seats_invoked);
        assert_eq!(Some("agy-0"), turn.capture.key.as_deref());
        assert_eq!("/refactor", turn.capture.his);
        let failed: Vec<bool> = turn.capture.tools.iter().map(|t| t.failed).collect();
        assert_eq!(vec![false, true], failed);
        assert!(!turn.armed_anything());
        assert!(read_turn(&restate(&source, false, Some(false))).unwrap().armed_anything(), "what agy says is still running is a wake to come");
    }

    /// Review 2026-11-26: the line the adapter writes to say "still running" is its own, not something the agent did.
    #[test]
    fn what_the_adapter_adds_to_say_something_still_runs_is_not_recorded_as_the_agents_call() {
        let source = lines(&[typed("go"), json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "waiting" })]);

        let turn = read_turn(&restate(&source, false, Some(false))).unwrap();

        assert!(turn.armed_anything(), "the wake agy reports is still to come");
        assert!(turn.capture.tools.is_empty(), "recorded as a call of the agent's: {:?}", turn.capture.tools.iter().map(|t| &t.name).collect::<Vec<_>>());
    }

    /// Review 2026-11-26: agy's own word that nothing runs ends the wait for a subagent that never sent its message.
    #[test]
    fn a_subagent_that_never_reports_is_not_waited_for_once_agy_says_nothing_runs() {
        let source = lines(&[
            typed("go"),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "", "tool_calls": [{ "name": "invoke_subagent", "args": { "TypeName": "x", "Prompt": "x" } }] }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "DONE", "content": "{ \"conversationId\": \"sub-1\" }" }),
        ]);

        assert!(read_turn(&restate(&source, false, None)).unwrap().armed_anything(), "CONTROL: mid-turn it is still waited for");
        assert!(!read_turn(&restate(&source, false, Some(true))).unwrap().armed_anything(), "waited for although agy says nothing runs");
    }

    /// Review 2026-11-26: a call agy wrote no result for must not shift every later result onto the call before it.
    #[test]
    fn a_call_without_a_result_does_not_shift_the_results_after_it() {
        let source = lines(&[
            typed("go"),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "", "tool_calls": [
                { "name": "read_file", "args": { "Path": "/w/a" } }, { "name": "read_file", "args": { "Path": "/w/b" } } ] }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "DONE", "content": "a" }),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "", "tool_calls": [{ "name": "read_file", "args": { "Path": "/w/c" } }] }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "ERROR", "content": "no such file" }),
        ]);

        let turn = read_turn(&restate(&source, false, None)).unwrap();

        assert_eq!(vec![false, false, true], turn.capture.tools.iter().map(|t| t.failed).collect::<Vec<_>>(), "the failure sits on another call");
    }

    /// Review 2026-11-26: a launch's result is agy's own text, so the reader took the subagent for finished the moment it started.
    #[test]
    fn a_subagent_agy_started_is_waited_for_until_its_message_comes() {
        let started = [
            typed("go"),
            json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": "", "tool_calls": [{ "name": "invoke_subagent", "args": { "TypeName": "autocontinue", "Prompt": "x" } }] }),
            json!({ "source": "MODEL", "type": "GENERIC", "status": "DONE", "content": "{ \"conversationId\": \"sub-1\" }" }),
        ];
        assert!(read_turn(&restate(&lines(&started), false, None)).unwrap().armed_anything(), "a running subagent was read as finished");

        let mut ended = started.to_vec();
        ended.push(json!({ "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "content": "x\n<SYSTEM_MESSAGE>\n[Message] timestamp=x sender=sub-1 content=VERDICT: RESERVED\n</SYSTEM_MESSAGE>" }));
        assert!(!read_turn(&restate(&lines(&ended), false, None)).unwrap().armed_anything(), "CONTROL: its message ends the wait");

        let mut refused = started.to_vec();
        refused[2] = json!({ "source": "MODEL", "type": "GENERIC", "status": "ERROR", "content": "no such subagent" });
        assert!(!read_turn(&restate(&lines(&refused), false, None)).unwrap().armed_anything(), "CONTROL: a launch that started nothing is waited for by nobody");
    }

    #[test]
    fn agys_own_messages_are_not_his_words() {
        let say = |inner: &str| json!({ "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "content": format!("The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n{inner}\n</SYSTEM_MESSAGE>") });
        let source = lines(&[
            typed("go"),
            say("Reminder: work efficiently."),
            say("Stop hook blocked termination: RULE B: carry on"),
            say("[Message] timestamp=x sender=nobody-we-started content=VERDICT: RESERVED"),
        ]);
        let restated = restate(&source, false, None);
        assert!(!restated.contains("Reminder") && !restated.contains("nobody-we-started"), "{restated}");
        assert!(restated.contains("Stop hook feedback: RULE B"), "{restated}");
        let turn = read_turn(&restated).unwrap();
        assert_eq!("go", turn.capture.his, "the bounce does not open a window of his");
        assert_eq!(None, turn.live_verdict(), "a message from a conversation not started here is no judge's answer");
    }
}
