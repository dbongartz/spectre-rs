//! Reusable controls, drawn in the app's theme.

use std::num::NonZeroU32;

use egui::{Color32, RichText};

use crate::fonts;
use crate::state::Output;
use crate::theme::{
    CORNER_RADIUS, FIELD_HEIGHT, FIELD_PADDING, HIGHLIGHT_INSET, HIGHLIGHT_RADIUS, HINT_SIZE,
    ICON_SIZE, OUTPUT_MENU_ROW_HEIGHT, POPUP_TEXT_SIZE, STEPPER_SEGMENT, TEXT_SIZE, colors,
};

/// The icon in front of a form row. Screen readers announce it as `name`, the row's label; the
/// longer `hint` is its tooltip, so it never covers the field below the one being hovered.
pub fn row_icon(ui: &mut egui::Ui, icon: &str, name: &str, hint: &str) -> egui::Response {
    let c = colors(ui);
    let response = ui
        .label(
            RichText::new(icon)
                .font(fonts::icon(ICON_SIZE))
                .color(c.icon),
        )
        .on_hover_text(hint);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, name));
    response
}

/// A borderless single-line field; `color` is the theme's text color.
pub fn text_field<'t>(text: &'t mut String, hint: &str, color: Color32) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .font(egui::FontId::proportional(TEXT_SIZE))
        .text_color(color)
        .margin(egui::Margin::symmetric(FIELD_PADDING, 0))
        .align(egui::Align2::LEFT_CENTER)
        .hint_text(hint)
}

/// Whether Enter was pressed to leave this single-line field.
pub fn submitted(response: &egui::Response) -> bool {
    response.lost_focus()
        && response
            .ctx
            .input(|input| input.key_pressed(egui::Key::Enter))
}

/// Drops the undo history egui keeps for a text field, so it holds no old copies of the text.
///
/// Called every frame, because egui adds a snapshot whenever the text has settled for a moment.
pub fn forget_undo_history(ctx: &egui::Context, id: egui::Id) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        state.clear_undoer();
        state.store(ctx, id);
    }
}

/// The menu of what to generate: a type of password, a login name or a security answer.
pub fn output_selector(ui: &mut egui::Ui, output: &mut Output, width: f32) {
    let response = egui::ComboBox::from_id_salt("password_type")
        .selected_text(RichText::new(output_name(*output)).size(TEXT_SIZE))
        .width(width)
        // Tall enough for all choices, without scrolling.
        .height(f32::INFINITY)
        .show_ui(ui, |ui| {
            let spacing = ui.spacing_mut();
            spacing.interact_size.y = OUTPUT_MENU_ROW_HEIGHT;
            // Lines the names up with the text of the button above.
            let padding = f32::from(FIELD_PADDING - spacing.menu_margin.left);
            spacing.button_padding = egui::vec2(padding, 0.0);
            spacing.item_spacing.y = 0.0;
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for choice in Output::choices() {
                    let kind = choice.result_type;
                    let detail = format!("{} · {}", kind.length(), kind.characters());
                    let selected = *output == choice;
                    if detail_row(ui, selected, &output_name(choice), &detail).clicked() {
                        *output = choice;
                    }
                }
            });
        })
        .response
        .on_hover_text("Password type");
    focus_ring(ui, &response, response.rect, CORNER_RADIUS);
}

fn output_name(output: Output) -> String {
    match output {
        Output::LOGIN_NAME => "Login name".to_owned(),
        Output::SECURITY_ANSWER => "Security answer".to_owned(),
        Output { result_type, .. } => capitalized(result_type.name()),
    }
}

/// `name` with its first letter, which must be ASCII, in upper case.
pub fn capitalized(name: &str) -> String {
    let mut name = name.to_owned();
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

/// A row in a popup list: a name, and at the right end a muted detail to compare them by. A name
/// too long for the row is cut short.
pub fn detail_row(ui: &mut egui::Ui, selected: bool, name: &str, detail: &str) -> egui::Response {
    let c = colors(ui);
    let detail_color = if selected {
        c.selected_detail
    } else {
        c.muted_text
    };
    let right_text = RichText::new(detail).size(HINT_SIZE).color(detail_color);
    let response = ui.add(
        egui::Button::selectable(selected, RichText::new(name).size(POPUP_TEXT_SIZE))
            .right_text(right_text)
            .truncate(),
    );
    response.widget_info(|| {
        let label = format!("{name}, {detail}");
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
    });
    response
}

/// A flat button that reacts across all of its rectangle, with a rounded highlight inset inside.
///
/// Drawn by hand because the theme's minimum widget height (the field height) would otherwise
/// make a smaller `Button` overflow the rectangle and shift its hover frame off-center.
pub struct IconButton<'a> {
    id_salt: &'a str,
    glyph: &'a str,
    font: egui::FontId,
    label: &'a str,
    enabled: bool,
}

impl<'a> IconButton<'a> {
    /// `label` is the tooltip, and what screen readers announce.
    pub fn new(id_salt: &'a str, glyph: &'a str, label: &'a str) -> Self {
        Self {
            id_salt,
            glyph,
            font: fonts::icon(ICON_SIZE),
            label,
            enabled: true,
        }
    }

