//! The door: the one MCP server of an agent session, the studio's forwarder program, and the routes file it reads. This file holds the
//! rule for the routes file that the studio's own engine is listed last.

/// The studio's own engine, for windows without a Java project.
pub(crate) const OWN_ENGINE_NAME: &str = "windows-without-java";

/// The entries of the routes file with the studio's own engine moved to the end; the others keep their order.
pub(crate) fn own_engine_last(entries: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let (own, others): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| entry["name"] == OWN_ENGINE_NAME);
    others.into_iter().chain(own).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(entries: &[serde_json::Value]) -> Vec<String> {
        entries.iter().map(|entry| entry["name"].as_str().unwrap_or("").to_string()).collect()
    }

    /// The studio does not depend on the forwarder crate, so the tie reads the forwarder's source: the own engine's host name there must be the studio's own engine name.
    #[test]
    fn own_engine_name_of_the_studio_is_the_forwarders_own_engine_host() {
        let source = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("jawata-forwarder/src/agent.rs"))
            .expect("the forwarder's agent.rs is read");
        let line = source.lines().find(|line| line.contains("const OWN_ENGINE_HOST")).expect("the forwarder names OWN_ENGINE_HOST");
        let host = line.split('"').nth(1).expect("OWN_ENGINE_HOST is a string literal");
        assert_eq!(
            host, OWN_ENGINE_NAME,
            "OWN_ENGINE_HOST (forwarder agent.rs) = {host:?} must equal door::OWN_ENGINE_NAME = {OWN_ENGINE_NAME:?}"
        );
    }

    #[test]
    fn door_the_own_engine_is_listed_last_and_the_others_keep_their_order() {
        let entries = vec![json!({"name": OWN_ENGINE_NAME}), json!({"name": "a"}), json!({"name": "b"})];
        assert_eq!(names(&own_engine_last(entries)), vec!["a", "b", OWN_ENGINE_NAME]);
    }

    #[test]
    fn door_routes_without_an_own_engine_stay_as_they_were() {
        let entries = vec![json!({"name": "a"}), json!({"name": "b"})];
        assert_eq!(names(&own_engine_last(entries)), vec!["a", "b"]);
        let own = vec![json!({"name": OWN_ENGINE_NAME})];
        assert_eq!(names(&own_engine_last(own)), vec![OWN_ENGINE_NAME]);
    }
}
