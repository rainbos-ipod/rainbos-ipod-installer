// No console window behind the app in a release build on Windows; harmless on the Mac.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rainbow_installer_app::run()
}
