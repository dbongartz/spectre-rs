//! The app: ties the [`Model`] to the window, the worker thread, the clipboard and the disk.
//!
//! What it looks like is in [`crate::form`] and [`crate::result`].

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::clipboard::PasswordClipboard;
use crate::derive::KeyDeriver;
use crate::form::{Field, Suggestions};
use crate::sites::SiteList;
use crate::state::{Effect, Input, Model, Output};
use crate::theme::{self, DEFAULT_ZOOM, WINDOW_SIZE};
use crate::{fonts, result, sites_path};

const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(30);
/// How often to ask for the right window size before accepting the one there is.
const MAX_RESIZE_REQUESTS: u32 = 10;
const USER_NAME_KEY: &str = "user_name";
const SETTINGS_KEY: &str = "settings";
/// Where eframe kept egui's memory before this app stored its own settings.
const EGUI_MEMORY_KEY: &str = "egui";

/// Preferences kept across launches.
#[derive(Serialize, Deserialize)]
struct Settings {
    theme: egui::ThemePreference,
    zoom: f32,
    hide_password: bool,
    /// The [`Output::id`] of what was last chosen to be generated. Optional, so that settings
    /// saved before this was added still load.
    #[serde(default)]
    output: Option<String>,
}

pub struct App {
    pub model: Model,
    pub sites: SiteList,
    pub clipboard: PasswordClipboard,
    pub suggestions: Suggestions,
    pub show_secret: bool,
    pub hide_password: bool,
    /// The field to put the cursor in on the next frame.
    pub focus: Option<Field>,
    /// Something that went wrong and that the user should know about.
    pub problem: Option<String>,
    deriver: KeyDeriver,
    ctx: egui::Context,
    /// The wrong window size last seen, and how often a resize was requested since; see
    /// [`App::keep_window_size`].
    resize_requests: (egui::Vec2, u32),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let user_name = cc
            .storage
            .and_then(|storage| eframe::get_value::<String>(storage, USER_NAME_KEY));
        let settings = cc
            .storage
            .and_then(|storage| eframe::get_value::<Settings>(storage, SETTINGS_KEY));
        if let Some(settings) = &settings {
            ctx.set_theme(settings.theme);
            ctx.set_zoom_factor(settings.zoom.clamp(0.5, 5.0));
        } else if user_name.is_none() {
            // The first launch. Otherwise the last one was of an older version, whose theme and
            // zoom eframe has restored.
            ctx.set_zoom_factor(DEFAULT_ZOOM);
        }
        theme::apply(ctx);
        fonts::install(ctx);

        let (sites, loaded) = SiteList::load(sites_path());
        let problem = loaded.err().map(|error| {
            log::error!("Failed to read the remembered sites: {error}");
            "Couldn't read your remembered sites.".to_owned()
        });
        let mut input = Input::default();
        input.user_name = user_name.unwrap_or_default();
        let saved_output = settings
            .as_ref()
            .and_then(|settings| settings.output.as_deref());
        if let Some(output) = saved_output.and_then(Output::from_id) {
            input.output = output;
        }
        let focus = if input.user_name.is_empty() {
            Field::User
        } else {
            Field::Secret
        };

