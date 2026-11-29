//! Fast native actions, delegated component spawning, OS terminal execution, and desktop shortcuts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ap::bridge::run_update_settings;
#[cfg(target_os = "linux")]
use crate::ap::discovery::find_on_path;
use crate::ap::{ApInstall, ComponentEntry, InstallMode};

/// Classifies a component's launch path so the UI can dispatch native fast-paths directly via `Tx`
/// (e.g., `tx.open_url`, `tx.open_path`, `tx.open_file`) or delegate to subprocesses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeAction {
    OpenHostYaml,
    BrowseFiles,
    OpenUrl(&'static str),
    OpenPatchDialog,
    InstallApWorldDialog,
}

pub fn classify_native_action(component: &ComponentEntry) -> Option<NativeAction> {
    match component.display_name.as_str() {
        "Open host.yaml" => Some(NativeAction::OpenHostYaml),
        "Browse Files" => Some(NativeAction::BrowseFiles),
        "Archipelago Website" => Some(NativeAction::OpenUrl("https://archipelago.gg/")),
        "Discord Server" => Some(NativeAction::OpenUrl("https://discord.gg/8Z65BR2")),
        "Unrated/18+ Discord Server" => Some(NativeAction::OpenUrl("https://discord.gg/fqvNCCRsu4")),
        "Open Patch" => Some(NativeAction::OpenPatchDialog),
        "Install APWorld" => Some(NativeAction::InstallApWorldDialog),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchOutcome {
    pub toast_message: String,
}

/// Ensures `host.yaml` exists in `install.user_path` (running `--update_settings` only if missing)
/// and returns its path so the caller can open it via OS editor.
pub fn ensure_host_yaml_path(install: &ApInstall) -> Result<PathBuf, String> {
    let host_yaml = install.user_path.join("host.yaml");
    if host_yaml.is_file() {
        return Ok(host_yaml);
    }
    let _ = run_update_settings(install);
    if host_yaml.is_file() {
        Ok(host_yaml)
    } else {
        Err(format!("host.yaml not found at '{}'", host_yaml.display()))
    }
}

/// Opens a file or folder with the OS default handler (for CLI mode without a Rune `Tx`).
pub fn open_path_os(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        cmd.arg(path);
        spawn_detached(&mut cmd)
    }
    #[cfg(target_os = "linux")]
    {
        let opener = find_on_path("xdg-open")
            .or_else(|| find_on_path("gnome-open"))
            .or_else(|| find_on_path("kde-open"))
            .ok_or_else(|| "No OS file opener found (xdg-open/gnome-open/kde-open)".to_owned())?;
        let mut cmd = Command::new(opener);
        cmd.env_remove("LD_LIBRARY_PATH").arg(path);
        spawn_detached(&mut cmd)
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", ""]).arg(path);
        spawn_detached(&mut cmd)
    }
}

/// Opens a URL in the default browser (for CLI mode without a Rune `Tx`).
pub fn open_url_os(url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("open");
        cmd.arg(url);
        spawn_detached(&mut cmd)
    }
    #[cfg(target_os = "linux")]
    {
        let opener = find_on_path("xdg-open")
            .ok_or_else(|| "xdg-open not found".to_owned())?;
        let mut cmd = Command::new(opener);
        cmd.env_remove("LD_LIBRARY_PATH").arg(url);
        spawn_detached(&mut cmd)
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", url]);
        spawn_detached(&mut cmd)
    }
}

