// No console window behind the app in a release build on Windows; harmless on the Mac.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // On Windows the app is also the elevated copy that opens a disk for it.
    installer_core::platform::serve_elevated();
    rainbow_installer_app::run()
}
