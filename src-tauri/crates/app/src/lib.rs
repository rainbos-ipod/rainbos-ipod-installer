//! The installer's window. Each Tauri command here is one command of the seam in `src/backend/seam.ts`, under
//! the same name in snake case. The front end's `BUILT` list (`src/backend/tauri.ts`) names the ones that exist,
//! and development builds put the mock behind the rest.

mod commands;

pub fn run() {
    tauri::Builder::default()
        .manage(commands::Watchers::default())
        .invoke_handler(tauri::generate_handler![
            commands::supported_model,
            commands::watch_player,
            commands::unwatch_player
        ])
        .run(tauri::generate_context!())
        .expect("the installer's window opens");
}
