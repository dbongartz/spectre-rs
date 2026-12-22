//! Derives user keys on a background thread, since scrypt takes a noticeable moment.

use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use secstr::SecStr;
use spectre_rs_core::{NameTooLong, UserKey};

pub struct DeriveRequest {
    /// Echoed in the result, so results for outdated input can be told apart.
    pub revision: u64,
    pub user_name: String,
    pub user_secret: SecStr,
}

pub struct DerivedKey {
    pub revision: u64,
    pub user_key: Result<UserKey, NameTooLong>,
}

/// The worker thread, which runs until this is dropped.
pub struct KeyDeriver {
    requests: mpsc::Sender<DeriveRequest>,
    results: mpsc::Receiver<DerivedKey>,
    thread: JoinHandle<()>,
}

impl KeyDeriver {
    /// Starts the worker; it repaints `ctx` whenever a key is ready.
    pub fn start(ctx: egui::Context) -> Self {
        let (requests, request_rx) = mpsc::channel::<DeriveRequest>();
        let (result_tx, results) = mpsc::channel::<DerivedKey>();

        let thread = std::thread::spawn(move || {
            let _wake_on_exit = WakeOnExit(ctx.clone());
            while let Ok(request) = request_rx.recv() {
                // Skip queued intermediate edits and derive only the latest input.
                let latest = request_rx.try_iter().last().unwrap_or(request);
                let result = DerivedKey {
                    revision: latest.revision,
                    user_key: UserKey::derive(&latest.user_name, &latest.user_secret),
                };
                if result_tx.send(result).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });

        Self {
            requests,
            results,
            thread,
        }
    }

    pub fn request(&self, request: DeriveRequest) {
        if self.requests.send(request).is_err() {
            log::error!("The key derivation thread has stopped");
        }
    }

    /// The results that have come in since the last call.
    pub fn results(&self) -> impl Iterator<Item = DerivedKey> + '_ {
        self.results.try_iter()
    }

    /// Whether the worker is gone, because it panicked, so no result will ever come.
    pub fn has_stopped(&self) -> bool {
        self.thread.is_finished()
    }
}

/// Wakes the UI if the worker dies, so it can say so instead of waiting forever.
struct WakeOnExit(egui::Context);

impl Drop for WakeOnExit {
    fn drop(&mut self) {
        // A little later, once the thread counts as finished.
        self.0.request_repaint_after(Duration::from_millis(100));
    }
}
