//! Per-user STDIO telemetry shared with Desktop through a locked local file.

use crate::ToolCallCount;
use cemp_project::security::{acquire_advisory_lock, write_file_atomically};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::PathBuf;
use std::time::Duration;

pub const ENV_STDIO_STATS_DIR: &str = "CEMP_STDIO_STATS_DIR";
const MAX_STATS_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug)]
pub struct StdioToolStats {
    directory: PathBuf,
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
