// Interfaz: ventana principal, menú lateral y estilo.
pub mod clean;
pub mod disks;
pub mod options;
pub mod overview;
pub mod registry;
pub mod tools;
pub mod tools_extra;
pub mod widgets;

use eframe::egui::{self, Color32, FontFamily, FontId, RichText, TextStyle};

use crate::config::Config;
use crate::util;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Resumen,
    Limpieza,
    Registro,
    Herramientas,
    Discos,
    Opciones,
}

/// Estado compartido entre páginas.
pub struct Shared {
    pub cfg: Config,
    pub status: String,
    pub admin: bool,
    pub goto: Option<Page>,
    pub goto_tool: Option<tools::Tool>,
    pub rebuild_items: bool,
}

impl Shared {
    pub fn msg(&mut self, s: impl Into<String>) {
        self.status = s.into();
    }
}

pub struct App {
    page: Page,
    sh: Shared,
    overview: overview::Overview,
    clean: clean::CleanPage,
    reg: registry::RegPage,
    tools: tools::ToolsPage,
    disks: disks::DisksPage,
    options: options::OptionsPage,
    applied_dark: Option<bool>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        setup_fonts(&cc.egui_ctx);
        let cfg = Config::load();
        let clean = clean::CleanPage::new(&cfg);
        let reg = registry::RegPage::new(&cfg);
        Self {
            page: Page::Resumen,
            sh: Shared {
                cfg,
                status: "Listo.".into(),
                admin: util::is_admin(),
                goto: None,
                // Barrendero.exe --espacio abre directamente «Espacio oculto».
                goto_tool: std::env::args().any(|a| a.eq_ignore_ascii_case("--espacio")).then_some(tools::Tool::Espacio),
                rebuild_items: false,
            },
            overview: overview::Overview::new(),
            clean,
            reg,
            tools: tools::ToolsPage::default(),
            disks: disks::DisksPage::default(),
            options: options::OptionsPage::default(),
            applied_dark: None,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            ui.label(RichText::new("🗑").size(26.0).color(widgets::accent()));
            ui.label(RichText::new("Barrendero").size(24.0).strong());
        });
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Sin anuncios · solo para ti").small().weak());
        });
        ui.add_space(18.0);
        let pages = [
            (Page::Resumen, "🏠", "Resumen"),
            (Page::Limpieza, "🗑", "Limpieza"),
            (Page::Registro, "🔧", "Registro"),
            (Page::Herramientas, "🛠", "Herramientas"),
            (Page::Discos, "💽", "Discos"),
            (Page::Opciones, "⚙", "Opciones"),
        ];
        for (p, icon, text) in pages {
            let sel = self.page == p;
            let rt = RichText::new(format!("  {}   {}", icon, text)).size(16.5);
            let rt = if sel { rt.strong().color(Color32::WHITE) } else { rt };
            let btn = egui::Button::new(rt)
                .min_size(egui::vec2(ui.available_width() - 8.0, 40.0))
                .rounding(8.0)
                .fill(if sel { widgets::accent_dark() } else { Color32::TRANSPARENT })
                .stroke(egui::Stroke::NONE);
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                if ui.add(btn).clicked() {
                    self.page = p;
                }
            });
            ui.add_space(2.0);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(10.0);
            if self.sh.admin {
                ui.label(RichText::new("🛡 Modo administrador").color(widgets::accent()));
            } else {
                if ui
                    .add(egui::Button::new("🛡 Abrir como administrador").min_size(egui::vec2(ui.available_width() - 8.0, 30.0)))
                    .on_hover_text("Necesario para limpiar carpetas del sistema, reparar claves de HKLM, puntos de restauración, servicios…")
                    .clicked()
                {
                    self.sh.cfg.save();
                    if util::relaunch_as_admin("") {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    } else {
                        self.sh.msg("No se concedieron permisos de administrador.");
                    }
                }
                ui.label(RichText::new("Algunas opciones necesitan permisos de administrador.").small().weak());
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.applied_dark != Some(self.sh.cfg.dark) {
            apply_style(ctx, self.sh.cfg.dark);
            self.applied_dark = Some(self.sh.cfg.dark);
        }
        if self.sh.rebuild_items {
            self.sh.rebuild_items = false;
            self.clean.rebuild(&self.sh.cfg);
        }
        self.clean.poll(&mut self.sh);
        self.reg.poll(&mut self.sh);

        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(220.0)
            .frame(egui::Frame::none().fill(widgets::sidebar_bg(ctx)).inner_margin(egui::Margin::symmetric(8.0, 4.0)))
            .show(ctx, |ui| self.sidebar(ui));
        egui::TopBottomPanel::bottom("status")
            .frame(egui::Frame::none().fill(widgets::sidebar_bg(ctx)).inner_margin(egui::Margin::symmetric(14.0, 6.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&self.sh.status).small());
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(ctx.style().visuals.panel_fill).inner_margin(egui::Margin::same(18.0)))
            .show(ctx, |ui| match self.page {
                Page::Resumen => self.overview.ui(ui, &mut self.sh, &mut self.clean, &mut self.reg),
                Page::Limpieza => self.clean.ui(ui, &mut self.sh),
                Page::Registro => self.reg.ui(ui, &mut self.sh),
                Page::Herramientas => self.tools.ui(ui, &mut self.sh),
                Page::Discos => self.disks.ui(ui, &mut self.sh),
                Page::Opciones => self.options.ui(ui, &mut self.sh),
            });
        self.clean.dialogs(ctx, &mut self.sh);
        self.reg.dialogs(ctx, &mut self.sh);

        if let Some(p) = self.sh.goto.take() {
            self.page = p;
        }
        if let Some(t) = self.sh.goto_tool.take() {
            self.tools.tool = t;
            self.page = Page::Herramientas;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.sh.cfg.save();
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fdir = util::windir().join("Fonts");
    if let Ok(bytes) = std::fs::read(fdir.join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    // Símbolos extra de Windows como respaldo (después de los emoji de egui).
    if let Ok(bytes) = std::fs::read(fdir.join("seguisym.ttf")) {
        fonts.font_data.insert("segoe_sym".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Proportional).or_default().push("segoe_sym".into());
    }
    if let Ok(bytes) = std::fs::read(fdir.join("consola.ttf")) {
        fonts.font_data.insert("consolas".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    ctx.set_fonts(fonts);
}

fn apply_style(ctx: &egui::Context, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let accent = widgets::accent();
    v.selection.bg_fill = if dark { Color32::from_rgb(0x17, 0x7a, 0x55) } else { Color32::from_rgb(0xa8, 0xe6, 0xcb) };
    v.selection.stroke.color = if dark { Color32::WHITE } else { Color32::from_rgb(0x0b, 0x4f, 0x36) };
    v.hyperlink_color = accent;
    v.window_rounding = 12.0.into();
    v.widgets.noninteractive.rounding = 6.0.into();
    v.widgets.inactive.rounding = 6.0.into();
    v.widgets.hovered.rounding = 6.0.into();
    v.widgets.active.rounding = 6.0.into();
    v.widgets.open.rounding = 6.0.into();
    if dark {
        v.panel_fill = Color32::from_rgb(0x1c, 0x1f, 0x24);
        v.window_fill = Color32::from_rgb(0x24, 0x28, 0x2e);
        v.extreme_bg_color = Color32::from_rgb(0x15, 0x17, 0x1b);
        v.faint_bg_color = Color32::from_rgb(0x25, 0x29, 0x30);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x30, 0x35, 0x3d);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0x30, 0x35, 0x3d);
    } else {
        v.panel_fill = Color32::from_rgb(0xf6, 0xf7, 0xf9);
        v.window_fill = Color32::WHITE;
        v.faint_bg_color = Color32::WHITE;
        v.extreme_bg_color = Color32::from_rgb(0xff, 0xff, 0xff);
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0xe6, 0xe9, 0xee);
        v.widgets.inactive.bg_fill = Color32::from_rgb(0xe6, 0xe9, 0xee);
    }
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(11.0, 5.0);
        s.spacing.interact_size.y = 26.0;
        s.spacing.scroll.bar_width = 9.0;
        s.text_styles = [
            (TextStyle::Heading, FontId::proportional(25.0)),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
    });
}
