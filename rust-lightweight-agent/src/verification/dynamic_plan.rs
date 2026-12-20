//! Bind model checks to named observations and cited conditions only.
use super::rules::Program;
pub(crate) fn validate(p: &Program, task: &str, quotes: &[&str], origins: &[String]) -> bool {
    let cited = format!("{} {}", task, quotes.join(" "));
    p.sources().all(|path| {
        origins.iter().skip(1).any(|s| s == path)
            && super::evidence::input_files(task).contains(path)
    }) && p.validate(Some(&cited)).is_ok()
}
