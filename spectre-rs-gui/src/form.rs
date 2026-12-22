//! The form: who you are, which site, and what to generate for it.

use std::time::Instant;

use egui::{Color32, Key, Modifiers};

use crate::app::App;
use crate::fonts;
use crate::sites::Site;
use crate::theme::{
    CORNER_RADIUS, FIELD_GAP, FIELD_HEIGHT, FIELD_PADDING, FIELD_WIDTH, HIGHLIGHT_INSET,
    HIGHLIGHT_RADIUS, HINT_SIZE, ICON_SIZE, IDENTICON_CHIP_MIN_WIDTH, IDENTICON_SIZE, LABEL_WIDTH,
    POPUP_ROW_HEIGHT, ROW_GAP, SECRET_TRAILING_WIDTH, SITE_TRAILING_WIDTH, TEXT_SIZE, TYPE_WIDTH,
    colors,
};
use crate::widgets::{
    IconButton, capitalized, counter_stepper, detail_row, forget_undo_history, output_selector,
    row_icon, submitted, text_field,
};

/// How many remembered sites to suggest at once.
const MAX_SUGGESTIONS: usize = 5;

/// A field that can be given the cursor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    User,
    Secret,
}

/// The list of remembered sites under the site field.
#[derive(Default)]
pub struct Suggestions {
    /// Names on offer in the last frame, so that keys can be handled before the field gets them.
    offered: Vec<String>,
    /// The one picked out with the arrow keys.
    selected: Option<usize>,
    /// Where the list was in the last frame, if it was open.
    area: Option<egui::Rect>,
    /// One was chosen, so offer nothing more until the name is edited.
    dismissed: bool,
}

