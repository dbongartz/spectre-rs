//! What comes out: the password, the copy button and anything there is to say about them, and the
//! footer below.

use std::time::Instant;

use egui::RichText;

use crate::APP_TITLE;
use crate::app::App;
use crate::fonts;
use crate::theme::{
    self, COPY_BUTTON_WIDTH, CORNER_RADIUS, FIELD_HEIGHT, FORM_WIDTH, HIGHLIGHT_INSET, HINT_SIZE,
    PASSWORD_MARGIN, PASSWORD_SIZE, SMALL_BUTTON_SIZE, TEXT_SIZE, colors,
};
use crate::widgets::{IconButton, focus_ring};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Shown for a hidden password; always the same, so as not to give its length away.
const HIDDEN_PASSWORD: &str = "••••••••";

impl App {
    pub fn show_result(&mut self, ui: &mut egui::Ui) {
        ui.add_space(28.0);
        self.show_password(ui);
        ui.add_space(16.0);
        self.show_copy_button(ui);
        ui.add_space(8.0);
        self.show_notes(ui);
    }

    fn show_password(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let password = self.model.site_password();
        let text = match password {
            None => "...",
            Some(_) if self.hide_password => HIDDEN_PASSWORD,
            Some(password) => password.unsecure(),
        };
        let color = if password.is_some() && !self.model.is_stale(Instant::now()) {
            c.password
        } else {
            c.inactive_password
        };
        // Shrink long passwords (Maximum is 20 characters) to fit the window width.
        let full_width = ui
            .painter()
            .layout_no_wrap(text.to_owned(), fonts::password(PASSWORD_SIZE), color)
            .size()
            .x;
        let max_width = ui.available_width() - 2.0 * PASSWORD_MARGIN;
        let size = if full_width > max_width {
            (PASSWORD_SIZE * max_width / full_width).floor()
        } else {
            PASSWORD_SIZE
        };
        // A fixed-height row, so the button below stays put when the size changes.
        let row_height = ui.fonts_mut(|fonts| fonts.row_height(&fonts::password(PASSWORD_SIZE)));
        let row = ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), row_height),
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |ui| {
                let text = RichText::new(text).font(fonts::password(size)).color(color);
                ui.add(egui::Label::new(text).selectable(!self.hide_password));
            },
        );

        // Below the one in the secret field, which is a square at the right end of the form.
        let row = row.response.rect;
        let form_right = row.center().x + FORM_WIDTH * 0.5;
        let eye = egui::Rect::from_center_size(
            egui::pos2(form_right - FIELD_HEIGHT * 0.5, row.center().y),
            egui::Vec2::splat(SMALL_BUTTON_SIZE),
        );
        let (glyph, label) = if self.hide_password {
            (fonts::icons::EYE_SLASH, "Show password")
        } else {
            (fonts::icons::EYE, "Hide password")
        };
        if IconButton::new("password_visibility", glyph, label)
            .show(ui, eye)
            .clicked()
        {
            self.hide_password = !self.hide_password;
        }
    }

    fn show_copy_button(&mut self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let has_password = self.model.site_password().is_some();
        let copied = self.model.was_just_copied(Instant::now());
        let (label, text_color, [fill, hover_fill, active_fill]) = if copied {
            ("Copied", c.copied_text, [c.copied, c.copied, c.copied])
        } else {
            (
                "Copy password",
                c.accent_text,
                [c.accent, c.accent_hover, c.accent_active],
            )
        };
        let copy_button = ui
            .scope(|ui| {
                // Hover brightens the accent fill rather than drawing the grey outline.
                let widgets = &mut ui.visuals_mut().widgets;
                for (state, fill) in [
                    (&mut widgets.inactive, fill),
                    (&mut widgets.hovered, hover_fill),
                    (&mut widgets.active, active_fill),
                ] {
                    state.weak_bg_fill = fill;
                    state.bg_fill = fill;
                    state.bg_stroke = egui::Stroke::NONE;
                }
                ui.add_enabled(
                    has_password,
                    egui::Button::new(RichText::new(label).size(TEXT_SIZE).color(text_color))
                        .min_size(egui::vec2(COPY_BUTTON_WIDTH, FIELD_HEIGHT)),
                )
            })
            .inner
            .on_hover_text("You can also press Enter in any field, or Ctrl+C.");
        focus_ring(ui, &copy_button, copy_button.rect, CORNER_RADIUS);
        if copy_button.clicked() {
            self.copy_password(ui.ctx());
        }
    }

    /// The most important warning, if any, and the clipboard countdown. There is room for these
    /// two lines above the footer, but not for more.
    fn show_notes(&self, ui: &mut egui::Ui) {
        let c = colors(ui);
        let mut note = |text: &str, color| {
            ui.label(RichText::new(text).size(HINT_SIZE).color(color));
        };
        if let Some(warning) = self.warning() {
            note(warning, c.warning);
        }
        if let Some(remaining) = self.clipboard.remaining(Instant::now()) {
            // Round up, so the countdown reads 30 right after copying and 1 just before clearing.
            let seconds = remaining.as_millis().div_ceil(1000);
            note(&format!("Clipboard clears in {seconds} s"), c.muted_text);
        }
    }

    /// What the user most needs to know about, of all that is wrong or easily missed.
    fn warning(&self) -> Option<&str> {
        if self.model.has_failed() {
            return Some("Couldn't generate the password. Please restart the app.");
        }
        if let Some(problem) = &self.problem {
            return Some(problem);
        }
        let input = &self.model.input;
        match (
            has_stray_space(&input.user_name),
            has_stray_space(&input.site_name),
        ) {
            (true, true) => Some("The extra spaces in both names change your password."),
            (true, false) => Some("The extra space in the user name changes your password."),
            (false, true) => Some("The extra space in the site name changes your password."),
            (false, false) => None,
        }
    }

    /// The bottom row: the theme switch and the lock at the left, the version at the right.
    pub fn show_footer(&mut self, ui: &mut egui::Ui) {
        let content = ui.max_rect();
        // The highlight of the first button lines up with the panel's margins.
        let theme_rect = egui::Rect::from_min_size(
            egui::pos2(
                content.left() - HIGHLIGHT_INSET,
                content.bottom() + HIGHLIGHT_INSET - SMALL_BUTTON_SIZE,
            ),
            egui::Vec2::splat(SMALL_BUTTON_SIZE),
        );
        show_theme_switch(ui, theme_rect);

        let lock_rect = theme_rect.translate(egui::vec2(SMALL_BUTTON_SIZE, 0.0));
        let lock = IconButton::new(
            "lock",
            fonts::icons::LOCK,
            "Lock and clear the clipboard. This also happens after 5 minutes without use.",
        )
        .enabled(!self.model.input.user_secret.is_empty())
        .show(ui, lock_rect);
        if lock.clicked() {
            let effect = self.model.lock();
            self.run(Some(effect), ui.ctx());
        }

        let row = content
            .with_min_y(theme_rect.top())
            .with_max_y(theme_rect.bottom());
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(row)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.label(
                    RichText::new(format!("v{APP_VERSION}"))
                        .size(HINT_SIZE - 1.0)
                        .color(colors(ui).version),
                )
                .on_hover_text(APP_TITLE);
            },
        );
    }
}

