use crate::agent::skills::Skill;
use std::collections::HashMap;
pub(crate) fn visible(skills: &[Skill]) -> Vec<Skill> {
    let candidates: Vec<&Skill> = skills
        .iter()
        .filter(|s| {
            !s.disable_model_invocation && s.file_path.file_name().is_some_and(|n| n == "SKILL.md")
        })
        .collect();
    let mut counts = HashMap::<String, usize>::new();
    for skill in &candidates {
        *counts.entry(skill.name.to_ascii_lowercase()).or_insert(0) += 1;
    }
    candidates
        .into_iter()
        .filter(|s| counts.get(&s.name.to_ascii_lowercase()).copied() == Some(1))
        .cloned()
        .collect()
}
pub(crate) fn search<'a>(skills: &'a [Skill], query: &str) -> Vec<&'a Skill> {
    let mut counts = HashMap::<String, usize>::new();
    for skill in skills {
        *counts.entry(skill.name.to_ascii_lowercase()).or_insert(0) += 1;
    }
    let q = query.to_lowercase();
    let terms = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() > 1)
        .take(64)
        .collect::<Vec<_>>();
    let mut matches = Vec::new();
    for skill in skills {
        if counts.get(&skill.name.to_ascii_lowercase()).copied() != Some(1) {
            continue;
        }
        let name = skill.name.to_lowercase();
        let description = skill.description.to_lowercase();
        let score = terms
            .iter()
            .map(|word| {
                let aliases: &[&str] = match *word {
                    "xlsx" | "excel" | "spreadsheet" | "spreadsheets" => {
                        &["xlsx", "excel", "spreadsheet"]
                    }
                    "docx" | "word" | "documents" => &["docx", "word", "documents"],
                    "pptx" | "slides" | "powerpoint" | "presentations" => {
                        &["pptx", "slides", "powerpoint", "presentation"]
                    }
                    _ => std::slice::from_ref(word),
                };
                if name == *word {
                    10
                } else if aliases.iter().any(|s| name.contains(s)) {
                    4
                } else if aliases.iter().any(|s| description.contains(s)) {
                    1
                } else {
                    0
                }
            })
            .sum::<usize>();
        if score > 0 {
            matches.push((std::cmp::Reverse(score), skill))
        }
    }
    matches.sort_by_key(|m| m.0);
    matches.into_iter().take(8).map(|(_, s)| s).collect()
}