/// Resolves the command vector `[program, args...]` for executing `component` with extra `args`.
pub fn build_component_command(
    install: &ApInstall,
    component: &ComponentEntry,
    extra_args: &[String],
) -> Result<(Vec<String>, Option<PathBuf>), String> {
    match install.mode {
        InstallMode::Frozen => {
            // Standalone frozen executable when present and not func-only
            if let Some(frozen_name) = &component.frozen_name {
                let exe_name = if cfg!(target_os = "windows") {
                    format!("{frozen_name}.exe")
                } else {
                    frozen_name.clone()
                };
                let direct = install.root.join(&exe_name);
                let mac_direct = install.root.join("Contents").join("MacOS").join(&exe_name);
                let found = if direct.is_file() {
                    Some(direct)
                } else if mac_direct.is_file() {
                    Some(mac_direct)
                } else {
                    None
                };
                if let Some(exe) = found {
                    let mut argv = vec![exe.to_string_lossy().into_owned()];
                    argv.extend(extra_args.iter().cloned());
                    return Ok((argv, Some(install.root.clone())));
                }
            }
            // Fallback to ArchipelagoLauncher "<display_name>" [args...]
            let launcher = install
                .launcher_executable()
                .ok_or_else(|| "ArchipelagoLauncher executable not found".to_owned())?;
            let mut argv = vec![
                launcher.to_string_lossy().into_owned(),
                component.display_name.clone(),
            ];
            if !extra_args.is_empty() {
                argv.push("--".to_owned());
                argv.extend(extra_args.iter().cloned());
            }
            Ok((argv, Some(install.root.clone())))
        }
        InstallMode::AppImage => {
            let launcher = install
                .launcher_executable()
                .ok_or_else(|| "Archipelago AppImage not found".to_owned())?;
            let mut argv = vec![
                launcher.to_string_lossy().into_owned(),
                component.display_name.clone(),
            ];
            if !extra_args.is_empty() {
                argv.push("--".to_owned());
                argv.extend(extra_args.iter().cloned());
            }
            Ok((argv, None))
        }
        InstallMode::Source => {
            let py = install
                .python_exe
                .as_ref()
                .ok_or_else(|| "No Python interpreter configured for source Archipelago install".to_owned())?;
            // Direct script launch when script_name exists and has no custom func
            if !component.has_func {
                if let Some(script_name) = &component.script_name {
                    let script_path = install.root.join(format!("{script_name}.py"));
                    if script_path.is_file() {
                        let mut argv = vec![
                            py.to_string_lossy().into_owned(),
                            script_path.to_string_lossy().into_owned(),
                        ];
                        argv.extend(extra_args.iter().cloned());
                        return Ok((argv, Some(install.root.clone())));
                    }
                }
            }
            let launcher_py = install.root.join("Launcher.py");
            let mut argv = vec![
                py.to_string_lossy().into_owned(),
                launcher_py.to_string_lossy().into_owned(),
                component.display_name.clone(),
            ];
            if !extra_args.is_empty() {
                argv.push("--".to_owned());
                argv.extend(extra_args.iter().cloned());
            }
            Ok((argv, Some(install.root.clone())))
        }
    }
}

/// Launches a component process (in an OS terminal if `component.cli == true`, detached otherwise).
pub fn launch_component(
    install: &ApInstall,
    component: &ComponentEntry,
    extra_args: &[String],
) -> Result<LaunchOutcome, String> {
    let (argv, cwd) = build_component_command(install, component, extra_args)?;
    let opened_terminal = if component.cli {
        run_in_terminal(&argv, cwd.as_deref())
    } else {
        false
    };

    if !opened_terminal {
        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        if let Some(dir) = &cwd {
            cmd.current_dir(dir);
        }
        #[cfg(target_os = "linux")]
        cmd.env_remove("LD_LIBRARY_PATH");
        spawn_detached(&mut cmd)?;
    }

    let toast_message = if component.cli && !opened_terminal {
        "Running in the background...".to_owned()
    } else {
        "Opening in a new window...".to_owned()
    };
    Ok(LaunchOutcome { toast_message })
}