    /// Draws the glyph in `font` rather than the icon font.
    pub fn font(mut self, font: egui::FontId) -> Self {
        self.font = font;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show(self, ui: &mut egui::Ui, rect: egui::Rect) -> egui::Response {
        let Self {
            id_salt,
            glyph,
            font,
            label,
            enabled,
        } = self;
        let sense = if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let response = ui
            .interact(rect, ui.scope_id().with(id_salt), sense)
            .on_hover_text(label);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));

        let c = colors(ui);
        let highlight = highlight_rect(rect);
        if enabled && (response.hovered() || response.has_focus()) {
            let fill = if response.is_pointer_button_down_on() {
                c.control_active
            } else {
                c.control_hover
            };
            ui.painter().rect_filled(highlight, HIGHLIGHT_RADIUS, fill);
        }
        focus_ring(ui, &response, highlight, HIGHLIGHT_RADIUS);
        let color = if !enabled {
            c.disabled_icon
        } else if response.hovered() {
            c.text
        } else {
            c.muted_text
        };
        ui.painter().text(
            highlight.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            font,
            color,
        );
        response
    }
}

/// A visible keyboard-focus indicator (WCAG 2.4.7) for widgets that have no outline of their own.
pub fn focus_ring(ui: &egui::Ui, response: &egui::Response, rect: egui::Rect, radius: u8) {
    if response.has_focus() {
        let c = colors(ui);
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(2.0, c.focus),
            egui::StrokeKind::Inside,
        );
    }
}

/// The hover highlight inside a control segment: inset evenly, but never narrower than tall.
fn highlight_rect(rect: egui::Rect) -> egui::Rect {
    let height = rect.height() - 2.0 * HIGHLIGHT_INSET;
    let width = (rect.width() - 2.0 * HIGHLIGHT_INSET).max(height.min(rect.width() - 8.0));
    egui::Rect::from_center_size(rect.center(), egui::vec2(width, height))
}

/// A `[−] n [+]` stepper for the password counter; the number can also be dragged or typed.
///
/// Disabled, it shows 1, the counter that login names and answers always use.
pub fn counter_stepper(ui: &mut egui::Ui, counter: &mut NonZeroU32, width: f32, enabled: bool) {
    let c = colors(ui);
    let mut value = if enabled { counter.get() } else { 1 };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, FIELD_HEIGHT), egui::Sense::hover());
    ui.painter().rect_filled(rect, CORNER_RADIUS, c.control);

    let minus_rect = rect.with_max_x(rect.left() + STEPPER_SEGMENT);
    let plus_rect = rect.with_min_x(rect.right() - STEPPER_SEGMENT);
    let value_rect = rect
        .with_min_x(minus_rect.right())
        .with_max_x(plus_rect.left());

    let number_font = egui::FontId::proportional(TEXT_SIZE);
    let minus = IconButton::new("counter_minus", "\u{2212}", "Previous counter")
        .font(number_font.clone())
        .enabled(enabled && value > 1)
        .show(ui, minus_rect);
    if minus.clicked() {
        value -= 1;
    }
    ui.scope(|ui| {
        let counter_style = egui::TextStyle::Name("counter".into());
        let style = ui.style_mut();
        style
            .text_styles
            .insert(counter_style.clone(), egui::FontId::proportional(TEXT_SIZE));
        style.drag_value_text_style = counter_style;
        // Highlight the number like the buttons beside it: an inset pill, no outline.
        let value_highlight = value_rect.shrink2(egui::vec2(4.0, HIGHLIGHT_INSET));
        style.spacing.interact_size.y = value_highlight.height();
        let widgets = &mut style.visuals.widgets;
        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        widgets.inactive.bg_fill = Color32::TRANSPARENT;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.corner_radius = HIGHLIGHT_RADIUS.into();
            state.bg_stroke = egui::Stroke::NONE;
            state.expansion = 0.0;
        }
        if !enabled {
            ui.disable();
        }
        let number = ui
            .put(
                value_highlight,
                egui::DragValue::new(&mut value)
                    .range(1..=u32::MAX)
                    .speed(0.1),
            )
            .on_hover_text("Counter. Drag or type to change it.");
        focus_ring(ui, &number, value_highlight, HIGHLIGHT_RADIUS);
    });

    // Created after the number, so Tab visits the segments in the order they are drawn.
    let plus = IconButton::new("counter_plus", "+", "Next counter")
        .font(number_font)
        .enabled(enabled && value < u32::MAX)
        .show(ui, plus_rect);
    if plus.clicked() {
        value += 1;
    }
    if enabled && let Some(value) = NonZeroU32::new(value) {
        *counter = value;
    }

    // Dividers go on top so the hover fills of the segments don't cover them.
    let divider_y = egui::Rangef::new(rect.top() + 8.0, rect.bottom() - 8.0);
    let divider = egui::Stroke::new(1.0, c.divider);
    ui.painter().vline(minus_rect.right(), divider_y, divider);
    ui.painter().vline(plus_rect.left(), divider_y, divider);
}
