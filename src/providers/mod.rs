mod antigravity;
mod claude;
mod cli;
pub use claude::connect as connect_claude;

use crate::usage::{Provider, Reading};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub fn fetch(provider: Provider) -> Option<Reading> {
    let home = dirs::home_dir()?;
    match provider {
        Provider::Claude => claude::read(&home),
        Provider::Copilot => cli::copilot(&home),
        Provider::Codex => cli::codex(&home),
        Provider::Antigravity => antigravity::read(&home),
    }
}

fn json_file(path: impl AsRef<Path>) -> Option<Value> {
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(8 * 1024 * 1024).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn newest_first(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().ends_with(suffix) {
                continue;
            }
            if let Ok(time) = entry.metadata().and_then(|m| m.modified()) {
                paths.push((time, entry.path()));
            }
        }
    }
    paths.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    paths.into_iter().map(|(_, path)| path).collect()
}
