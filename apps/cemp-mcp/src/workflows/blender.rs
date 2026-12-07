//! Read-only client for the Blender Lab MCP server bundled with CEMP Desktop.

use crate::workers::registry::EnvironmentPolicy;
use cemp_adapter_api::{prepare_std_command, ProcessContainmentGuard};
use rmcp::{
    model::{CallToolRequestParam, CallToolResult, Content},
    ServiceExt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite},
    process::Command,
    sync::Mutex,
    time::timeout,
};

const BLENDER_MCP_EXE_ENV: &str = "CEMP_BLENDER_MCP_EXE";
const ADDON_ARCHIVE: &str = "blender-lab-mcp-addon.zip";
const MAX_REPLY_BYTES: u64 = 2 * 1024 * 1024;
const INSPECT_TIMEOUT: Duration = Duration::from_secs(20);
static BLENDER_INSPECTION: Mutex<()> = Mutex::const_new(());

#[derive(Debug, Default, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlenderSceneView {
    #[default]
    Summary,
    Objects,
}

impl BlenderSceneView {
    fn upstream_tool(self) -> &'static str {
        match self {
            Self::Summary => "get_blendfile_summary_datablocks",
            Self::Objects => "get_objects_summary",
        }
    }
}

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlenderSceneInspectParams {
    /// Summary returns data-block counts and the render engine. Objects returns the collection hierarchy.
    #[serde(default)]
    pub view: BlenderSceneView,
}

pub(crate) struct BlenderLauncher {
    pub executable: PathBuf,
    script: Option<PathBuf>,
}

fn asset_in(root: &Path, relative: &str) -> Option<PathBuf> {
    let path = root.join(relative).canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

fn bundle_paths(root: &Path) -> Option<(BlenderLauncher, PathBuf)> {
    let root = root.canonicalize().ok()?;
    let executable = asset_in(&root, "python/python.exe")?;
    let script = asset_in(&root, "run_blender_mcp.py")?;
    let addon = asset_in(&root, ADDON_ARCHIVE)?;
    Some((
        BlenderLauncher {
            executable,
            script: Some(script),
        },
        addon,
    ))
}

fn bundled_runtime(resource_dir: Option<&Path>) -> Option<(BlenderLauncher, PathBuf)> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let staged_bin_root = exe_dir
        .parent()
        .filter(|_| exe_dir.file_name().is_some_and(|name| name == "bin"));
    for dir in [resource_dir, Some(exe_dir), staged_bin_root]
        .into_iter()
        .flatten()
    {
        let bundle = bundle_paths(&dir.join("staged/workers/blender-mcp"))
            .or_else(|| bundle_paths(&dir.join("workers/blender-mcp")));
        if bundle.is_some() {
            return bundle;
        }
    }
    None
}

/// Returns the bundled archive for Blender's Install from Disk command.
pub fn bundled_addon(resource_dir: Option<&Path>) -> Option<PathBuf> {
    bundled_runtime(resource_dir).map(|(_, addon)| addon)
}

pub(crate) fn configured_launcher(
    workspace: &Path,
    resource_dir: Option<&Path>,
) -> Result<BlenderLauncher, String> {
    let launcher = match bundled_runtime(resource_dir) {
        Some((launcher, _)) => launcher,
        None => standalone_launcher()?,
    };
    if workspace.canonicalize().is_ok_and(|workspace| {
        launcher.executable.starts_with(&workspace)
            || launcher
                .script
                .as_ref()
                .is_some_and(|path| path.starts_with(&workspace))
    }) {
        return Err("The Blender MCP launcher must be outside the CEMP workspace.".into());
    }
    Ok(launcher)
}

fn standalone_launcher() -> Result<BlenderLauncher, String> {
    let path = std::env::var_os(BLENDER_MCP_EXE_ENV)
        .map(PathBuf::from)
        .ok_or("The Blender MCP runtime is included with CEMP Desktop for Windows x64.")?;
    let expected_name = if cfg!(windows) {
        "blender-mcp.exe"
    } else {
        "blender-mcp"
    };
    let valid_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(expected_name));
    if !path.is_absolute() || !valid_name {
        return Err(format!(
            "{BLENDER_MCP_EXE_ENV} must be an absolute path to {expected_name}."
        ));
    }
    let path = path
        .canonicalize()
        .map_err(|_| format!("The launcher configured by {BLENDER_MCP_EXE_ENV} was not found."))?;
    if !path.is_file() {
        return Err(format!("{BLENDER_MCP_EXE_ENV} must point to a file."));
    }
    Ok(BlenderLauncher {
        executable: path,
        script: None,
    })
}

pub async fn inspect_scene(workspace: &Path, params: BlenderSceneInspectParams) -> CallToolResult {
    let result = match BLENDER_INSPECTION.try_lock() {
        Ok(_guard) => {
            match timeout(INSPECT_TIMEOUT, run_inspection(workspace, params.view)).await {
                Ok(result) => result,
                Err(_) => Err("Blender MCP inspection timed out. Check the Blender add-on.".into()),
            }
        }
        Err(_) => Err("A Blender MCP inspection is already running.".into()),
    };
    result.unwrap_or_else(|error| CallToolResult::error(vec![Content::text(error)]))
}

