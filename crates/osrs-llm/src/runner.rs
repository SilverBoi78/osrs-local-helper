//! Finding a model runner that's installed but not running, and starting it.
//!
//! Detection over HTTP only sees a runner whose server is already up. This
//! looks for the programs on disk instead, so the app can offer to start
//! one, and stop it again on exit if the app was the one that started it.
//!
//! - Ollama: `ollama serve`. Models load on the first request.
//! - LM Studio: `lms server start`, which also wakes LM Studio's background
//!   service. With just-in-time loading (on by default) models load on the
//!   first request; otherwise we load the configured one with `lms load`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;

use crate::{PRESETS, ServerKind, probe};

/// How long a runner gets to start answering after we start it. LM Studio
/// can take a while the first time its background service wakes up.
const START_TIMEOUT: Duration = Duration::from_secs(45);

/// A runner installed on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Runner {
    pub kind: ServerKind,
    pub label: String,
    /// Where its server answers once it's running.
    pub base_url: String,
    /// The program we run to start it.
    #[serde(skip)]
    pub program: PathBuf,
}

/// A runner this app started, so it can stop it again.
#[derive(Debug)]
pub enum Started {
    Ollama(Child),
    LmStudio { program: PathBuf },
}

#[derive(Debug, Error)]
pub enum StartError {
    #[error("{0} isn't installed")]
    NotInstalled(String),
    #[error("couldn't run {0}: {1}")]
    Spawn(String, #[source] std::io::Error),
    #[error("{0} didn't start: {1}")]
    Failed(String, String),
    #[error("{0} was started but isn't answering. Try opening it yourself")]
    Timeout(String),
}

/// The runners we know how to start, found in their usual install places.
pub fn find_installed() -> Vec<Runner> {
    let home = home_dir();
    let path = std::env::var_os("PATH");
    [ServerKind::Ollama, ServerKind::LmStudio]
        .into_iter()
        .filter_map(|kind| {
            let program = candidates(kind, home.as_deref(), path.as_ref())
                .into_iter()
                .find(|p| p.is_file())?;
            Some(runner(kind, program))
        })
        .collect()
}

/// The installed runner of one kind, if there is one.
pub fn find(kind: ServerKind) -> Option<Runner> {
    find_installed().into_iter().find(|r| r.kind == kind)
}

fn runner(kind: ServerKind, program: PathBuf) -> Runner {
    let base_url = PRESETS
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, url)| (*url).to_string())
        .unwrap_or_default();
    Runner {
        kind,
        label: kind.label().to_string(),
        base_url,
        program,
    }
}

fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from)
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Where each runner's program usually lives, most likely first. Desktop
/// apps on macOS get a bare PATH, so the usual folders are listed too.
fn candidates(kind: ServerKind, home: Option<&Path>, path: Option<&OsString>) -> Vec<PathBuf> {
    let on_path = |name: &str| -> Vec<PathBuf> {
        path.map(|p| {
            std::env::split_paths(p)
                .map(|dir| dir.join(exe(name)))
                .collect()
        })
        .unwrap_or_default()
    };
    let mut out = Vec::new();
    match kind {
        ServerKind::Ollama => {
            out.extend(on_path("ollama"));
            if cfg!(target_os = "macos") {
                out.push("/Applications/Ollama.app/Contents/Resources/ollama".into());
                if let Some(home) = home {
                    out.push(home.join("Applications/Ollama.app/Contents/Resources/ollama"));
                }
                out.push("/opt/homebrew/bin/ollama".into());
            }
            if cfg!(windows)
                && let Some(local) = std::env::var_os("LOCALAPPDATA")
            {
                out.push(PathBuf::from(local).join(r"Programs\Ollama\ollama.exe"));
            }
            out.push("/usr/local/bin/ollama".into());
            out.push("/usr/bin/ollama".into());
        }
        ServerKind::LmStudio => {
            if let Some(home) = home {
                out.push(home.join(".lmstudio").join("bin").join(exe("lms")));
            }
            out.extend(on_path("lms"));
        }
        ServerKind::LlamaCpp | ServerKind::Custom => {}
    }
    out
}

/// Start `runner` and wait until its server answers. Returns `None` when it
/// was already running, so the caller knows it doesn't own it. For LM
/// Studio, `model` is loaded if the server doesn't list it.
pub async fn start(
    http: &reqwest::Client,
    runner: &Runner,
    model: Option<&str>,
) -> Result<Option<Started>, StartError> {
    if probe(http, runner.kind, &runner.base_url).await.is_some() {
        return Ok(None);
    }
    let label = runner.label.clone();
    match runner.kind {
        ServerKind::Ollama => {
            let mut child = command(&runner.program)
                .arg("serve")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| StartError::Spawn(label.clone(), e))?;
            match wait_until_up(http, runner, Some(&mut child)).await {
                Ok(()) => Ok(Some(Started::Ollama(child))),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    Err(err)
                }
            }
        }
        ServerKind::LmStudio => {
            let program = runner.program.clone();
            lms(&program, &label, &["server", "start"]).await?;
            wait_until_up(http, runner, None).await?;
            if let Some(model) = model {
                let listed = probe(http, runner.kind, &runner.base_url)
                    .await
                    .is_some_and(|s| s.models.iter().any(|m| m == model));
                if !listed {
                    // Just-in-time loading is off; load it now. Chat still
                    // works with another model if this fails.
                    if let Err(err) = lms(&program, &label, &["load", model, "--yes"]).await {
                        tracing::warn!(error = %err, model, "couldn't load the model in LM Studio");
                    }
                }
            }
            Ok(Some(Started::LmStudio { program }))
        }
        ServerKind::LlamaCpp | ServerKind::Custom => Err(StartError::NotInstalled(label)),
    }
}

