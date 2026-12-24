// Piezas de interfaz reutilizables.
use std::time::Duration;

use eframe::egui::{self, Align2, Color32, RichText, Ui};

use crate::jobs::Job;

pub fn accent() -> Color32 {
    Color32::from_rgb(0x22, 0xc5, 0x82)
}

pub fn accent_dark() -> Color32 {
    Color32::from_rgb(0x16, 0x8f, 0x5f)
}

pub fn warn_color() -> Color32 {
    Color32::from_rgb(0xf0, 0xa0, 0x30)
}

pub fn danger() -> Color32 {
    Color32::from_rgb(0xe0, 0x50, 0x50)
}

pub fn sidebar_bg(ctx: &egui::Context) -> Color32 {
    if ctx.style().visuals.dark_mode {
        Color32::from_rgb(0x16, 0x19, 0x1d)
    } else {
        Color32::from_rgb(0xe9, 0xec, 0xf0)
    }
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::none()
        .fill(ui.visuals().faint_bg_color)
        .rounding(10.0)
        .inner_margin(14.0)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .show(ui, add)
        .inner
}

/// Botón principal (verde).
pub fn primary(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let b = egui::Button::new(RichText::new(text).size(16.0).strong().color(Color32::WHITE))
        .fill(if enabled { accent_dark() } else { Color32::from_gray(90) })
        .min_size(egui::vec2(160.0, 38.0))
        .rounding(8.0);
    ui.add_enabled(enabled, b).clicked()
}

pub fn secondary(ui: &mut Ui, text: &str, enabled: bool) -> bool {
    let b = egui::Button::new(RichText::new(text).size(15.5)).min_size(egui::vec2(140.0, 38.0)).rounding(8.0);
    ui.add_enabled(enabled, b).clicked()
}

pub fn title(ui: &mut Ui, text: &str, sub: &str) {
    ui.label(RichText::new(text).size(26.0).strong());
    if !sub.is_empty() {
        ui.label(RichText::new(sub).weak());
    }
    ui.add_space(8.0);
}

pub fn usage_bar(ui: &mut Ui, frac: f32, text: String) {
    let color = if frac > 0.9 {
        danger()
    } else if frac > 0.75 {
        warn_color()
    } else {
        accent_dark()
    };
    ui.add(egui::ProgressBar::new(frac).fill(color).text(text));
}

/// Muestra el progreso de un trabajo con botón de cancelar.
pub fn job_status<T: Send + 'static>(ui: &mut Ui, job: &Job<T>) {
    let (t, f) = job.progress();
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(if t.is_empty() { "Trabajando…".to_string() } else { t });
        if ui.small_button("Cancelar").clicked() {
            job.cancel();
        }
    });
    if f > 0.0 {
        ui.add(egui::ProgressBar::new(f).show_percentage().fill(accent_dark()));
    }
    ui.ctx().request_repaint_after(Duration::from_millis(150));
}

/// Ventana de confirmación. Some(true) = aceptar, Some(false) = cancelar, None = sin respuesta.
pub fn confirm(ctx: &egui::Context, title: &str, text: &str, yes: &str) -> Option<bool> {
    let mut r = None;
    egui::Window::new(RichText::new(title).strong())
        .id(egui::Id::new(("confirm", title)))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(text);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if primary(ui, yes, true) {
                    r = Some(true);
                }
                if secondary(ui, "Cancelar", true) {
                    r = Some(false);
                }
            });
        });
    r
}

/// Fila con título y descripción a lo ancho y controles a la derecha (ancho fijo `right_w`).
pub fn action_row(ui: &mut Ui, title: &str, desc: &str, right_w: f32, right: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let w = (ui.available_width() - right_w).max(220.0);
        ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(w);
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(desc).weak());
        });
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, 44.0),
            egui::Layout::left_to_right(egui::Align::Center),
            right,
        );
    });
    ui.add_space(4.0);
    ui.separator();
}

/// Confirmación para acciones que borran datos: hay que escribir `expected` para poder aceptar.
pub fn confirm_typed(ctx: &egui::Context, title: &str, text: &str, expected: &str, input: &mut String) -> Option<bool> {
    let mut r = None;
    egui::Window::new(RichText::new(title).strong().color(danger()))
        .id(egui::Id::new(("confirm_typed", title)))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(500.0);
            ui.label(text);
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Para continuar escribe:  {}", expected)).strong());
            ui.add(egui::TextEdit::singleline(input).desired_width(260.0));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = input.trim().eq_ignore_ascii_case(expected);
                let b = egui::Button::new(RichText::new("Continuar").strong().color(Color32::WHITE))
                    .fill(if ok { danger() } else { Color32::from_gray(90) })
                    .min_size(egui::vec2(140.0, 36.0));
                if ui.add_enabled(ok, b).clicked() {
                    r = Some(true);
                }
                if secondary(ui, "Cancelar", true) {
                    r = Some(false);
                }
            });
        });
    r
}

pub fn path_label(ui: &mut Ui, p: &std::path::Path) {
    ui.add(egui::Label::new(p.display().to_string()).truncate()).on_hover_text(p.display().to_string());
}