async fn run_inspection(
    workspace: &Path,
    view: BlenderSceneView,
) -> Result<CallToolResult, String> {
    let launcher = configured_launcher(workspace, None)?;
    let working_dir = launcher
        .executable
        .parent()
        .ok_or_else(|| "The Blender MCP launcher requires a parent directory.".to_string())?;
    let env = EnvironmentPolicy::default().build_isolated_env(|key| std::env::var(key).ok());
    let mut cmd = Command::new(&launcher.executable);
    if let Some(script) = launcher.script {
        cmd.args(["-I", "-B"]).arg(script);
    }
    cmd.current_dir(working_dir)
        .env_clear()
        .envs(env)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    prepare_std_command(cmd.as_std_mut());

    let mut child = cmd
        .spawn()
        .map_err(|error| format!("Could not start the Blender Lab MCP launcher: {error}"))?;
    #[cfg(windows)]
    let handle = child.raw_handle();
    #[cfg(not(windows))]
    let handle = None;
    // SAFETY: The borrowed process handle belongs to the live child.
    let _containment = unsafe { ProcessContainmentGuard::attach_process(child.id(), handle) }
        .map_err(|error| format!("Could not contain the Blender Lab MCP launcher: {error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Blender MCP stdout is unavailable.")?;
    let stdin = child
        .stdin
        .take()
        .ok_or("Blender MCP stdin is unavailable.")?;
    request_view(stdout, stdin, view).await
}

async fn request_view<R, W>(
    read: R,
    write: W,
    view: BlenderSceneView,
) -> Result<CallToolResult, String>
where
    R: AsyncRead + Send + Unpin + 'static,
    W: AsyncWrite + Send + Unpin + 'static,
{
    let client = ()
        .serve((read.take(MAX_REPLY_BYTES), write))
        .await
        .map_err(|error| format!("Blender MCP initialization failed: {error}"))?;
    client
        .call_tool(CallToolRequestParam {
            name: view.upstream_tool().into(),
            arguments: Some(serde_json::Map::new()),
        })
        .await
        .map_err(|error| format!("Blender MCP inspection failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::{
        model::{ServerCapabilities, ServerInfo},
        service::RequestContext,
        ErrorData, RoleServer, ServerHandler,
    };
    use serde_json::json;

    #[test]
    fn bundle_requires_runtime_launcher_and_addon() {
        let bundle = tempfile::tempdir().unwrap();
        let root = bundle.path();
        std::fs::create_dir(root.join("python")).unwrap();
        std::fs::write(root.join("python/python.exe"), "").unwrap();
        std::fs::write(root.join("run_blender_mcp.py"), "").unwrap();
        assert!(bundle_paths(root).is_none());

        std::fs::write(root.join(ADDON_ARCHIVE), "").unwrap();
        let (launcher, addon) = bundle_paths(root).unwrap();
        assert_eq!(
            launcher.executable,
            root.join("python/python.exe").canonicalize().unwrap()
        );
        assert_eq!(
            launcher.script.unwrap(),
            root.join("run_blender_mcp.py").canonicalize().unwrap()
        );
        assert_eq!(addon, root.join(ADDON_ARCHIVE).canonicalize().unwrap());
    }

    #[test]
    fn rejects_upstream_tool_names_paths_and_scripts() {
        for input in [
            json!({"view": "execute_blender_code"}),
            json!({"view": "summary", "code": "unexpected"}),
            json!({"view": "objects", "output_path": "unexpected"}),
        ] {
            assert!(serde_json::from_value::<BlenderSceneInspectParams>(input).is_err());
        }
    }

    struct MockBlender(&'static str);

    impl ServerHandler for MockBlender {
        fn get_info(&self) -> ServerInfo {
            ServerInfo {
                capabilities: ServerCapabilities::builder().enable_tools().build(),
                ..Default::default()
            }
        }

        async fn call_tool(
            &self,
            request: CallToolRequestParam,
            _: RequestContext<RoleServer>,
        ) -> Result<CallToolResult, ErrorData> {
            assert_eq!(request.name, self.0);
            assert_eq!(request.arguments, Some(serde_json::Map::new()));
            let content = vec![Content::text("Mock Blender reply")];
            Ok(if self.0 == "get_objects_summary" {
                CallToolResult::error(content)
            } else {
                CallToolResult::success(content)
            })
        }
    }

    #[tokio::test]
    async fn routes_fixed_stdio_calls_and_preserves_upstream_failure() {
        for (view, name, expected_error) in [
            (
                BlenderSceneView::Summary,
                "get_blendfile_summary_datablocks",
                false,
            ),
            (BlenderSceneView::Objects, "get_objects_summary", true),
        ] {
            let (client, server) = tokio::io::duplex(8192);
            let mock = tokio::spawn(async move { MockBlender(name).serve(server).await.unwrap() });
            let (read, write) = tokio::io::split(client);
            let reply = timeout(Duration::from_secs(2), request_view(read, write, view))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(reply.is_error.unwrap_or(false), expected_error);
            assert_eq!(reply.content.len(), 1);
            mock.await.unwrap().cancel().await.unwrap();
        }
    }
}
