//! Multiworld generation, single-YAML validation dry-run, and output archive discovery.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ap::launch::build_component_command;
use crate::ap::options::safe_yaml_filename;
use crate::ap::{ApInstall, ComponentEntry, ComponentType};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateConfig {
    pub selected_yamls: Vec<PathBuf>,
    pub seed: String,
    /// Archipelago spoiler level: 0 (None), 1 (Settings only), 2 (Playthrough), 3 (Full).
    pub spoiler: u8,
    pub race: bool,
    pub skip_prog_balancing: bool,
}

impl Default for GenerateConfig {
    fn default() -> Self {
        Self {
            selected_yamls: Vec::new(),
            seed: String::new(),
            spoiler: 3,
            race: false,
            skip_prog_balancing: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputZipEntry {
    pub path: PathBuf,
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_unix: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YamlRollResult {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub summary: String,
    pub log: String,
}

#[derive(Debug)]
pub enum GenerateEvent {
    Line(String),
    Finished {
        success: bool,
        exit_code: Option<i32>,
        output_zip: Option<PathBuf>,
        error: Option<String>,
    },
}

/// Synthetic `Generate` component descriptor used when building CLI commands.
pub fn generate_component_entry() -> ComponentEntry {
    ComponentEntry {
        display_name: "Generate".to_owned(),
        description: "Generate a multiworld with the YAMLs in the players folder.".to_owned(),
        component_type: ComponentType::Tool,
        script_name: Some("Generate".to_owned()),
        frozen_name: Some("ArchipelagoGenerate".to_owned()),
        cli: true,
        icon_key: "icon".to_owned(),
        icon_path: None,
        game_name: None,
        supports_uri: false,
        suffixes: Vec::new(),
        has_custom_file_identifier: false,
        has_func: false,
    }
}

/// Synthetic `MultiServer` component descriptor used when hosting a generated `.zip`.
pub fn multiserver_component_entry() -> ComponentEntry {
    ComponentEntry {
        display_name: "Host".to_owned(),
        description: "Host a generated multiworld on your computer.".to_owned(),
        component_type: ComponentType::Tool,
        script_name: Some("MultiServer".to_owned()),
        frozen_name: Some("ArchipelagoServer".to_owned()),
        cli: true,
        icon_key: "icon".to_owned(),
        icon_path: None,
        game_name: None,
        supports_uri: false,
        suffixes: vec![".archipelago".to_owned(), ".zip".to_owned()],
        has_custom_file_identifier: false,
        has_func: false,
    }
}

/// Builds the CLI argument list for Archipelago's `Generate` given a staged players dir and output dir.
pub fn build_generate_args(
    cfg: &GenerateConfig,
    staged_players_dir: &Path,
    output_dir: &Path,
) -> Vec<String> {
    let mut args = vec![
        "--player_files_path".to_owned(),
        staged_players_dir.to_string_lossy().into_owned(),
        "--outputpath".to_owned(),
        output_dir.to_string_lossy().into_owned(),
        "--spoiler".to_owned(),
        cfg.spoiler.min(3).to_string(),
    ];
    let seed = cfg.seed.trim();
    if !seed.is_empty() {
        args.push("--seed".to_owned());
        args.push(seed.to_owned());
    }
    if cfg.race {
        args.push("--race".to_owned());
    }
    if cfg.skip_prog_balancing {
        args.push("--skip_prog_balancing".to_owned());
    }
    args
}

/// Lists generated `.zip` archives in `<user_path>/output/`, sorted newest first.
pub fn list_output_zips(user_path: &Path) -> Vec<OutputZipEntry> {
    let output_dir = user_path.join("output");
    let Ok(entries) = fs::read_dir(&output_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_zip = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"));
        if !is_zip {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let modified_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("output.zip")
            .to_owned();
        out.push(OutputZipEntry {
            path,
            file_name,
            size_bytes: meta.len(),
            modified_unix,
        });
    }
    out.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| a.file_name.cmp(&b.file_name))
    });
    out
}

/// Formats a byte count into a short human-readable string (e.g. `142 KB`, `1.8 MB`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{} KB", (bytes + 512) / 1024)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Extracts a generated `.zip` path from Archipelago's `Generate` log output if present.
pub fn parse_output_zip_from_log(log: &str, output_dir: &Path) -> Option<PathBuf> {
    for line in log.lines().rev() {
        // Common AP line: "Creating final archive at C:\...\output\AP_12345.zip"
        if let Some(idx) = line.find("Creating final archive at ") {
            let rest = line[idx + "Creating final archive at ".len()..].trim();
            let candidate = PathBuf::from(rest);
            if candidate.is_file() {
                return Some(candidate);
            }
            if let Some(fname) = candidate.file_name() {
                let joined = output_dir.join(fname);
                if joined.is_file() {
                    return Some(joined);
                }
            }
        }
        // Fallback: any token ending with .zip
        for tok in line.split_whitespace().rev() {
            let trimmed = tok.trim_matches(|c| matches!(c, '"' | '\'' | ',' | '.'));
            if trimmed.to_ascii_lowercase().ends_with(".zip") {
                let candidate = PathBuf::from(trimmed);
                if candidate.is_file() {
                    return Some(candidate);
                }
                if let Some(fname) = candidate.file_name() {
                    let joined = output_dir.join(fname);
                    if joined.is_file() {
                        return Some(joined);
                    }
                }
            }
        }
    }
    None
}

fn unique_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create temp directory: {e}"))?;
    Ok(dir)
}

fn is_noisy_atexit_line(line: &str) -> bool {
    let t = line.trim();
    t.eq_ignore_ascii_case("press enter to close.")
        || t.starts_with("Exception ignored in atexit callback <built-in function input>")
        || t == "EOFError: EOF when reading a line"
}

fn configure_hidden_command(argv: &[String], cwd: Option<&Path>) -> Command {
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(target_os = "linux")]
    cmd.env_remove("LD_LIBRARY_PATH");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Runs a single-YAML test roll using Archipelago's `Generate --skip_output --multi 1`.
///
/// Writes `yaml_content` into a clean temporary `Players/` directory so existing player YAMLs
/// are untouched, executes `Generate` with `--skip_output`, captures stdout/stderr, and cleans up.
pub fn run_yaml_validation_roll(
    install: &ApInstall,
    player_name: &str,
    yaml_content: &str,
) -> YamlRollResult {
    let tmp = match unique_temp_dir("ap_rune_validate") {
        Ok(d) => d,
        Err(e) => {
            return YamlRollResult {
                success: false,
                exit_code: None,
                summary: e.clone(),
                log: e,
            };
        }
    };
    let players_dir = tmp.join("Players");
    let output_dir = tmp.join("output");
    if let Err(e) = fs::create_dir_all(&players_dir).and_then(|_| fs::create_dir_all(&output_dir)) {
        let _ = fs::remove_dir_all(&tmp);
        let msg = format!("Failed to prepare temporary validation folders: {e}");
        return YamlRollResult {
            success: false,
            exit_code: None,
            summary: msg.clone(),
            log: msg,
        };
    }

    let yaml_file = players_dir.join(safe_yaml_filename(player_name));
    if let Err(e) = fs::write(&yaml_file, yaml_content) {
        let _ = fs::remove_dir_all(&tmp);
        let msg = format!("Failed to write temporary YAML: {e}");
        return YamlRollResult {
            success: false,
            exit_code: None,
            summary: msg.clone(),
            log: msg,
        };
    }

    let args = vec![
        "--player_files_path".to_owned(),
        players_dir.to_string_lossy().into_owned(),
        "--outputpath".to_owned(),
        output_dir.to_string_lossy().into_owned(),
        "--multi".to_owned(),
        "1".to_owned(),
        "--spoiler".to_owned(),
        "0".to_owned(),
        "--skip_output".to_owned(),
    ];

    let comp = generate_component_entry();
    let (argv, cwd) = match build_component_command(install, &comp, &args) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            return YamlRollResult {
                success: false,
                exit_code: None,
                summary: e.clone(),
                log: e,
            };
        }
    };

    let mut cmd = configure_hidden_command(&argv, cwd.as_deref());
    let output = cmd.output();
    let _ = fs::remove_dir_all(&tmp);

    match output {
        Ok(out) => {
            let mut combined = String::new();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            if !stdout.is_empty() {
                combined.push_str(&stdout);
            }
            if !stderr.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&stderr);
            }
            // Strip Archipelago's "Press enter to close." prompt and atexit EOFError noise.
            let cleaned_lines: Vec<&str> = combined
                .lines()
                .filter(|l| !is_noisy_atexit_line(l))
                .collect();
            let log = cleaned_lines.join("\n").trim().to_owned();
            let exit_code = out.status.code();
            let success = out.status.success();
            let summary = if success {
                "Test roll succeeded with Archipelago Generate!".to_owned()
            } else {
                cleaned_lines
                    .iter()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| (*l).trim().to_owned())
                    .unwrap_or_else(|| {
                        format!(
                            "Generate exited with status {}.",
                            exit_code.map_or_else(|| "unknown".into(), |c| c.to_string())
                        )
                    })
            };
            YamlRollResult {
                success,
                exit_code,
                summary,
                log,
            }
        }
        Err(e) => {
            let msg = format!("Failed to start Archipelago Generate: {e}");
            YamlRollResult {
                success: false,
                exit_code: None,
                summary: msg.clone(),
                log: msg,
            }
        }
    }
}

