//! Assertion-only edits of a test file add no method, so the duplicate gate has nothing to ask the engine (28hb-5).
//!
//! An edit that changes only an assertion line (`assertEquals(3, ...)` to `assertEquals(4, ...)`) in a test file is judged
//! NoDraftMethods and the engine is not asked. Controls (e)-(g) must still be asked: a production file, a test that adds a
//! method, and an edit that also changes a non-assertion line.

use jawata_hook::dupgate::{judge, Mode, Verdict};
use serde_json::{json, Value};
use std::cell::Cell;
#[path = "support/editing_rules.rs"]
mod editing_rules;

const TEST_FILE: &str = "/p/src/test/java/org/x/FooTest.java";
const MAIN_FILE: &str = "/p/src/main/java/org/x/Foo.java";

fn edit(path: &str, old: &str, new: &str) -> String {
    json!({"tool_name": "Edit", "tool_input": {"file_path": path, "old_string": old, "new_string": new}}).to_string()
}

fn multi_edit(path: &str, pairs: &[(&str, &str)]) -> String {
    let edits: Vec<Value> = pairs
        .iter()
        .map(|(o, n)| json!({"old_string": o, "new_string": n}))
        .collect();
    json!({"tool_name": "MultiEdit", "tool_input": {"file_path": path, "edits": edits}}).to_string()
}

/// Judge one payload with an `ask` that counts its calls and nominates nothing. Returns (verdict, asks).
fn judged(path: &str, payload: &str) -> (Verdict, u32) {
    editing_rules::ensure_java_rules_beside_this_test_exe();
    let asked = Cell::new(0u32);
    let tool = if payload.contains("MultiEdit") { "MultiEdit" } else { "Edit" };
    let verdict = judge(Mode::Block, tool, path, payload, |_, _| {
        asked.set(asked.get() + 1);
        Ok(json!({"nominees": []}))
    });
    (verdict, asked.get())
}

/// (a) An assertion line whose number changes in a test file: judged NoDraftMethods, the engine is not asked.
#[test]
fn an_assertion_number_change_in_a_test_file_is_not_asked() {
    let payload = edit(
        TEST_FILE,
        "        assertEquals(3, list.size());",
        "        assertEquals(4, list.size());",
    );
    let (verdict, asks) = judged(TEST_FILE, &payload);
    assert_eq!(Verdict::NoDraftMethods, verdict);
    assert_eq!(0, asks, "an assertion-only edit must not reach the engine");
}

/// (b) A multi-line assertion statement with one argument changed: NoDraftMethods, 0 asks.
#[test]
fn a_multi_line_assertion_argument_change_in_a_test_file_is_not_asked() {
    let payload = edit(
        TEST_FILE,
        "        assertEquals(\n            \"a\",\n            actual());",
        "        assertEquals(\n            \"b\",\n            actual());",
    );
    let (verdict, asks) = judged(TEST_FILE, &payload);
    assert_eq!(Verdict::NoDraftMethods, verdict);
    assert_eq!(0, asks, "a multi-line assertion change must not reach the engine");
}

/// (c) A MultiEdit whose two edits each change only an assertion line: NoDraftMethods, 0 asks.
#[test]
fn a_multi_edit_of_two_assertion_lines_in_a_test_file_is_not_asked() {
    let payload = multi_edit(
        TEST_FILE,
        &[
            ("        assertEquals(3, list.size());", "        assertEquals(4, list.size());"),
            ("        assertTrue(ok);", "        assertTrue(!ok);"),
        ],
    );
    let (verdict, asks) = judged(TEST_FILE, &payload);
    assert_eq!(Verdict::NoDraftMethods, verdict);
    assert_eq!(0, asks, "a MultiEdit of assertion lines must not reach the engine");
}

/// (d) Each assertion form named in the brief, changed on its own in a test file: 0 asks for every one.
#[test]
fn every_named_assertion_form_in_a_test_file_is_not_asked() {
    let forms: &[(&str, &str)] = &[
        ("        assertTrue(ok);", "        assertTrue(!ok);"),
        ("        assertThat(x).isEqualTo(1);", "        assertThat(x).isEqualTo(2);"),
        ("        Assertions.assertEquals(3, n);", "        Assertions.assertEquals(4, n);"),
        (
            "        assertThrows(IOException.class, () -> run());",
            "        assertThrows(IllegalStateException.class, () -> run());",
        ),
        ("        verify(mock).call();", "        verify(mock, times(2)).call();"),
        ("        fail(\"x\");", "        fail(\"y\");"),
    ];
    for (old, new) in forms {
        let payload = edit(TEST_FILE, old, new);
        let (verdict, asks) = judged(TEST_FILE, &payload);
        assert_eq!(Verdict::NoDraftMethods, verdict, "form {old:?}");
        assert_eq!(0, asks, "form {old:?} must not reach the engine");
    }
}

/// (e) CONTROL: the same assertion change in a production file is still asked (1 ask).
#[test]
fn the_same_assertion_change_in_a_production_file_is_still_asked() {
    let payload = edit(
        MAIN_FILE,
        "        assertEquals(3, list.size());",
        "        assertEquals(4, list.size());",
    );
    let (_, asks) = judged(MAIN_FILE, &payload);
    assert_eq!(1, asks, "a production file is not a test file: the engine is asked");
}

/// (f) CONTROL: a test file edit that ADDS a test method is still asked (1 ask).
#[test]
fn a_test_file_edit_that_adds_a_test_method_is_still_asked() {
    let payload = edit(
        TEST_FILE,
        "    @Test void one() { assertEquals(0, 0); }\n",
        "    @Test void one() { assertEquals(0, 0); }\n    @Test void adds() { assertEquals(1, 1); }\n",
    );
    let (_, asks) = judged(TEST_FILE, &payload);
    assert_eq!(1, asks, "an added test method is a new declaration: the engine is asked");
}

/// (g) CONTROL: an edit that changes an assertion line AND a non-assertion line is still asked (1 ask).
#[test]
fn an_edit_that_also_changes_a_non_assertion_line_is_still_asked() {
    let payload = edit(
        TEST_FILE,
        "        list.add(5);\n        assertEquals(5, list.size());",
        "        list.add(6);\n        assertEquals(5, list.size());",
    );
    let (_, asks) = judged(TEST_FILE, &payload);
    assert_eq!(1, asks, "a non-assertion line changed: the engine is asked");
}
