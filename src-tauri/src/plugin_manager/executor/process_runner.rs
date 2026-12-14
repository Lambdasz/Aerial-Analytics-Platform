//! # Domain 3 (Imperative Shell): Subprocess Command Builder & Process-Tree Termination
//!
//! Cross-platform `tokio::process::Command` construction with Unix process-group
//! isolation and OS process-tree termination.

use std::path::{Path, PathBuf};

use super::parsing_and_guards::kill_target;
use super::types_and_gating::KillTarget;
use crate::plugin_manager::error::PluginError;

/// Forcibly terminates a plugin's entire process tree.
///
/// On Unix, the child is spawned as its own process group leader (see
/// `resolve_executable`), so signaling the negated PID targets the whole
/// group — including grandchildren (e.g. Python `multiprocessing` workers
/// or OpenCV thread pools) that would otherwise survive as orphaned
/// zombies if only the direct child PID were signaled. On Windows,
/// `taskkill /T` already walks the process tree.
///
/// # Purity
/// Impure OS process-control side effect: reads `/proc`, emits `eprintln!`,
/// and sends `SIGKILL` (Unix) or spawns `taskkill` (Windows).
pub(crate) fn kill_process_tree(pid: u32) {
    match kill_target(pid, process_group_of(pid), std::process::id()) {
        KillTarget::Refuse(reason) => {
            eprintln!("plugin cancel: refusing to signal pid {pid} ({reason})");
        }
        KillTarget::Process => {
            eprintln!("plugin cancel: SIGKILL pid {pid}");
            send_sigkill(pid, false);
        }
        KillTarget::Group => {
            eprintln!("plugin cancel: SIGKILL process group {pid}");
            send_sigkill(pid, true);
        }
    }
}

/// Force-kills `pid`, or its whole process group/tree when `whole_tree`.
///
/// # Purity
/// Impure OS side effect: `SIGKILL` on Unix, `taskkill` on Windows.
#[cfg(unix)]
fn send_sigkill(pid: u32, whole_tree: bool) {
    // A negative pid targets the whole group, which is safe only because
    // `kill_target` verified the child is its leader.
    let target = if whole_tree {
        -(pid as i32)
    } else {
        pid as i32
    };
    unsafe {
        libc::kill(target, libc::SIGKILL);
    }
}

/// Force-kills `pid`, or its whole process group/tree when `whole_tree`.
///
/// # Purity
/// Impure OS side effect: `SIGKILL` on Unix, `taskkill` on Windows.
#[cfg(windows)]
fn send_sigkill(pid: u32, whole_tree: bool) {
    let scope: &[&str] = if whole_tree { &["/F", "/T"] } else { &["/F"] };
    let _ = std::process::Command::new("taskkill")
        .args(scope)
        .args(["/PID", &pid.to_string()])
        .output();
}

/// Process group id read from `/proc/<pid>/stat`, when available.
///
/// # Purity
/// Impure OS/filesystem read of `/proc/<pid>/stat`.
#[cfg(unix)]
fn process_group_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Fields after the parenthesised command name: state ppid pgrp ...
    let after_comm = stat.rsplit_once(')')?.1;
    after_comm.split_whitespace().nth(2)?.parse().ok()
}

/// Non-Unix stub for process group lookup.
///
/// # Purity
/// Pure constant stub returning `None` on non-Unix targets.
#[cfg(not(unix))]
fn process_group_of(_pid: u32) -> Option<u32> {
    None
}

/// Error text for a binary plugin whose entrypoint file does not exist.
///
/// Says how to fix it, because "unhealthy" alone leaves a new user stuck: a `.zip`
/// plugin may have been packed without the binary for this system.
///
/// # Purity
/// Pure string formatting.
pub(crate) fn missing_binary_message(bin_path: &Path) -> String {
    format!(
        "Plugin binary not found: {bin_path:?}. A plugin installed from a .zip \
         must contain its binary for this system ({os}/{arch}). When packaging from \
         a source checkout, run `npm run plugins:build` before `npm run plugins:pack`.",
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
    )
}

/// Program and leading arguments needed to start a plugin entrypoint.
struct PluginProgram {
    program: PathBuf,
    leading_args: Vec<PathBuf>,
}

impl PluginProgram {
    fn into_command(self) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(self.program);
        command.args(self.leading_args);
        command
    }
}

