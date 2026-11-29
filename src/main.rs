#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use archipelago_rune_launcher::ap::apworld::install_apworld;
use archipelago_rune_launcher::ap::bridge::{run_discovery_with_options, run_update_settings};
use archipelago_rune_launcher::ap::cache::{
    default_cache_file, default_icons_dir, default_options_schema_file, invalidate_cache,
    load_cache, save_cache,
};
use archipelago_rune_launcher::ap::discovery::scan_installations;
use archipelago_rune_launcher::ap::launch::{
    NativeAction, classify_native_action, ensure_host_yaml_path, launch_component,
    launch_unidentified_file_fallback, open_path_os, open_url_os,
};
use archipelago_rune_launcher::ap::persistence::{default_state_file, load_launcher_config};
use archipelago_rune_launcher::ap::uri::{UriResolution, is_archipelago_uri, resolve_uri};
use archipelago_rune_launcher::ap::{
    ApInstall, ComponentEntry, has_any_custom_file_identifier, identify_target,
};
use archipelago_rune_launcher::ui;
use archipelago_rune_launcher::ui::state::LauncherState;
use clap::Parser;
use rune::{App, AppSpec};

#[derive(Debug, Parser)]
#[command(
    name = "archipelago-rune-launcher",
    about = "Fast, native GPU-rendered Archipelago Launcher built with Rune",
    trailing_var_arg = true
)]
struct Cli {
    /// Update host.yaml via Archipelago and exit.
    #[arg(long = "update_settings")]
    update_settings: bool,

    /// Explicitly specify the Archipelago installation root path.
    #[arg(long = "ap-path", value_name = "PATH")]
    ap_path: Option<PathBuf>,

    /// Force cache invalidation and re-index Archipelago worlds.
    #[arg(long = "refresh")]
    refresh: bool,

    /// Patch file, generated game, component name, or archipelago:// URL.
    #[arg(value_name = "Patch|Game|Component|url")]
    target: Option<String>,

    /// Additional arguments passed through to the launched component.
    #[arg(value_name = "ARGS")]
    passthrough: Vec<String>,
}

