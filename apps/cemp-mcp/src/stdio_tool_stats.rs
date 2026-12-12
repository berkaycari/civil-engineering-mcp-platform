//! Per-user STDIO telemetry shared with Desktop through a locked local file.

use crate::ToolCallCount;
use cemp_project::security::{acquire_advisory_lock, write_file_atomically};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

pub const ENV_STDIO_STATS_DIR: &str = "CEMP_STDIO_STATS_DIR";
const MAX_STATS_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug)]
pub struct StdioToolStats {
    directory: PathBuf,
}

/// Counts visible to one Desktop application lifetime.
pub struct StdioToolStatsSession {
    stats: StdioToolStats,
    baseline: Mutex<Option<BTreeMap<String, u64>>>,
}

impl StdioToolStatsSession {
    pub fn snapshot(&self) -> io::Result<Vec<ToolCallCount>> {
        let mut baseline = self
            .baseline
            .lock()
            .map_err(|_| io::Error::other("STDIO session baseline unavailable"))?;
        let mut current = self.stats.read()?;
        // If startup could not read the file, use the first readable snapshot.
        let baseline = baseline.get_or_insert_with(|| current.clone());
        current.retain(|name, count| {
            *count = count.saturating_sub(baseline.get(name).copied().unwrap_or_default());
            *count > 0
        });
        Ok(crate::sorted_tool_counts(&current))
    }
}

impl StdioToolStats {
    pub fn for_stdio() -> Option<Self> {
        if let Some(directory) = std::env::var_os(ENV_STDIO_STATS_DIR) {
            let directory = PathBuf::from(directory);
            return (directory.is_absolute() && directory.is_dir()).then(|| Self::new(directory));
        }
        let directory = dirs::config_dir()?.join("CEMP Desktop");
        directory
            .join("settings.json")
            .is_file()
            .then(|| Self::new(directory))
    }

    pub fn for_desktop(config_dir: PathBuf) -> Self {
        let directory = std::env::var_os(ENV_STDIO_STATS_DIR)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_dir())
            .unwrap_or(config_dir);
        Self::new(directory)
    }

    pub fn begin_session(self) -> StdioToolStatsSession {
        let baseline = Mutex::new(self.read().ok());
        StdioToolStatsSession {
            stats: self,
            baseline,
        }
    }

    fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    fn read(&self) -> io::Result<BTreeMap<String, u64>> {
        let file = match File::open(self.directory.join("stdio-tool-counts.json")) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(err) => return Err(err),
        };
        let mut bytes = Vec::new();
        file.take(MAX_STATS_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_STATS_BYTES {
            return Err(io::Error::other(
                "STDIO tool counts exceed the file size limit",
            ));
        }
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }

    pub(crate) fn record(&self, tool_name: &str) -> io::Result<()> {
        let _lock = acquire_advisory_lock(
            &self.directory.join("stdio-tool-counts-update.lock"),
            Duration::from_millis(250),
        )
        .map_err(io::Error::other)?;
        let mut counts = self.read()?;
        let count = counts.entry(tool_name.to_owned()).or_default();
        *count = count.saturating_add(1);
        let bytes = serde_json::to_vec(&counts)?;
        if bytes.len() as u64 > MAX_STATS_BYTES {
            return Err(io::Error::other(
                "STDIO tool counts exceed the file size limit",
            ));
        }
        write_file_atomically(&self.directory.join("stdio-tool-counts.json"), &bytes)
    }

    pub fn snapshot(&self) -> io::Result<Vec<ToolCallCount>> {
        Ok(crate::sorted_tool_counts(&self.read()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_counter_uses_the_first_readable_snapshot_as_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let stats = StdioToolStats::new(dir.path().to_owned());
        let file = dir.path().join("stdio-tool-counts.json");
        std::fs::write(&file, b"invalid").unwrap();
        let session = stats.clone().begin_session();
        assert!(session.snapshot().is_err());

        std::fs::write(&file, br#"{"cemp_system_info":9}"#).unwrap();
        assert!(session.snapshot().unwrap().is_empty());
        stats.record("cemp_system_info").unwrap();
        assert_eq!(
            session.snapshot().unwrap(),
            [ToolCallCount {
                tool_name: "cemp_system_info".into(),
                count: 1,
            }]
        );
    }
}