/// Spawns a background `Generate` process for the selected YAML files, streaming stdout/stderr
/// lines to `tx` and waking the UI via `waker`. Returns a cancellation flag that, when set to
/// `true`, terminates the running process.
pub fn spawn_generate_job(
    install: ApInstall,
    cfg: GenerateConfig,
    tx: mpsc::Sender<GenerateEvent>,
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<Arc<AtomicBool>, String> {
    if cfg.selected_yamls.is_empty() {
        return Err("Select at least one player YAML to generate.".to_owned());
    }

    let staging_dir = unique_temp_dir("ap_rune_gen_players")?;
    for (idx, src) in cfg.selected_yamls.iter().enumerate() {
        let fname = src
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("player_{idx}.yaml"));
        let mut dst = staging_dir.join(&fname);
        if dst.exists() {
            dst = staging_dir.join(format!("{idx}_{fname}"));
        }
        fs::copy(src, &dst).map_err(|e| {
            let _ = fs::remove_dir_all(&staging_dir);
            format!("Failed to stage '{}': {e}", src.display())
        })?;
    }

    let output_dir = install.user_path.join("output");
    let _ = fs::create_dir_all(&output_dir);
    let before_zips: std::collections::BTreeSet<PathBuf> = list_output_zips(&install.user_path)
        .into_iter()
        .map(|z| z.path)
        .collect();

    let args = build_generate_args(&cfg, &staging_dir, &output_dir);
    let comp = generate_component_entry();
    let (argv, cwd) = match build_component_command(&install, &comp, &args) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(e);
        }
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_bg = Arc::clone(&cancel);

    std::thread::spawn(move || {
        let wake = || {
            if let Some(ref w) = waker {
                w();
            }
        };

        let mut cmd = configure_hidden_command(&argv, cwd.as_deref());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_dir_all(&staging_dir);
                let _ = tx.send(GenerateEvent::Finished {
                    success: false,
                    exit_code: None,
                    output_zip: None,
                    error: Some(format!("Failed to launch Generate: {e}")),
                });
                wake();
                return;
            }
        };

        let (line_tx, line_rx) = mpsc::channel::<String>();
        let stdout_handle = child.stdout.take().map(|out| {
            let ltx = line_tx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(out);
                for line in reader.lines().map_while(Result::ok) {
                    let _ = ltx.send(line);
                }
            })
        });
        let stderr_handle = child.stderr.take().map(|err| {
            let ltx = line_tx.clone();
            std::thread::spawn(move || {
                let reader = BufReader::new(err);
                for line in reader.lines().map_while(Result::ok) {
                    let _ = ltx.send(line);
                }
            })
        });
        drop(line_tx);

        let mut full_log = String::new();
        let mut was_cancelled = false;

        loop {
            while let Ok(line) = line_rx.try_recv() {
                if is_noisy_atexit_line(&line) {
                    continue;
                }
                full_log.push_str(&line);
                full_log.push('\n');
                let _ = tx.send(GenerateEvent::Line(line));
                wake();
            }

            if cancel_bg.load(Ordering::Relaxed) {
                was_cancelled = true;
                let _ = child.kill();
            }

            match child.try_wait() {
                Ok(Some(status)) => {
                    if let Some(h) = stdout_handle {
                        let _ = h.join();
                    }
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    while let Ok(line) = line_rx.try_recv() {
                        if is_noisy_atexit_line(&line) {
                            continue;
                        }
                        full_log.push_str(&line);
                        full_log.push('\n');
                        let _ = tx.send(GenerateEvent::Line(line));
                    }

                    let _ = fs::remove_dir_all(&staging_dir);

                    let success = !was_cancelled && status.success();
                    let output_zip = if success {
                        parse_output_zip_from_log(&full_log, &output_dir).or_else(|| {
                            list_output_zips(&install.user_path)
                                .into_iter()
                                .find(|z| !before_zips.contains(&z.path))
                                .map(|z| z.path)
                        })
                    } else {
                        None
                    };
                    let error = if was_cancelled {
                        Some("Generation cancelled.".to_owned())
                    } else if !success {
                        Some(format!(
                            "Generate exited with code {}.",
                            status.code().map_or_else(|| "unknown".into(), |c| c.to_string())
                        ))
                    } else {
                        None
                    };

                    let _ = tx.send(GenerateEvent::Finished {
                        success,
                        exit_code: status.code(),
                        output_zip,
                        error,
                    });
                    wake();
                    return;
                }
                Ok(None) => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => {
                    let _ = fs::remove_dir_all(&staging_dir);
                    let _ = tx.send(GenerateEvent::Finished {
                        success: false,
                        exit_code: None,
                        output_zip: None,
                        error: Some(format!("Error waiting for Generate: {e}")),
                    });
                    wake();
                    return;
                }
            }
        }
    });

    Ok(cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_generate_args_with_all_flags() {
        let cfg = GenerateConfig {
            selected_yamls: vec![PathBuf::from("Link.yaml")],
            seed: "424242".to_owned(),
            spoiler: 2,
            race: true,
            skip_prog_balancing: true,
        };
        let args = build_generate_args(&cfg, Path::new("/tmp/players"), Path::new("/tmp/out"));
        assert!(args.windows(2).any(|w| w == ["--player_files_path", "/tmp/players"]));
        assert!(args.windows(2).any(|w| w == ["--outputpath", "/tmp/out"]));
        assert!(args.windows(2).any(|w| w == ["--spoiler", "2"]));
        assert!(args.windows(2).any(|w| w == ["--seed", "424242"]));
        assert!(args.iter().any(|a| a == "--race"));
        assert!(args.iter().any(|a| a == "--skip_prog_balancing"));
    }

    #[test]
    fn lists_output_zips_and_parses_log_archive_path() {
        let tmp = tempfile::tempdir().unwrap();
        let out_dir = tmp.path().join("output");
        fs::create_dir_all(&out_dir).unwrap();
        let zip_a = out_dir.join("AP_11111.zip");
        let zip_b = out_dir.join("AP_22222.zip");
        fs::write(&zip_a, b"zip-a").unwrap();
        fs::write(&zip_b, b"zip-b-longer").unwrap();
        fs::write(out_dir.join("spoiler.txt"), b"ignore").unwrap();

        let listed = list_output_zips(tmp.path());
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().any(|z| z.file_name == "AP_11111.zip"));
        assert!(listed.iter().any(|z| z.file_name == "AP_22222.zip"));

        let log = format!(
            "Generating multiworld...\nCreating final archive at {}\nDone.\n",
            zip_b.display()
        );
        assert_eq!(parse_output_zip_from_log(&log, &out_dir), Some(zip_b));
    }
}