fn main() -> ExitCode {
    // Let Rune strip its own developer/tooling flags (--snap, --scene, --theme, --tree, etc.)
    // so CLI parsing stays 100% compatible with both Archipelago flags and Rune tooling!
    let extra = rune::extra_args();
    let mut argv = Vec::with_capacity(extra.len() + 1);
    argv.push("archipelago-rune-launcher".to_owned());
    argv.extend(extra.iter().cloned());

    let cli = match Cli::try_parse_from(&argv) {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return if e.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };

    // If Rune is running in headless tooling mode (--snap / --tree / --script / etc.),
    // jump directly into the Rune app so snapshots never trigger CLI side effects.
    if rune::is_headless() {
        run_gui(cli.ap_path, false, None, false, false, None);
        return ExitCode::SUCCESS;
    }

    if cli.refresh {
        invalidate_cache(&default_cache_file());
        invalidate_cache(&default_options_schema_file());
    }

    // Handle --update_settings
    if cli.update_settings {
        let Some(install) = resolve_install_for_cli(cli.ap_path.as_deref()) else {
            eprintln!("Error: No Archipelago installation found. Specify --ap-path <PATH>.");
            return ExitCode::FAILURE;
        };
        match run_update_settings(&install) {
            Ok(code) if code == 0 => {
                if cli.target.is_none() {
                    return ExitCode::SUCCESS;
                }
            }
            Ok(code) => return ExitCode::from(code as u8),
            Err(err) => {
                eprintln!("Error: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    // Handle positional TARGET (URI, component name, or file path)
    if let Some(target) = cli.target {
        // Built-in Options Editor fast-path from CLI ("Options Creator" or path/to/player.yaml)
        let target_lower = target.to_ascii_lowercase();
        if target == "Options Creator" || target == "OptionsCreator" {
            run_gui(cli.ap_path, cli.refresh, None, false, true, None);
            return ExitCode::SUCCESS;
        }
        if target_lower.ends_with(".yaml") || target_lower.ends_with(".yml") {
            let yaml_path = PathBuf::from(&target);
            run_gui(cli.ap_path, cli.refresh, None, false, true, Some(yaml_path));
            return ExitCode::SUCCESS;
        }

        let Some((install, components)) = load_install_and_components_for_cli(cli.ap_path.as_deref())
        else {
            eprintln!("Error: No Archipelago installation found. Specify --ap-path <PATH>.");
            return ExitCode::FAILURE;
        };

        if is_archipelago_uri(&target) {
            match resolve_uri(&target, &components) {
                Ok(res) if !res.needs_chooser() => {
                    if let Some(tc) = res.text_client {
                        let mut args = vec![target];
                        args.extend(cli.passthrough);
                        return execute_cli_component(&install, &tc, &args);
                    }
                    eprintln!("Error: Text Client component not found.");
                    return ExitCode::FAILURE;
                }
                Ok(res) => {
                    // Multiple matching clients: open GUI directly into Connect to Multiworld modal
                    run_gui(cli.ap_path, cli.refresh, Some(res), true, false, None);
                    return ExitCode::SUCCESS;
                }
                Err(err) => {
                    eprintln!("Error: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }

        // Direct .apworld install from CLI
        if target.to_ascii_lowercase().ends_with(".apworld") {
            match install_apworld(&install, std::path::Path::new(&target)) {
                Ok(done) => {
                    invalidate_cache(&default_cache_file());
                    println!("Installed APWorld '{}' -> {}", done.module_name, done.target.display());
                    return ExitCode::SUCCESS;
                }
                Err(err) => {
                    eprintln!("Error: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }

        let (matched_file, matched_comp) = identify_target(&components, &target);
        if let Some(comp) = matched_comp {
            let mut args = Vec::new();
            if let Some(file) = matched_file {
                args.push(file);
            }
            args.extend(cli.passthrough);
            return execute_cli_component(&install, comp, &args);
        }

        // Unidentified file fallback if custom file identifiers exist
        let target_path = PathBuf::from(&target);
        if target_path.is_file() && has_any_custom_file_identifier(&components) {
            match launch_unidentified_file_fallback(&install, &target_path) {
                Ok(_) => return ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("Error: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }

        eprintln!("Warning: Could not identify Component responsible for '{target}'. Opening GUI.");
    }

    run_gui(cli.ap_path, cli.refresh, None, false, false, None);
    ExitCode::SUCCESS
}

fn execute_cli_component(
    install: &ApInstall,
    comp: &ComponentEntry,
    args: &[String],
) -> ExitCode {
    if args.is_empty() {
        if let Some(native) = classify_native_action(comp) {
            let res = match native {
                NativeAction::OpenUrl(url) => open_url_os(url),
                NativeAction::BrowseFiles => open_path_os(&install.user_path),
                NativeAction::OpenHostYaml => ensure_host_yaml_path(install).and_then(|p| open_path_os(&p)),
                NativeAction::OpenPatchDialog | NativeAction::InstallApWorldDialog => {
                    // Fall through to launch_component / GUI when invoked without path
                    launch_component(install, comp, args).map(|_| ())
                }
            };
            return match res {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::FAILURE
                }
            };
        }
    }
    match launch_component(install, comp, args) {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn resolve_install_for_cli(explicit: Option<&std::path::Path>) -> Option<ApInstall> {
    let cfg = load_launcher_config(&default_state_file());
    if explicit.is_none() {
        if let Some(cached) = load_cache(&default_cache_file()) {
            return Some(cached.ap_install);
        }
    }
    scan_installations(explicit, None, &cfg).active
}

fn load_install_and_components_for_cli(
    explicit: Option<&std::path::Path>,
) -> Option<(ApInstall, Vec<ComponentEntry>)> {
    let cache_path = default_cache_file();
    if let Some(cached) = load_cache(&cache_path) {
        if explicit.is_none_or(|p| p == cached.ap_install.root) {
            return Some((cached.ap_install, cached.components));
        }
    }
    let install = resolve_install_for_cli(explicit)?;
    match run_discovery_with_options(
        &install,
        &default_icons_dir(),
        Some(&default_options_schema_file()),
    ) {
        Ok(index) => {
            let _ = save_cache(&cache_path, &index);
            Some((index.ap_install, index.components))
        }
        Err(_) => Some((install, Vec::new())),
    }
}

fn run_gui(
    explicit_ap_path: Option<PathBuf>,
    force_refresh: bool,
    initial_uri_modal: Option<UriResolution>,
    exit_after_uri_launch: bool,
    start_in_options_editor: bool,
    initial_yaml_path: Option<PathBuf>,
) {
    rune::set_app_id("gg.archipelago.rune-launcher");

    let spec = AppSpec::<LauncherState> {
        min_size: Some((680.0, 440.0)),
        scenes: ui::SCENES,
        setup: Some(|s, waker| s.setup_runtime(waker)),
        poll: Some(|s, now, tx| s.poll(now, tx)),
        on_key: Some(|s, ev, tx| s.handle_window_key(ev, tx)),
        ..AppSpec::new(
            "Archipelago Launcher",
            (960.0, 640.0),
            || LauncherState::bootstrap(None, false, None, false),
            ui::view::view,
        )
    };

    let app = App::new(spec)
        .init(move || {
            LauncherState::bootstrap_with_options(
                explicit_ap_path,
                force_refresh,
                initial_uri_modal,
                exit_after_uri_launch,
                start_in_options_editor,
                initial_yaml_path,
            )
        })
        .on_focus(|s, focused, tx| s.on_window_focus(focused, tx))
        .on_close(|s, _| s.persist_user_prefs())
        .on_quit(|s, _| s.persist_user_prefs());

    app.run();
}