/// Delegates an unidentified file to AP's own `Launcher` when custom file identifiers are present.
pub fn launch_unidentified_file_fallback(
    install: &ApInstall,
    file_path: &Path,
) -> Result<LaunchOutcome, String> {
    let arg = file_path.to_string_lossy().into_owned();
    let mut cmd = match install.mode {
        InstallMode::Source => {
            let py = install
                .python_exe
                .as_ref()
                .ok_or_else(|| "No Python interpreter found".to_owned())?;
            let mut c = Command::new(py);
            c.current_dir(&install.root)
                .arg(install.root.join("Launcher.py"))
                .arg(&arg);
            c
        }
        InstallMode::Frozen | InstallMode::AppImage => {
            let exe = install
                .launcher_executable()
                .ok_or_else(|| "ArchipelagoLauncher executable not found".to_owned())?;
            let mut c = Command::new(exe);
            if install.mode == InstallMode::Frozen {
                c.current_dir(&install.root);
            }
            c.arg(&arg);
            c
        }
    };
    #[cfg(target_os = "linux")]
    cmd.env_remove("LD_LIBRARY_PATH");
    spawn_detached(&mut cmd)?;
    Ok(LaunchOutcome {
        toast_message: "Opening in a new window...".to_owned(),
    })
}

/// Runs `argv` in a new OS terminal window (parity with `Utils.run_in_terminal`).
fn run_in_terminal(argv: &[String], cwd: Option<&Path>) -> bool {
    if argv.is_empty() {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "Running Archipelago"]);
        cmd.args(argv);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        return spawn_detached(&mut cmd).is_ok();
    }
    #[cfg(target_os = "macos")]
    {
        // Write a tiny temporary .command launcher or invoke Terminal via osascript/open
        let shell_line = build_shell_command(argv, cwd);
        let script_path = std::env::temp_dir().join(format!(
            "ap-rune-term-{}.command",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let script = format!("#!/bin/sh\n{shell_line}\n");
        if fs::write(&script_path, script).is_ok() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755));
            let mut cmd = Command::new("open");
            cmd.args(["-a", "Terminal"]).arg(&script_path);
            return spawn_detached(&mut cmd).is_ok();
        }
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        let legacy = ["x-terminal-emulator", "konsole", "alacritty", "kitty"];
        let modern = ["gnome-terminal", "cosmic-term", "ptyxis"];
        let found = legacy
            .iter()
            .chain(modern.iter())
            .chain(std::iter::once(&"xterm"))
            .find_map(|name| find_on_path(name).map(|p| (*name, p)));
        let Some((name, term_path)) = found else {
            return false;
        };
        let shell_line = build_shell_command(argv, cwd);
        let mut cmd = Command::new(term_path);
        cmd.env_remove("LD_LIBRARY_PATH");
        if modern.contains(&name) {
            cmd.args(["--", "sh", "-c", &shell_line]);
        } else {
            cmd.args(["-e", "sh", "-c", &shell_line]);
        }
        return spawn_detached(&mut cmd).is_ok();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (argv, cwd);
        false
    }
}

fn spawn_detached(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to launch process: {e}"))
}

#[cfg(unix)]
fn build_shell_command(argv: &[String], cwd: Option<&Path>) -> String {
    let mut parts = Vec::new();
    if let Some(dir) = cwd {
        parts.push(format!("cd {} &&", shell_quote(&dir.to_string_lossy())));
    }
    for a in argv {
        parts.push(shell_quote(a));
    }
    parts.join(" ")
}

#[cfg(unix)]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r#"'\''"#))
}

/// Creates a cross-platform Desktop shortcut pointing to the Rune launcher binary with `"<display_name>"`.
pub fn create_desktop_shortcut(
    component: &ComponentEntry,
    launcher_bin: &Path,
) -> Result<PathBuf, String> {
    let desktop = dirs::desktop_dir()
        .ok_or_else(|| "Could not locate Desktop directory".to_owned())?;
    create_desktop_shortcut_in(&desktop, component, launcher_bin)
}