impl App {
    pub fn show_form(&mut self, ui: &mut egui::Ui) {
        let form_width = LABEL_WIDTH + FIELD_GAP + FIELD_WIDTH;
        let field_width = FIELD_WIDTH.min(ui.available_width() - LABEL_WIDTH - FIELD_GAP);

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(((ui.available_width() - form_width) * 0.5).max(0.0));
            egui::Grid::new("form_fields")
                .num_columns(2)
                .min_col_width(LABEL_WIDTH)
                .spacing([FIELD_GAP, ROW_GAP])
                .show(ui, |ui| {
                    self.show_credential_fields(ui, field_width);
                    self.show_site_row(ui, field_width);
                    self.show_output_row(ui, field_width);
                });
        });
    }

    fn show_credential_fields(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let icon = row_icon(
            ui,
            fonts::icons::USER,
            "User",
            "Name used to derive your passwords. Keep it consistent across devices.",
        );
        let user_name = ui
            .add_sized(
                [field_width, FIELD_HEIGHT],
                text_field(&mut self.model.input.user_name, "User", colors(ui).text),
            )
            .labelled_by(icon.id);
        ui.end_row();

        let icon = row_icon(
            ui,
            fonts::icons::KEY,
            "Secret",
            "Your master secret, used locally to derive your account key.",
        );
        let secret = self.show_secret_field(ui, field_width).labelled_by(icon.id);
        ui.end_row();

        match self.focus.take() {
            Some(Field::User) => user_name.request_focus(),
            Some(Field::Secret) => secret.request_focus(),
            None => {}
        }
        if user_name.changed() || secret.changed() {
            self.model.credentials_changed(Instant::now());
        }
        if user_name.lost_focus() || secret.lost_focus() {
            let effect = self.model.settle();
            self.run(effect, ui.ctx());
        }
        if submitted(&user_name) || submitted(&secret) {
            self.copy_password(ui.ctx());
        }
    }

    /// The secret field, with the identicon chip and the show/hide toggle inside it.
    fn show_secret_field(&mut self, ui: &mut egui::Ui, field_width: f32) -> egui::Response {
        let edit = text_field(&mut self.model.input.user_secret, "Secret", colors(ui).text)
            .password(!self.show_secret);
        let (field, secret) = field_with_trailing(ui, field_width, SECRET_TRAILING_WIDTH, edit);
        forget_undo_history(ui.ctx(), secret.id);

        let eye_rect = trailing_square(field);
        let (glyph, label) = if self.show_secret {
            (fonts::icons::EYE_SLASH, "Hide secret")
        } else {
            (fonts::icons::EYE, "Show secret")
        };
        if IconButton::new("secret_visibility", glyph, label)
            .show(ui, eye_rect)
            .clicked()
        {
            self.show_secret = !self.show_secret;
        }
        self.show_identicon(ui, field, eye_rect);
        secret
    }

    fn show_identicon(&self, ui: &egui::Ui, field: egui::Rect, eye_rect: egui::Rect) {
        let c = colors(ui);
        let Some(identicon) = self.model.identicon() else {
            return;
        };
        let galley = ui.painter().layout_no_wrap(
            identicon.to_string(),
            egui::FontId::proportional(IDENTICON_SIZE),
            c.identicon_color(identicon.color),
        );
        // Same height and spacing as the eye's highlight, so the two line up.
        let chip_size = egui::vec2(
            (galley.size().x + 16.0).max(IDENTICON_CHIP_MIN_WIDTH),
            field.height() - 2.0 * HIGHLIGHT_INSET,
        );
        let chip = egui::Rect::from_min_size(
            egui::pos2(
                eye_rect.left() - chip_size.x,
                field.center().y - chip_size.y * 0.5,
            ),
            chip_size,
        );
        ui.painter().rect_filled(chip, HIGHLIGHT_RADIUS, c.chip);
        ui.painter()
            .galley(chip.center() - galley.size() * 0.5, galley, Color32::WHITE);
        ui.interact(chip, ui.scope_id().with("identicon"), egui::Sense::hover())
            .on_hover_text(
                "Identicon for this user and secret. If it looks unfamiliar, check for a typo.",
            );
    }

    fn show_site_row(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let icon = row_icon(
            ui,
            fonts::icons::GLOBE,
            "Site",
            "The site or service this password is for. Press Enter to copy the password.",
        );
        let picked = self.handle_suggestion_keys(ui.ctx());

        let edit = text_field(&mut self.model.input.site_name, "Site", colors(ui).text);
        let (field, site_name) = field_with_trailing(ui, field_width, SITE_TRAILING_WIDTH, edit);
        let site_name = site_name.labelled_by(icon.id);
        ui.end_row();

        let mut hint_right = field.right() - f32::from(FIELD_PADDING);
        if let Some(site) = self.model.site() {
            let bookmark_rect = trailing_square(field);
            self.show_bookmark(ui, bookmark_rect, site);
            hint_right = bookmark_rect.left();
        }
        if self.model.site_password().is_some() {
            self.show_enter_hint(ui, field, hint_right);
        }

        if site_name.gained_focus() || site_name.changed() {
            self.suggestions = Suggestions::default();
        }
        let picked = picked.or_else(|| self.show_suggestions(&site_name, field));
        if site_name.changed() || picked.is_some() {
            if let Some(name) = picked {
                move_cursor_to_end(ui.ctx(), site_name.id, &name);
                self.model.input.site_name = name;
                self.suggestions = Suggestions {
                    dismissed: true,
                    ..Suggestions::default()
                };
                site_name.request_focus();
            }
            let remembered = self.sites.find(&self.model.input.site_name);
            self.model.site_name_changed(remembered);
        } else if submitted(&site_name) {
            self.copy_password(ui.ctx());
        }
    }

    /// The toggle that remembers or forgets the site.
    fn show_bookmark(&mut self, ui: &mut egui::Ui, rect: egui::Rect, site: Site) {
        let remembered = self.sites.find(&site.name).is_some();
        let (glyph, label) = if remembered {
            (fonts::icons::BOOKMARK, "Forget this site")
        } else {
            (
                fonts::icons::BOOKMARK_OUTLINE,
                "Remember this site: its name, type and counter, never the password. \
                 They are saved unencrypted on this computer.",
            )
        };
        if IconButton::new("remember_site", glyph, label)
            .show(ui, rect)
            .clicked()
        {
            let saved = if remembered {
                self.sites.forget(&site.name)
            } else {
                self.sites.remember(site)
            };
            self.report(saved);
        }
    }

    /// Lets the arrow keys and Enter choose from the suggestions, before the field sees them.
    /// Returns the name chosen.
    fn handle_suggestion_keys(&mut self, ctx: &egui::Context) -> Option<String> {
        let Suggestions {
            offered, selected, ..
        } = &mut self.suggestions;
        if offered.is_empty() {
            return None;
        }
        let pressed = |key| ctx.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        if pressed(Key::ArrowDown) {
            *selected = Some(selected.map_or(0, |index| (index + 1) % offered.len()));
        }
        if pressed(Key::ArrowUp) {
            let last = offered.len() - 1;
            *selected = Some(selected.map_or(last, |index| index.checked_sub(1).unwrap_or(last)));
        }
        let index = (*selected)?;
        pressed(Key::Enter).then(|| offered.swap_remove(index))
    }

    /// Lists matching remembered sites under the field. Returns the name of the one clicked.
    fn show_suggestions(&mut self, field: &egui::Response, rect: egui::Rect) -> Option<String> {
        self.suggestions.offered.clear();
        // Pressing on the list takes the focus off the field, but the list must stay until the
        // click has completed.
        let area = self.suggestions.area.take();
        let being_clicked = field.ctx.input(|input| {
            let pointer = &input.pointer;
            let on_list = area
                .zip(pointer.latest_pos())
                .is_some_and(|(area, pos)| area.contains(pos));
            on_list && (pointer.any_down() || pointer.any_released())
        });
        if self.suggestions.dismissed || !(field.has_focus() || being_clicked) {
            return None;
        }
        let mut sites = self.sites.suggestions(&self.model.input.site_name);
        sites.truncate(MAX_SUGGESTIONS);
        if sites.is_empty() {
            return None;
        }

        let mut clicked = None;
        let popup = egui::Popup::from_response(&field.clone().with_new_rect(rect))
            .id(field.id.with("suggestions"))
            .open(true)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .accessible_name("Remembered sites")
            .width(rect.width())
            .show(|ui| {
                ui.set_min_width(rect.width() - ui.spacing().menu_margin.sum().x);
                ui.spacing_mut().interact_size.y = POPUP_ROW_HEIGHT;
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    for (index, site) in sites.iter().enumerate() {
                        let selected = self.suggestions.selected == Some(index);
                        let kind = capitalized(site.result_type.name());
                        let detail = match site.counter.get() {
                            1 => kind,
                            counter => format!("{kind} · {counter}"),
                        };
                        if detail_row(ui, selected, &site.name, &detail).clicked() {
                            clicked = Some(site.name.clone());
                        }
                    }
                });
            });
        self.suggestions.offered = sites.iter().map(|site| site.name.clone()).collect();
        self.suggestions.area = popup.map(|popup| popup.response.rect);
        clicked
    }

    fn show_output_row(&mut self, ui: &mut egui::Ui, field_width: f32) {
        let mut output = self.model.input.output;
        let mut counter = self.model.input.counter;
        row_icon(
            ui,
            fonts::icons::SLIDERS,
            "Password settings",
            "Password type, and a counter to bump when a site needs a new password.",
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = FIELD_GAP;
            let type_width = TYPE_WIDTH.min(field_width * 0.6);
            output_selector(ui, &mut output, type_width);
            let stepper_width = field_width - type_width - FIELD_GAP;
            counter_stepper(ui, &mut counter, stepper_width, output.is_password());
        });
        ui.end_row();

        let input = &mut self.model.input;
        if (output, counter) == (input.output, input.counter) {
            return;
        }
        (input.output, input.counter) = (output, counter);
        self.model.site_changed();
        // Keep a remembered site's settings up to date.
        if let Some(site) = self.model.site()
            && self.sites.find(&site.name).is_some()
        {
            let saved = self.sites.remember(site);
            self.report(saved);
        }
    }

    /// A muted "⏎ copy" ending at `right` in the site field, unless the site name reaches it.
    fn show_enter_hint(&self, ui: &egui::Ui, field: egui::Rect, right: f32) {
        let c = colors(ui);
        let painter = ui.painter();
        let glyph =
            painter.layout_no_wrap(fonts::icons::RETURN.into(), fonts::icon(ICON_SIZE), c.icon);
        let word = painter.layout_no_wrap(
            "copy".into(),
            egui::FontId::proportional(HINT_SIZE),
            c.muted_text,
        );
        let gap = 4.0;
        let hint_width = glyph.size().x + gap + word.size().x;
        let name_width = painter
            .layout_no_wrap(
                self.model.input.site_name.clone(),
                egui::FontId::proportional(TEXT_SIZE),
                c.text,
            )
            .size()
            .x;
        let padding = f32::from(FIELD_PADDING);
        if field.left() + padding + name_width + 16.0 + hint_width > right {
            return;
        }
        let center_y = field.center().y;
        painter.galley(
            egui::pos2(right - word.size().x, center_y - word.size().y * 0.5),
            word,
            c.muted_text,
        );
        painter.galley(
            egui::pos2(right - hint_width, center_y - glyph.size().y * 0.5),
            glyph,
            c.icon,
        );
    }
}

