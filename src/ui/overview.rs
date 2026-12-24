// Página de resumen: estado del equipo, revisión rápida y acciones rápidas.
use eframe::egui::{self, RichText};

use super::clean::CleanPage;
use super::registry::RegPage;
use super::tools::Tool;
use super::widgets::{self, card};
use super::{Page, Shared};
use crate::jobs::{self, Job};
use crate::system::{self, Drive, Mem};
use crate::util::*;

pub struct Overview {
    os: String,
    cpu: String,
    gpus: Vec<String>,
    pc: String,
    drives: Vec<Drive>,
    mem: Mem,
    uptime: String,
    rb: (u64, u64),
    last_refresh: f64,
    checked: bool,
    startup_active: usize,
    ram_job: Option<Job<(usize, u64)>>,
    rp_job: Option<Job<Result<(), String>>>,
    ask_rb: bool,
    /// Unidades y papelera se consultan en segundo plano (un USB dormido puede tardar segundos).
    refresh_job: Option<Job<(Vec<Drive>, (u64, u64))>>,
    rb_job: Option<Job<(bool, u64, u64)>>,
}

impl Overview {
    pub fn new() -> Self {
        Self {
            os: system::os_name(),
            cpu: system::cpu_name(),
            gpus: system::gpu_names(),
            pc: system::computer_name(),
            drives: Vec::new(),
            mem: system::memory(),
            uptime: system::uptime(),
            rb: (0, 0),
            last_refresh: -100.0,
            checked: false,
            startup_active: 0,
            ram_job: None,
            rp_job: None,
            ask_rb: false,
            refresh_job: None,
            rb_job: None,
        }
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        self.mem = system::memory();
        self.uptime = system::uptime();
        if self.refresh_job.is_none() {
            self.refresh_job = Some(Job::spawn(ctx, |_| (system::drives(), system::recycle_bin_info())));
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &mut Shared, clean: &mut CleanPage, reg: &mut RegPage) {
        let now = ui.ctx().input(|i| i.time);
        if now - self.last_refresh > 4.0 {
            self.last_refresh = now;
            self.refresh(ui.ctx());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(4));
        if let Some(Ok((d, rb))) = jobs::take(&mut self.refresh_job) {
            self.drives = d;
            self.rb = rb;
        }
        if let Some(r) = jobs::take(&mut self.rb_job) {
            match r {
                Ok((true, size, items)) => {
                    sh.cfg.add_history(size, items, false);
                    sh.cfg.save();
                    sh.msg(format!("Papelera vaciada: {} liberados.", fmt_size(size)));
                }
                Ok((false, _, _)) => sh.msg("No se pudo vaciar la papelera."),
                Err(e) => sh.msg(e),
            }
            self.refresh(ui.ctx());
        }

        if let Some(r) = jobs::take(&mut self.ram_job) {
            match r {
                Ok((n, freed)) => sh.msg(format!("Memoria liberada: {} (se recortaron {} procesos).", fmt_size(freed), n)),
                Err(e) => sh.msg(format!("Error: {}", e)),
            }
            self.refresh(ui.ctx());
        }
        if let Some(r) = jobs::take(&mut self.rp_job) {
            match r {
                Ok(Ok(())) => sh.msg("Punto de restauración creado."),
                Ok(Err(e)) => sh.msg(format!("No se pudo crear el punto de restauración: {}", e)),
                Err(e) => sh.msg(format!("Error: {}", e)),
            }
        }

        widgets::title(ui, "Resumen", &format!("Equipo: {}", self.pc));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // ---------- Revisión rápida ----------
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("⚡ Revisión rápida").size(19.0).strong());
                        ui.label("Analiza archivos basura, problemas del registro y programas de inicio de una vez.");
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let busy = clean.busy() || reg.busy();
                        if widgets::primary(ui, "Revisar el equipo", !busy) {
                            clean.start_analysis(ui.ctx(), sh);
                            reg.start_scan(ui.ctx(), sh);
                            self.startup_active = crate::startup::list().iter().filter(|e| e.enabled).count();
                            self.checked = true;
                        }
                    });
                });
                if self.checked {
                    ui.add_space(10.0);
                    ui.columns(3, |cols| {
                        card(&mut cols[0], |ui| {
                            ui.set_min_height(120.0);
                            ui.label(RichText::new("💾 Espacio recuperable").strong());
                            if clean.job_an.is_some() || clean.job_cl.is_some() {
                                ui.spinner();
                            } else if let Some(a) = &clean.analysis {
                                ui.label(RichText::new(fmt_size(a.total)).size(28.0).strong().color(widgets::accent()));
                                ui.label(RichText::new(format!("{} archivos", fmt_num(a.count))).weak());
                                if ui.button("🗑 Limpiar ahora").clicked() {
                                    clean.request_clean(sh);
                                }
                            } else if let Some(s) = &clean.summary {
                                ui.label(RichText::new(format!("✔ {} liberados", fmt_size(s.freed))).size(18.0).color(widgets::accent()));
                            }
                        });
                        card(&mut cols[1], |ui| {
                            ui.set_min_height(120.0);
                            ui.label(RichText::new("🔧 Registro").strong());
                            if reg.busy() {
                                ui.spinner();
                            } else if reg.scanned {
                                let n = reg.issues.len();
                                ui.label(RichText::new(format!("{}", n)).size(28.0).strong().color(if n == 0 { widgets::accent() } else { widgets::warn_color() }));
                                ui.label(RichText::new(if n == 1 { "problema" } else { "problemas" }).weak());
                                if n > 0 {
                                    ui.horizontal(|ui| {
                                        if ui.button("Reparar").clicked() {
                                            reg.request_fix(sh);
                                        }
                                        if ui.button("Ver").clicked() {
                                            sh.goto = Some(Page::Registro);
                                        }
                                    });
                                }
                            } else {
                                ui.label(RichText::new("Sin revisar").weak());
                            }
                        });
                        card(&mut cols[2], |ui| {
                            ui.set_min_height(120.0);
                            ui.label(RichText::new("🚀 Inicio de Windows").strong());
                            let n = self.startup_active;
                            ui.label(RichText::new(format!("{}", n)).size(28.0).strong().color(if n > 10 { widgets::warn_color() } else { widgets::accent() }));
                            ui.label(RichText::new("programas se abren al encender").weak());
                            if ui.button("Revisar").clicked() {
                                sh.goto_tool = Some(Tool::Inicio);
                            }
                        });
                    });
                }
            });
            ui.add_space(10.0);

            // ---------- Sistema y unidades ----------
            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("🖥 Sistema").size(17.0).strong());
                    ui.add_space(4.0);
                    let row = |ui: &mut egui::Ui, k: &str, v: &str| {
                        ui.horizontal(|ui| {
                            ui.add_sized([96.0, 18.0], egui::Label::new(RichText::new(k).weak()));
                            ui.add(egui::Label::new(v).truncate()).on_hover_text(v);
                        });
                    };
                    row(ui, "Windows", &self.os);
                    row(ui, "Procesador", &self.cpu);
                    for g in &self.gpus {
                        row(ui, "Gráfica", g);
                    }
                    row(ui, "Encendido", &format!("desde hace {}", self.uptime));
                    row(ui, "Permisos", if sh.admin { "Administrador" } else { "Usuario normal" });
                    ui.add_space(6.0);
                    let used = self.mem.total.saturating_sub(self.mem.avail);
                    ui.label(RichText::new("Memoria RAM").weak());
                    widgets::usage_bar(
                        ui,
                        self.mem.load as f32 / 100.0,
                        format!("{} de {} en uso ({}%)", fmt_size(used), fmt_size(self.mem.total), self.mem.load),
                    );
                });
                card(&mut cols[1], |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("💽 Unidades").size(17.0).strong());
                    ui.add_space(4.0);
                    for d in &self.drives {
                        let used = d.total.saturating_sub(d.free);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(d.title()).strong());
                            ui.label(RichText::new(format!("{} · libres {}", d.fs, fmt_size(d.free))).weak());
                        });
                        widgets::usage_bar(
                            ui,
                            used as f32 / d.total.max(1) as f32,
                            format!("{} de {}", fmt_size(used), fmt_size(d.total)),
                        );
                        ui.add_space(4.0);
                    }
                });
            });
            ui.add_space(10.0);

            // ---------- Acciones rápidas ----------
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("⚡ Acciones rápidas").size(17.0).strong());
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let rb_text = format!("🗑 Vaciar papelera ({})", fmt_size(self.rb.0));
                    if ui.add_enabled(self.rb.1 > 0 && self.rb_job.is_none(), egui::Button::new(rb_text)).clicked() {
                        self.ask_rb = true;
                    }
                    if ui.add_enabled(self.ram_job.is_none(), egui::Button::new("♻ Liberar memoria RAM"))
                        .on_hover_text("Pide a todos los programas que suelten la memoria que no están usando.")
                        .clicked()
                    {
                        self.ram_job = Some(Job::spawn(ui.ctx(), |_| system::free_ram()));
                    }
                    if ui.button("🌐 Vaciar caché DNS").clicked() {
                        match system::flush_dns() {
                            Ok(()) => sh.msg("Caché DNS vaciada."),
                            Err(e) => sh.msg(format!("Error: {}", e)),
                        }
                    }
                    if ui
                        .add_enabled(self.rp_job.is_none(), egui::Button::new("⏪ Crear punto de restauración"))
                        .on_hover_text("Necesita administrador. Windows solo permite uno cada 24 h.")
                        .clicked()
                    {
                        self.rp_job = Some(Job::spawn(ui.ctx(), |_| system::create_restore_point("Barrendero - punto manual")));
                        sh.msg("Creando punto de restauración…");
                    }
                    if ui.button("📊 Analizar disco").clicked() {
                        sh.goto_tool = Some(Tool::Disco);
                    }
                    if ui
                        .button("💾 Buscar espacio oculto")
                        .on_hover_text("Discos virtuales, restos de compilación, hibernación y otras cosas grandes que no son archivos basura normales.")
                        .clicked()
                    {
                        sh.goto_tool = Some(Tool::Espacio);
                    }
                    if ui.button("📦 Desinstalar programas").clicked() {
                        sh.goto_tool = Some(Tool::Programas);
                    }
                });
                if self.ram_job.is_some() || self.rp_job.is_some() || self.rb_job.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Trabajando…");
                    });
                }
            });
            ui.add_space(10.0);

            // ---------- Estadísticas ----------
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("📈 Historial").size(17.0).strong());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_size(sh.cfg.total_freed)).size(24.0).strong().color(widgets::accent()));
                    ui.label(format!("liberados en total en {} limpiezas", sh.cfg.history.len()));
                });
                if let Some(h) = sh.cfg.history.first() {
                    ui.label(RichText::new(format!(
                        "Última limpieza: {} ({}{})",
                        h.date,
                        fmt_size(h.freed),
                        if h.auto { ", automática" } else { "" }
                    ))
                    .weak());
                }
            });
        });

        if self.ask_rb {
            let text = format!("Se vaciará la papelera: {} elementos, {}. No se puede deshacer.", fmt_num(self.rb.1), fmt_size(self.rb.0));
            match widgets::confirm(ui.ctx(), "¿Vaciar la papelera?", &text, "Vaciar") {
                Some(true) => {
                    self.ask_rb = false;
                    let (size, items) = self.rb;
                    self.rb_job = Some(Job::spawn(ui.ctx(), move |_| (system::empty_recycle_bin(), size, items)));
                    sh.msg("Vaciando la papelera…");
                }
                Some(false) => self.ask_rb = false,
                None => {}
            }
        }
    }
}
