//! Whether this hook process runs for a hire.
//!
//! The engine puts the plan id of a hire into the environment of every process it starts for that hire, its
//! agent program and its shell commands (jawata-mcp `HireProcesses.VARIABLE`). The program's hooks are its
//! children and inherit it. So this variable is how a hook tells a hire's session from the person's own: a
//! session id does not say it, and a later hire of a seat continues the earlier one's session.

/// The variable the engine marks a hire's processes with; its value is the hire's plan id.
pub const PLAN_VARIABLE: &str = "JAWATA_HIRE_PLAN";

/// The plan id of the hire this process was started for; `None` in the person's own session.
pub fn plan() -> Option<String> {
    plan_in(std::env::var(PLAN_VARIABLE).ok().as_deref())
}

/// [`plan`] over a given value of the variable, so the rule is tested without changing this process's
/// environment: an unset, empty or blank value is no hire.
pub fn plan_in(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|plan| !plan.is_empty()).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_plan_is_a_hire_and_a_blank_or_missing_one_is_not() {
        assert_eq!(Some("plan-1".to_string()), plan_in(Some("plan-1")));
        assert_eq!(Some("plan-1".to_string()), plan_in(Some("  plan-1\n")), "the id is trimmed");
        assert_eq!(None, plan_in(Some("")), "an empty value is the person's own session");
        assert_eq!(None, plan_in(Some("   ")), "a blank value is the person's own session");
        assert_eq!(None, plan_in(None), "no variable is the person's own session");
    }

    #[test]
    fn the_variable_is_spelled_as_the_engine_spells_it() {
        assert_eq!("JAWATA_HIRE_PLAN", PLAN_VARIABLE);
    }
}