        Self {
            model: Model::new(input, Instant::now()),
            sites,
            clipboard: PasswordClipboard::new(),
            suggestions: Suggestions::default(),
            show_secret: false,
            hide_password: settings.is_some_and(|settings| settings.hide_password),
            focus: Some(focus),
            problem,
            deriver: KeyDeriver::start(ctx.clone()),
            ctx: ctx.clone(),
            resize_requests: (egui::Vec2::ZERO, 0),
        }
    }

    /// Carries out what the model asks for.
    pub fn run(&mut self, effect: Option<Effect>, ctx: &egui::Context) {
        match effect {
            None => {}
            Some(Effect::Derive(request)) => self.deriver.request(request),
            Some(Effect::Copy(password)) => {
                let clear_at = Instant::now() + CLIPBOARD_CLEAR_AFTER;
                self.clipboard.copy(ctx, password.unsecure(), clear_at);
            }
            Some(Effect::Lock) => {
                self.clipboard.clear(ctx);
                self.show_secret = false;
                self.focus = Some(Field::Secret);
            }
        }
    }

    /// Copies the site password, now or as soon as it is ready.
    pub fn copy_password(&mut self, ctx: &egui::Context) {
        let effect = self.model.request_copy(Instant::now());
        self.run(effect, ctx);
    }

    /// Shows `result`'s error to the user, or clears an earlier one.
    pub fn report(&mut self, result: std::io::Result<()>) {
        self.problem = result.err().map(|error| {
            log::error!("Failed to save the remembered sites: {error}");
            "Couldn't save your remembered sites.".to_owned()
        });
    }

    /// Keeps the window at [`WINDOW_SIZE`] points, so it grows and shrinks with the zoom
    /// instead of reflowing the fixed layout.
    ///
    /// Requests made before the window is on screen get lost, so they are repeated. But only a few
    /// times for the same size, as a window manager may refuse to resize the window (a tiling one,
    /// say) and mustn't be asked on every frame.
    fn keep_window_size(&mut self, ctx: &egui::Context) {
        let size = ctx.viewport_rect().size();
        let (last_size, requests) = &mut self.resize_requests;
        if (size - WINDOW_SIZE).abs().max_elem() <= 0.5 {
            *requests = 0;
            return;
        }
        if *last_size != size {
            (*last_size, *requests) = (size, 0);
        }
        if *requests < MAX_RESIZE_REQUESTS {
            *requests += 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(WINDOW_SIZE));
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    /// Everything driven by time or by the worker. Unlike [`App::ui`], this also runs while the
    /// window is hidden, which is when a copied password most needs to be wiped.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let results: Vec<_> = self.deriver.results().collect();
        for derived in results {
            let effect = self.model.key_derived(derived, now);
            self.run(effect, ctx);
        }
        if self.deriver.has_stopped() {
            self.model.derivation_stopped();
        }
        let effect = self.model.tick(now);
        self.run(effect, ctx);
        self.clipboard.clear_when_due(ctx, now);

        // Wake up for whatever comes next: each second of the clipboard countdown, for one.
        let countdown = self
            .clipboard
            .remaining(now)
            .map(|left| left.min(Duration::from_secs(1)));
        let change = self.model.next_change(now).map(|at| at - now);
        if let Some(wait) = countdown.into_iter().chain(change).min() {
            ctx.request_repaint_after(wait);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.keep_window_size(ui.ctx());
        if ui.input(|input| !input.events.is_empty()) {
            self.model.active(Instant::now());
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                self.show_form(ui);
                self.show_result(ui);
            });
            self.show_footer(ui);
        });
        // Checked after the widgets ran, so a selection they copied this frame takes precedence.
        if result::copy_shortcut_pressed(ui.ctx()) {
            self.copy_password(ui.ctx());
        }
        // Input handled above may have changed what is due next.
        if let Some(at) = self.model.next_change(Instant::now()) {
            ui.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, USER_NAME_KEY, &self.model.input.user_name);
        let settings = Settings {
            theme: self.ctx.options(|options| options.theme_preference),
            zoom: self.ctx.zoom_factor(),
            hide_password: self.hide_password,
            output: Some(self.model.chosen_output().id().to_owned()),
        };
        eframe::set_value(storage, SETTINGS_KEY, &settings);
        // Written by older versions; see `persist_egui_memory`.
        storage.remove_string(EGUI_MEMORY_KEY);
    }

    /// egui's memory includes the cursor position in each field, and with it the length of the
    /// secret, so only the [`Settings`] are saved.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn on_exit(&mut self) {
        self.clipboard.clear_on_exit();
    }
}