/// Interpreter and script for a Python plugin; prefers the plugin's own venv.
///
/// # Purity
/// Impure: probes the venv and the script on disk.
fn python_program(plugin_dir: &Path, entrypoint: &str) -> Result<PluginProgram, PluginError> {
    let venv_python = if cfg!(windows) {
        plugin_dir.join(".venv").join("Scripts").join("python.exe")
    } else {
        plugin_dir.join(".venv").join("bin").join("python")
    };

    let interpreter = if venv_python.exists() {
        venv_python
    } else if cfg!(windows) {
        PathBuf::from("python")
    } else {
        PathBuf::from("python3")
    };

    let script_path = plugin_dir.join(entrypoint);
    if !script_path.exists() {
        return Err(PluginError::SpawnFailed(format!(
            "Plugin Python entrypoint script not found: {:?}",
            script_path
        )));
    }

    Ok(PluginProgram {
        program: interpreter,
        leading_args: vec![script_path],
    })
}

/// Executable path of a binary plugin; on Windows an `.exe` sibling wins when
/// the entrypoint has no extension.
///
/// # Purity
/// Impure: probes the candidate paths on disk.
fn binary_program(plugin_dir: &Path, entrypoint: &str) -> Result<PluginProgram, PluginError> {
    let plain = plugin_dir.join(entrypoint);
    let exe_candidate = (cfg!(windows) && !entrypoint.ends_with(".exe"))
        .then(|| plugin_dir.join(format!("{}.exe", entrypoint)))
        .filter(|candidate| candidate.exists());
    let bin_path = exe_candidate.unwrap_or(plain);

    if !bin_path.exists() {
        return Err(PluginError::SpawnFailed(missing_binary_message(&bin_path)));
    }

    Ok(PluginProgram {
        program: bin_path,
        leading_args: Vec::new(),
    })
}

/// Builds a cross-platform `tokio::process::Command` for a Python or native binary plugin
/// entrypoint with piped stdout/stderr, working directory `plugin_dir`, and Unix
/// process-group isolation (`process_group(0)`).
///
/// # Purity
/// Impure filesystem/process helper: resolves absolute paths and probes entrypoint existence
/// synchronously on disk. Intended to be called inside `tokio::task::spawn_blocking` from
/// async callers.
pub(crate) fn build_plugin_command(
    plugin_dir: &Path,
    entrypoint: &str,
    runtime_type: &str,
    args: &[&std::ffi::OsStr],
) -> Result<tokio::process::Command, PluginError> {
    // Absolute paths only: spawning a relative program together with a
    // relative `current_dir` resolves the program against the child's cwd.
    let absolute_dir = std::path::absolute(plugin_dir).unwrap_or_else(|_| plugin_dir.to_path_buf());
    let plugin_dir = absolute_dir.as_path();

    let program = match runtime_type {
        "python" => python_program(plugin_dir, entrypoint)?,
        "binary" => binary_program(plugin_dir, entrypoint)?,
        other => {
            return Err(PluginError::SpawnFailed(format!(
                "Unsupported runtime type: '{}'",
                other
            )));
        }
    };

    // `Command`'s builder methods take `&mut self`, so the one binding below
    // is the only mutation left in this function.
    let mut cmd = program.into_command();
    cmd.args(args)
        .current_dir(plugin_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(unix)]
    {
        // Make the child its own process group leader so kill_process_tree()
        // can signal the whole group (covers grandchild workers) instead of
        // only this direct PID.
        cmd.process_group(0);
    }
    Ok(cmd)
}

/// Prepares the cross-platform Tokio process command for plugin execution (`--input <payload> --output <result>`).
///
/// # Purity
/// Impure synchronous filesystem I/O: resolves absolute paths and checks entrypoint existence on disk
/// (callers inside async contexts should offload via `tokio::task::spawn_blocking`).
pub(super) fn resolve_executable(
    plugin_dir: &Path,
    entrypoint: &str,
    runtime_type: &str,
    payload_path: &Path,
    result_path: &Path,
) -> Result<tokio::process::Command, PluginError> {
    build_plugin_command(
        plugin_dir,
        entrypoint,
        runtime_type,
        &[
            std::ffi::OsStr::new("--input"),
            payload_path.as_os_str(),
            std::ffi::OsStr::new("--output"),
            result_path.as_os_str(),
        ],
    )
}
