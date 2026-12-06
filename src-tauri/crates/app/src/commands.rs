//! The seam's commands, answered from `installer-core`.

use installer_core::attached::MacOs;
use installer_core::intent;
use installer_core::model::Model;
use installer_core::watch::{Report, Watcher};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::State;

#[derive(Debug, Serialize, PartialEq)]
pub struct Download {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SupportedModel {
    pub name: String,
    pub build: String,
    pub downloads: Vec<Download>,
}

impl From<&Model> for SupportedModel {
    fn from(m: &Model) -> Self {
        SupportedModel {
            name: m.name.clone(),
            build: m.build.clone(),
            downloads: m.stock_downloads.iter().map(|d| Download { label: d.label.clone(), url: d.url.clone() }).collect(),
        }
    }
}

/// The model entry the app supports: its name, build and Apple's links to the stock firmware.
#[tauri::command]
pub fn supported_model() -> SupportedModel {
    SupportedModel::from(&Model::ipod_4g_mono())
}

/// The players' watch: one thread looks at the Mac every second and sends each change to every window that
/// watches, so a window that watches twice, as React does in development, never makes macOS ask twice.
#[derive(Default)]
pub struct Watchers(Arc<Mutex<Subscribers>>);

#[derive(Default)]
struct Subscribers {
    channels: HashMap<u32, Channel<Option<Report>>>,
    next: u32,
    current: Option<Report>,
    started: bool,
}

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Reports the attached player now and every time one arrives or leaves. Returns the id `unwatch_player` takes.
#[tauri::command]
pub fn watch_player(on_change: Channel<Option<Report>>, watchers: State<Watchers>) -> u32 {
    let mut s = watchers.0.lock().expect("the watchers' lock");
    let id = s.next;
    s.next += 1;
    let _ = on_change.send(s.current.clone());
    s.channels.insert(id, on_change);
    if !s.started {
        s.started = true;
        let shared = Arc::clone(&watchers.0);
        std::thread::spawn(move || {
            let mut watcher = Watcher::new(MacOs, Model::ipod_4g_mono(), intent::state_dir());
            loop {
                watcher.poll(&mut |report| {
                    let mut s = shared.lock().expect("the watchers' lock");
                    s.current = report.clone();
                    for c in s.channels.values() {
                        let _ = c.send(report.clone());
                    }
                });
                std::thread::sleep(LOOK_EVERY);
            }
        });
    }
    id
}

#[tauri::command]
pub fn unwatch_player(id: u32, watchers: State<Watchers>) {
    watchers.0.lock().expect("the watchers' lock").channels.remove(&id);
}