pub fn create_desktop_shortcut_in(
    desktop_dir: &Path,
    component: &ComponentEntry,
    launcher_bin: &Path,
) -> Result<PathBuf, String> {
    fs::create_dir_all(desktop_dir)
        .map_err(|e| format!("Failed to create desktop dir '{}': {e}", desktop_dir.display()))?;
    let safe_name = sanitize_filename(&format!("Archipelago {}", component.display_name));

    #[cfg(target_os = "macos")]
    {
        let path = desktop_dir.join(format!("{safe_name}.command"));
        let content = format!(
            "#!/bin/sh\nexec {} {}\n",
            shell_quote(&launcher_bin.to_string_lossy()),
            shell_quote(&component.display_name)
        );
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write shortcut '{}': {e}", path.display()))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to chmod shortcut '{}': {e}", path.display()))?;
        Ok(path)
    }

    #[cfg(target_os = "linux")]
    {
        let path = desktop_dir.join(format!("{safe_name}.desktop"));
        let icon_line = component
            .icon_path
            .as_ref()
            .map(|p| format!("Icon={}\n", p.display()))
            .unwrap_or_default();
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=Archipelago {}\nExec=\"{}\" \"{}\"\n{}Terminal={}\n",
            component.display_name,
            launcher_bin.display(),
            component.display_name,
            icon_line,
            if component.cli { "true" } else { "false" }
        );
        fs::write(&path, content)
            .map_err(|e| format!("Failed to write shortcut '{}': {e}", path.display()))?;
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to chmod shortcut '{}': {e}", path.display()))?;
        Ok(path)
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let path = desktop_dir.join(format!("{safe_name}.lnk"));
        let ps = format!(
            "$s=(New-Object -COM WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Arguments='\"{}\"';$s.Save()",
            path.display().to_string().replace('\'', "''"),
            launcher_bin.display().to_string().replace('\'', "''"),
            component.display_name.replace('\'', "''"),
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| format!("Failed to invoke PowerShell for shortcut: {e}"))?;
        if !status.success() {
            return Err("PowerShell failed to create Windows shortcut".to_owned());
        }
        Ok(path)
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ap::ComponentType;

    #[test]
    fn creates_desktop_shortcut_in_temp_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let comp = ComponentEntry {
            display_name: "Text Client".into(),
            description: "Connect".into(),
            component_type: ComponentType::Client,
            script_name: Some("CommonClient".into()),
            frozen_name: Some("ArchipelagoTextClient".into()),
            cli: false,
            icon_key: "icon".into(),
            icon_path: None,
            game_name: None,
            supports_uri: false,
            suffixes: vec![],
            has_custom_file_identifier: false,
            has_func: true,
        };
        let bin = if cfg!(target_os = "windows") {
            Path::new(r"C:\Program Files\ArchipelagoRune\archipelago-rune-launcher.exe")
        } else {
            Path::new("/usr/local/bin/archipelago-rune-launcher")
        };
        let created = create_desktop_shortcut_in(tmp.path(), &comp, bin).unwrap();
        assert!(created.is_file());
        #[cfg(target_os = "windows")]
        {
            assert_eq!(created.extension().and_then(|e| e.to_str()), Some("lnk"));
            let bytes = fs::read(&created).unwrap();
            assert!(!bytes.is_empty());
            // Windows .lnk files store arguments in UTF-16LE (or ANSI); check for either encoding
            let needle_utf16: Vec<u8> = "Text Client"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect();
            let has_utf16 = bytes.windows(needle_utf16.len()).any(|w| w == needle_utf16.as_slice());
            let has_ascii = bytes.windows(b"Text Client".len()).any(|w| w == b"Text Client");
            assert!(has_utf16 || has_ascii, "expected .lnk to contain 'Text Client'");
        }
        #[cfg(not(target_os = "windows"))]
        {
            let text = fs::read_to_string(&created).unwrap();
            assert!(text.contains("Text Client"));
        }
    }
}