/// Stop a runner this app started. Blocking; meant for app exit.
pub fn stop(started: Started) {
    match started {
        Started::Ollama(mut child) => {
            let _ = child.kill();
            let _ = child.wait();
        }
        Started::LmStudio { program } => {
            for args in [&["unload", "--all"][..], &["server", "stop"][..]] {
                let _ = command(&program)
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }
}

/// Run an `lms` command to completion off the async threads.
async fn lms(program: &Path, label: &str, args: &[&str]) -> Result<(), StartError> {
    let mut cmd = command(program);
    cmd.args(args).stdin(Stdio::null());
    let label = label.to_string();
    let output = tokio::task::spawn_blocking(move || cmd.output())
        .await
        .map_err(|e| StartError::Failed(label.clone(), e.to_string()))?
        .map_err(|e| StartError::Spawn(label.clone(), e))?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let text = if text.trim().is_empty() {
        String::from_utf8_lossy(&output.stdout)
    } else {
        text
    };
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("it exited with an error");
    Err(StartError::Failed(label, last.trim().to_string()))
}

async fn wait_until_up(
    http: &reqwest::Client,
    runner: &Runner,
    mut child: Option<&mut Child>,
) -> Result<(), StartError> {
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        if probe(http, runner.kind, &runner.base_url).await.is_some() {
            return Ok(());
        }
        if let Some(child) = child.as_deref_mut()
            && let Ok(Some(status)) = child.try_wait()
        {
            return Err(StartError::Failed(
                runner.label.clone(),
                format!("it stopped right away ({status})"),
            ));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(StartError::Timeout(runner.label.clone()))
}

/// A command for a runner program: no console window on Windows, and none
/// of the variables the AppImage sets for its own bundled libraries.
fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(appdir) =
        std::env::var_os("APPDIR").filter(|_| std::env::var_os("APPIMAGE").is_some())
    {
        for (key, value) in appimage_cleanup(&appdir, std::env::vars_os()) {
            match value {
                Some(v) => cmd.env(key, v),
                None => cmd.env_remove(key),
            };
        }
    }
    cmd
}

/// Inside an AppImage, variables like `GTK_PATH` and `XDG_DATA_DIRS` point
/// into the image, which can break other programs (LM Studio is a GTK app
/// too). Drop those entries: `None` removes a variable, `Some` replaces it.
fn appimage_cleanup(
    appdir: &OsString,
    vars: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, Option<OsString>)> {
    let appdir = Path::new(appdir);
    let inside = |p: &Path| p.starts_with(appdir);
    let mut out = Vec::new();
    for (key, value) in vars {
        if key == "APPDIR" || key == "APPIMAGE" || key == "ARGV0" || key == "OWD" {
            out.push((key, None));
            continue;
        }
        let parts: Vec<PathBuf> = std::env::split_paths(&value).collect();
        if !parts.iter().any(|p| inside(p)) {
            continue;
        }
        let kept: Vec<PathBuf> = parts.into_iter().filter(|p| !inside(p)).collect();
        if kept.iter().all(|p| p.as_os_str().is_empty()) {
            out.push((key, None));
        } else {
            out.push((key, std::env::join_paths(kept).ok()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    #[test]
    fn lm_studio_is_found_in_its_home_folder() {
        let home = tempfile::tempdir().unwrap();
        let lms = home.path().join(".lmstudio").join("bin").join(exe("lms"));
        touch(&lms);
        let found = candidates(ServerKind::LmStudio, Some(home.path()), None)
            .into_iter()
            .find(|p| p.is_file());
        assert_eq!(found, Some(lms));
    }

    #[test]
    fn ollama_is_found_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let ollama = dir.path().join(exe("ollama"));
        touch(&ollama);
        let path = std::env::join_paths([dir.path()]).unwrap();
        let first = candidates(ServerKind::Ollama, None, Some(&path))
            .into_iter()
            .next();
        assert_eq!(first, Some(ollama));
    }

    #[test]
    fn runner_uses_the_preset_address() {
        let r = runner(ServerKind::LmStudio, "lms".into());
        assert_eq!(r.base_url, "http://localhost:1234/v1");
        assert_eq!(r.label, "LM Studio");
    }

    #[tokio::test]
    async fn already_running_is_left_alone() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"data":[]}"#))
            .mount(&server)
            .await;
        let r = Runner {
            kind: ServerKind::Ollama,
            label: "Ollama".into(),
            base_url: format!("{}/v1", server.uri()),
            // Would fail if we tried to run it.
            program: "/nonexistent/ollama".into(),
        };
        let started = start(&reqwest::Client::new(), &r, None).await.unwrap();
        assert!(started.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn appimage_entries_are_dropped() {
        let appdir = OsString::from("/tmp/.mount_osrs");
        let vars = [
            ("XDG_DATA_DIRS", "/tmp/.mount_osrs/usr/share:/usr/share"),
            ("GTK_PATH", "/tmp/.mount_osrs//usr/lib/gtk-3.0"),
            ("HOME", "/home/me"),
            ("APPIMAGE", "/home/me/app.AppImage"),
        ]
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let changes = appimage_cleanup(&appdir, vars.into_iter());
        assert_eq!(
            changes,
            vec![
                ("XDG_DATA_DIRS".into(), Some("/usr/share".into())),
                ("GTK_PATH".into(), None),
                ("APPIMAGE".into(), None),
            ]
        );
    }
}