/// Whether there is a space at either end of `text`: easily typed or pasted, hard to see, and
/// enough to give a different password.
fn has_stray_space(text: &str) -> bool {
    text.trim() != text
}

/// Ctrl+C (Cmd+C on macOS) with no text selected copies the whole password.
pub fn copy_shortcut_pressed(ctx: &egui::Context) -> bool {
    // egui-winit turns the shortcut into `Event::Copy`; other backends may send the raw key.
    let copy = ctx.input(|input| {
        input.events.contains(&egui::Event::Copy)
            || input.modifiers.command && input.key_pressed(egui::Key::C)
    });
    if !copy {
        return false;
    }
    let label_selected = ctx
        .plugin::<egui::text_selection::LabelSelectionState>()
        .lock()
        .has_selection();
    let field_selected = ctx.memory(|memory| memory.focused()).is_some_and(|id| {
        egui::TextEdit::load_state(ctx, id)
            .and_then(|state| state.cursor.char_range())
            .is_some_and(|range| !range.is_empty())
    });
    !label_selected && !field_selected
}

/// Cycles the theme between following the system, dark and light. The icon shows the current
/// choice; it is remembered across launches.
fn show_theme_switch(ui: &mut egui::Ui, rect: egui::Rect) {
    let ctx = ui.ctx().clone();
    let current = ctx.options(|options| options.theme_preference);
    let next = theme::next_preference(current);
    let glyph = match current {
        egui::ThemePreference::System => fonts::icons::CIRCLE_HALF,
        egui::ThemePreference::Dark => fonts::icons::MOON,
        egui::ThemePreference::Light => fonts::icons::SUN,
    };
    let label = format!(
        "Theme: {}. Click for {}.",
        theme::preference_name(current),
        theme::preference_name(next)
    );
    let switch = IconButton::new("theme_switch", glyph, &label).show(ui, rect);
    if switch.clicked() {
        ctx.set_theme(next);
    }
}
