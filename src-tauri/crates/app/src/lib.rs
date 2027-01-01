//! The installer's window. Each Tauri command here is one command of the seam in `src/backend/seam.ts`, under
//! the same name in snake case. The front end's `BUILT` list (`src/backend/tauri.ts`) names the ones that exist,
//! and development builds put the mock behind the rest.

mod commands;
pub mod stock;

pub fn run() {
    tauri::Builder::default()
        .manage(commands::Watchers::default())
        .manage(commands::Releases::default())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .invoke_handler(tauri::generate_handler![
            commands::supported_models,
            commands::watch_player,
            commands::unwatch_player,
            commands::find_stock,
            commands::choose_stock_file,
            commands::check_stock,
            commands::open_link,
            commands::read_release,
            commands::read_installed,
            commands::check_music,
            commands::repair_music,
            commands::core_is_current,
            commands::install,
            commands::find_unfinished,
            commands::restore_backup,
            commands::find_backups,
            commands::backup_folder,
            commands::eject_player,
        ])
        .run(tauri::generate_context!())
        .expect("the installer's window opens");
}
