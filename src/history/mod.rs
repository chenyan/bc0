use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: u64,
    pub session_id: String,
    pub timestamp: i64,
    pub expression: String,
    pub result: Option<String>,
    pub error: Option<String>,
    pub scale: usize,
    pub ibase: u32,
    pub obase: u32,
}

impl HistoryEntry {
    /// Format timestamp as `HH:MM:SS` (UTC/local approx without pulling in chrono).
    pub fn time_hms(&self) -> String {
        let secs = self.timestamp.max(0) as u64;
        let day_secs = secs % 86400;
        let h = day_secs / 3600;
        let m = (day_secs % 3600) / 60;
        let s = day_secs % 60;
        format!("{h:02}:{m:02}:{s:02}")
    }
}

pub struct HistoryManager {
    entries: Vec<HistoryEntry>,
    session_id: String,
    next_id: u64,
    path: Option<PathBuf>,
}

impl HistoryManager {
    pub fn load(path: Option<PathBuf>) -> Self {
        let now = now_unix_secs();
        let session_id = format!("{}-{}", now, std::process::id());
        let mut entries = Vec::new();
        let mut max_id = 0u64;

        if let Some(ref p) = path
            && let Ok(file) = fs::File::open(p)
        {
            let reader = BufReader::new(file);
            for line in reader.lines().map_while(std::result::Result::ok) {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(entry) = serde_json::from_str::<HistoryEntry>(trimmed) {
                    max_id = max_id.max(entry.id);
                    entries.push(entry);
                }
            }
        }

        Self {
            entries,
            session_id,
            next_id: max_id + 1,
            path,
        }
    }

    pub fn in_memory() -> Self {
        Self::load(None)
    }

    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "bc0")
            .map(|dirs| dirs.data_local_dir().join("history.jsonl"))
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    pub fn record(
        &mut self,
        expression: String,
        result: Option<String>,
        error: Option<String>,
        scale: usize,
        ibase: u32,
        obase: u32,
    ) -> &HistoryEntry {
        let entry = HistoryEntry {
            id: self.next_id,
            session_id: self.session_id.clone(),
            timestamp: now_unix_secs(),
            expression,
            result,
            error,
            scale,
            ibase,
            obase,
        };
        self.next_id += 1;

        if let Some(ref path) = self.path {
            let _ = append_entry(path, &entry);
        }

        self.entries.push(entry);
        self.entries.last().unwrap()
    }

    /// Search entries by expression and result, returning matches newest-first (or best-scored first).
    pub fn search(&self, query: &str, session_only: bool) -> Vec<&HistoryEntry> {
        let q = query.trim();
        let iter = self
            .entries
            .iter()
            .rev()
            .filter(|e| !session_only || e.session_id == self.session_id);

        if q.is_empty() {
            return iter.collect();
        }

        let mut scored: Vec<(i32, usize, &HistoryEntry)> = iter
            .enumerate()
            .filter_map(|(recency_idx, entry)| {
                let expr_score = crate::tui::fuzzy::fuzzy_score(q, &entry.expression);
                let res_score = entry
                    .result
                    .as_deref()
                    .and_then(|r| crate::tui::fuzzy::fuzzy_score(q, r));
                let best = match (expr_score, res_score) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                }?;
                Some((best, recency_idx, entry))
            })
            .collect();

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, e)| e).collect()
    }
}

fn append_entry(path: &Path, entry: &HistoryEntry) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    let json = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    writeln!(file, "{json}")?;
    Ok(())
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
