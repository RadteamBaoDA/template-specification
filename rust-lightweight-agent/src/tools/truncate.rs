//! Shared output truncation: whole-line head/tail cuts, with the full text spilled to a file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::agent::text::{TruncationLimit, TruncationOptions, truncate_head, truncate_tail};
use crate::tools::shell::ShellSessionEnv;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Head,
    Tail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Truncated {
    pub text: String,
    pub truncated: bool,
    pub spilled: Option<PathBuf>,
}

static SPILL_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn spill_dir(env: &ShellSessionEnv) -> PathBuf {
    env.output_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("rla-tool-output"))
}

pub fn tail_notice(spilled: &Path) -> String {
    format!(
        "...output truncated...\n\nFull output saved to: {}\n\n",
        spilled.display()
    )
}

pub fn truncate_output(text: &str, keep: Keep, spill_dir: &Path) -> Truncated {
    let options = TruncationOptions::default();
    let result = match keep {
        Keep::Head => truncate_head(text, options),
        Keep::Tail => truncate_tail(text, options),
    };
    if !result.truncated {
        return Truncated {
            text: text.to_owned(),
            truncated: false,
            spilled: None,
        };
    }

    let spilled = spill(text, spill_dir);
    let saved = match &spilled {
        Ok(path) => format!("Full output saved to: {}", path.display()),
        Err(err) => format!("Full output could not be saved: {err}"),
    };
    let text = match keep {
        Keep::Head => {
            let (unit, removed) = match result.truncated_by {
                Some(TruncationLimit::Bytes) => ("bytes", result.total_bytes - result.output_bytes),
                _ => ("lines", result.total_lines - result.output_lines),
            };
            format!(
                "{}\n\n...{removed} {unit} truncated...\n\nThe tool call succeeded but the output was truncated. {saved}\nUse grep to search the full content or read with offset/limit to view specific sections.",
                result.content
            )
        }
        Keep::Tail => match &spilled {
            Ok(path) => format!("{}{}", tail_notice(path), result.content),
            Err(err) => format!(
                "...output truncated...\n\nFull output could not be saved: {err}\n\n{}",
                result.content
            ),
        },
    };
    Truncated {
        text,
        truncated: true,
        spilled: spilled.ok(),
    }
}

fn spill(text: &str, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let seq = SPILL_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("tool_{unix_ms}_{seq}"));
    fs::write(&path, text)?;
    Ok(path)
}
