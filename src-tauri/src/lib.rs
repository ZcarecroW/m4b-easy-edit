mod background;
mod commands;
mod efficiency;
mod error;
mod hardening;
mod jobs;
mod library;
mod player;
mod saving;
#[cfg(windows)]
mod standin;
mod system;
mod updates;
mod window;

use tauri::Manager;
use tauri::http::{Response, StatusCode, header};
use tauri::utils::config::AppDirectoriesOverride;

use library::Library;

/// Measurements and tests run the finished program with a folder of their own (`FABULA_DATA_DIR`): never with
/// the data of the installed app, whose queue, sync or watchers would start to work. The other identifier keeps
/// the two apart in the system, too (single instance, keychain).
fn context() -> tauri::Context {
    let mut context = tauri::generate_context!();
    if let Some(dir) = std::env::var_os("FABULA_DATA_DIR") {
        let config = context.config_mut();
        config.identifier.push_str(".test");
        config.app.app_directories_override = Some(AppDirectoriesOverride::Root(dir.into()));
    }
    context
}

/// Is no other program working with the same data? Usually a second start only wakes up the first (single instance), but not if
/// one of them runs as administrator, and not on a Linux without a session bus. Unfinished files may be the other one's then.
fn only_one(app: &tauri::App) -> tauri::Result<bool> {
    let folder = app.path().app_data_dir()?;
    std::fs::create_dir_all(&folder)?;
    let (file, alone) = lock_file(&folder.join("running.lock"));
    // held until this program ends
    app.manage(Running(file));
    Ok(alone)
}

struct Running(#[allow(dead_code)] Option<std::fs::File>);

/// `false`: another program holds it. Where files cannot be locked (some network drives), the single instance has to do.
fn lock_file(path: &std::path::Path) -> (Option<std::fs::File>, bool) {
    // Not only for appending: Windows refuses to lock such a file.
    let file = match std::fs::File::options().create(true).write(true).truncate(false).open(path) {
        Ok(file) => file,
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            return (None, true);
        }
    };
    let alone = match file.try_lock() {
        Ok(()) => true,
        Err(std::fs::TryLockError::WouldBlock) => false,
        Err(std::fs::TryLockError::Error(e)) => {
            log::warn!("{}: {e}", path.display());
            true
        }
    };
    (Some(file), alone)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    hardening::harden_process();
    // Panics bypass the logger (stderr only, and release builds have no console), so log them first -
    // otherwise a crash leaves no trace in the log file.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("panic: {info}");
        default_hook(info);
    }));
    let builder = tauri::Builder::default()
        // Must be registered first: a second launch focuses the running instance.
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            // Tray apps: a hidden start (`--autostart`, `--background`) stays silent. Otherwise open
            // the window - built again if it was unloaded.
            #[cfg(feature = "tray")]
            if background::tray::wants_hidden(&argv) {
                return;
            }
            // "Open with" while the app is running
            let files = library::files_in_arguments(&argv, cwd.as_ref());
            app.state::<Library>().wait_for_interface(files);
            background::show(app);
            background::deliver(app, "app://open", serde_json::Value::Null);
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info })
                .build(),
        )
        // without visibility and decorations (window.rs STATE_FLAGS)
        .plugin(tauri_plugin_window_state::Builder::default().with_state_flags(window::STATE_FLAGS).build())
        .plugin(tauri_plugin_store::Builder::default().build())
        // Copy/paste of the app's own text context menu (no WebView clipboard permission prompt).
        .plugin(tauri_plugin_clipboard_manager::init())
        // File/folder pickers only - messages and confirmations are app dialogs (useConfirm).
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Library::default())
        .manage(jobs::Jobs::default())
        .manage(player::Player::default())
        .manage(updates::Updates::default())
        // Pictures of the books: cover://localhost/<number> (Windows: http://cover.localhost/<number>)
        .register_uri_scheme_protocol("cover", |context, request| {
            let number = request.uri().path().trim_start_matches('/').parse().ok();
            let cover = number.and_then(|n| context.app_handle().state::<Library>().picture(n));
            let answer = Response::builder().header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
            let answer = match cover {
                // a number always means the same picture
                Some(cover) => answer
                    .header(header::CONTENT_TYPE, cover.mime)
                    .header(header::CACHE_CONTROL, "max-age=3600")
                    .body(cover.data),
                None => answer.status(StatusCode::NOT_FOUND).body(Vec::new()),
            };
            answer.expect("only fixed headers")
        })
        .setup(|app| {
            system::watch(app.handle());
            // not args(): on Linux a file name is not always text
            let arguments: Vec<_> = std::env::args_os().collect();
            let folder = std::env::current_dir().unwrap_or_default();
            app.state::<Library>().wait_for_interface(library::files_in_arguments(&arguments, &folder));
            // what an earlier run has left behind when it was ended by force
            let unfinished = commands::unfinished(app.handle())?;
            if only_one(app)? {
                std::thread::spawn(move || unfinished.clean_up());
            }
            updates::start(app.handle());
            #[cfg(feature = "tray")]
            {
                if let Err(e) = background::tray::create(app.handle()) {
                    log::error!("tray: {e}");
                }
                // Started with Windows or by a script: no interface until the user opens it.
                let args: Vec<_> = std::env::args().collect();
                if background::tray::wants_hidden(&args) {
                    background::started_hidden(&args);
                    return Ok(());
                }
            }
            window::create_main_window(app.handle())?;
            Ok(())
        })
        .on_window_event(background::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::licences,
            commands::open_books,
            commands::books,
            commands::close_book,
            commands::open_launch_files,
            commands::choose_picture,
            commands::drop_picture,
            commands::outlook,
            commands::loudness,
            commands::listen,
            commands::listen_to,
            commands::stop_listening,
            commands::save_book,
            commands::suggested_path,
            commands::cancel,
            commands::update_state,
            commands::update_policy,
            commands::set_update_policy,
            commands::check_for_update,
            commands::load_update,
            commands::install_update,
            background::ui_ready,
            background::ui_session,
            background::set_ui_session,
            background::set_ui_hold,
            system::system_state,
        ]);

    let app = builder.build(context()).expect("error while building the fabula.vision app");
    app.run(|app, event| match event {
        // The interface was unloaded (tray, minimized for long): the app goes on.
        tauri::RunEvent::ExitRequested { api, code: None, .. } if background::stays_without_window() => {
            api.prevent_exit();
        }
        tauri::RunEvent::Exit => {
            app.state::<jobs::Jobs>().end_all();
            updates::install_at_exit(app);
        }
        // macOS: click on the Dock icon while no window exists
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { has_visible_windows: false, .. } => background::show(app),
        _ => {
            let _ = app;
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_one_program_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("running.lock");
        let first = super::lock_file(&path);
        assert!(first.1);
        assert!(!super::lock_file(&path).1);
        drop(first);
        assert!(super::lock_file(&path).1);
    }
}