/// A text field that leaves `trailing_width` free at its right end for buttons.
///
/// The text edit only covers the left part of the field, so the buttons beside it get their
/// clicks; the field background and focus outline are painted across the whole width. Returns
/// the rectangle of the whole field, and the text edit.
fn field_with_trailing(
    ui: &mut egui::Ui,
    width: f32,
    trailing_width: f32,
    edit: egui::TextEdit<'_>,
) -> (egui::Rect, egui::Response) {
    // Clicks on the field's padding focus the text edit. Only `CLICK`, not `click()`: that
    // would also make the background focusable, an invisible extra stop for Tab.
    let (field, field_response) =
        ui.allocate_exact_size(egui::vec2(width, FIELD_HEIGHT), egui::Sense::CLICK);
    let background = ui.painter().add(egui::Shape::Noop);

    // A custom frame replaces the edit's margin, so the padding goes on the frame.
    let padding = egui::Margin::symmetric(FIELD_PADDING, 0);
    let response = ui.put(
        field.with_max_x(field.right() - trailing_width),
        edit.frame(egui::Frame::NONE.inner_margin(padding)),
    );
    if field_response.clicked() {
        response.request_focus();
    }

    let visuals = ui.visuals();
    let stroke = if response.has_focus() {
        visuals.selection.stroke
    } else if ui.rect_contains_pointer(field) {
        visuals.widgets.hovered.bg_stroke
    } else {
        egui::Stroke::NONE
    };
    let shape = egui::epaint::RectShape::new(
        field,
        CORNER_RADIUS,
        visuals.extreme_bg_color,
        stroke,
        egui::StrokeKind::Inside,
    );
    ui.painter().set(background, shape);
    (field, response)
}

/// Puts the cursor of the text field `id` after `text`, its new content.
fn move_cursor_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let end = egui::text::CCursor::new(text.chars().count());
    let range = egui::text::CCursorRange::one(end);
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

/// The square at the right end of a field, where its button goes.
fn trailing_square(field: egui::Rect) -> egui::Rect {
    field.with_min_x(field.right() - field.height())
}
