// Página del limpiador del registro.
use std::path::PathBuf;

use eframe::egui::{self, RichText};
use egui_extras::{Column, TableBuilder};

use super::widgets::{self, card};
use super::Shared;
use crate::jobs::{self, Job};
use crate::registry::{self, FixResult, Hive, RegCat, RegIssue};
use crate::util::*;

pub struct RegPage {
    pub issues: Vec<RegIssue>,
    pub job_scan: Option<Job<Vec<RegIssue>>>,
    job_fix: Option<Job<FixResult>>,
    ask_fix: bool,
    pub scanned: bool,
    backups: Vec<(PathBuf, String, u64)>,
    ask_restore: Option<PathBuf>,
    last: Option<String>,
}

impl RegPage {
    pub fn new(_cfg: &crate::config::Config) -> Self {
        Self {
            issues: Vec::new(),
            job_scan: None,
            job_fix: None,
            ask_fix: false,
            scanned: false,
            backups: registry::list_backups(),
            ask_restore: None,
            last: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.job_scan.is_some() || self.job_fix.is_some()
    }

    fn cat_on(sh: &Shared, c: RegCat) -> bool {
        sh.cfg.reg_categories.get(c.key()).copied().unwrap_or(true)
    }

    pub fn start_scan(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        if self.busy() {
            return;
        }
        let cats: Vec<RegCat> = RegCat::ALL.iter().copied().filter(|&c| Self::cat_on(sh, c)).collect();
        if cats.is_empty() {
            sh.msg("No hay ninguna categoría marcada.");
            return;
        }
        self.last = None;
        self.job_scan = Some(Job::spawn(ctx, move |ctl| registry::scan(&cats, ctl)));
        sh.msg("Buscando problemas en el registro…");
    }

    pub fn request_fix(&mut self, sh: &mut Shared) {
        if self.busy() {
            return;
        }
        if !self.issues.iter().any(|i| i.selected) {
            sh.msg("No hay problemas marcados para reparar.");
            return;
        }
        self.ask_fix = true;
    }

    pub fn poll(&mut self, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.job_scan) {
            match r {
                Ok(v) => {
                    sh.msg(format!("Búsqueda terminada: {} problemas encontrados.", v.len()));
                    self.issues = v;
                    self.scanned = true;
                }
                Err(e) => sh.msg(format!("Error: {}", e)),
            }
        }
        if let Some(r) = jobs::take(&mut self.job_fix) {
            match r {
                Ok(res) => {
                    let mut s = match &res.backup {
                        Some(b) => format!(
                            "Reparados {} problemas. Copia de seguridad: {}",
                            res.fixed,
                            b.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                        ),
                        None => format!(
                            "No se ha tocado nada: no se pudo crear la copia de seguridad ({}).",
                            res.backup_error.clone().unwrap_or_default()
                        ),
                    };
                    if res.failed > 0 && res.backup.is_some() {
                        s.push_str(&format!(
                            " {} no se pudieron reparar{}.",
                            res.failed,
                            if sh.admin { "" } else { " (abre Barrendero como administrador para las de HKLM)" }
                        ));
                    }
                    sh.msg(s.clone());
                    self.last = Some(s);
                    self.backups = registry::list_backups();
                    self.issues.clear();
                    self.scanned = false;
                }
                Err(e) => sh.msg(format!("Error: {}", e)),
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &mut Shared) {
        widgets::title(
            ui,
            "Registro",
            "Busca referencias a programas y archivos que ya no existen. Antes de reparar se guarda una copia .reg.",
        );
        egui::SidePanel::left("reg_cats")
            .resizable(false)
            .exact_width(300.0)
            .frame(egui::Frame::none().inner_margin(egui::Margin { left: 0.0, right: 12.0, top: 0.0, bottom: 0.0 }))
            .show_inside(ui, |ui| {
                ui.label(RichText::new("Qué buscar").size(17.0).strong());
                ui.add_space(4.0);
                for c in RegCat::ALL {
                    let mut on = Self::cat_on(sh, c);
                    if ui.checkbox(&mut on, c.name()).on_hover_text(c.desc()).changed() {
                        sh.cfg.reg_categories.insert(c.key().into(), on);
                        sh.cfg.save();
                    }
                }
                ui.add_space(14.0);
                egui::CollapsingHeader::new(RichText::new("Copias de seguridad").strong()).default_open(false).show(ui, |ui| {
                    if self.backups.is_empty() {
                        ui.label(RichText::new("Todavía no hay copias.").weak());
                    }
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (p, date, size) in &self.backups {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}  ({})", date, fmt_size(*size)));
                                if ui.small_button("Restaurar").clicked() {
                                    self.ask_restore = Some(p.clone());
                                }
                            });
                        }
                    });
                    if ui.button("📂 Abrir carpeta de copias").clicked() {
                        open_path(&registry::backup_dir());
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin { left: 14.0, right: 0.0, top: 0.0, bottom: 0.0 }))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let busy = self.busy();
                    if widgets::secondary(ui, "🔍  Buscar problemas", !busy) {
                        self.start_scan(ui.ctx(), sh);
                    }
                    let any = self.issues.iter().any(|i| i.selected);
                    if widgets::primary(ui, "🔧  Reparar marcados", !busy && any) {
                        self.request_fix(sh);
                    }
                });
                ui.add_space(8.0);
                if let Some(j) = &self.job_scan {
                    widgets::job_status(ui, j);
                }
                if let Some(j) = &self.job_fix {
                    widgets::job_status(ui, j);
                }
                if let Some(l) = &self.last {
                    card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(l).color(widgets::accent()));
                    });
                    ui.add_space(6.0);
                }
                if self.scanned && self.issues.is_empty() && !self.busy() {
                    card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("✔ No se han encontrado problemas.").size(17.0).color(widgets::accent()));
                    });
                }
                if !self.issues.is_empty() {
                    let sel = self.issues.iter().filter(|i| i.selected).count();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} problemas · {} marcados", self.issues.len(), sel)).strong());
                        if ui.small_button("Marcar todos").clicked() {
                            self.issues.iter_mut().for_each(|i| i.selected = true);
                        }
                        if ui.small_button("Desmarcar todos").clicked() {
                            self.issues.iter_mut().for_each(|i| i.selected = false);
                        }
                    });
                    if !sh.admin && self.issues.iter().any(|i| i.hive == Hive::Hklm) {
                        ui.label(
                            RichText::new("🛡 Las entradas HKLM solo se pueden reparar abriendo Barrendero como administrador.")
                                .color(widgets::warn_color()),
                        );
                    }
                    ui.add_space(4.0);
                    let issues = &mut self.issues;
                    ui.push_id("reg_table", |ui| {
                        TableBuilder::new(ui)
                            .striped(true)
                            .resizable(true)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::exact(28.0))
                            .column(Column::initial(200.0).at_least(120.0).clip(true))
                            .column(Column::initial(330.0).at_least(150.0).clip(true))
                            .column(Column::remainder().at_least(150.0).clip(true))
                            .min_scrolled_height(0.0)
                            .max_scroll_height(f32::INFINITY)
                            .header(24.0, |mut h| {
                                h.col(|_| {});
                                h.col(|ui| {
                                    ui.strong("Problema");
                                });
                                h.col(|ui| {
                                    ui.strong("Detalle");
                                });
                                h.col(|ui| {
                                    ui.strong("Clave del registro");
                                });
                            })
                            .body(|body| {
                                body.rows(26.0, issues.len(), |mut row| {
                                    let i = row.index();
                                    let is = &mut issues[i];
                                    row.col(|ui| {
                                        ui.checkbox(&mut is.selected, "");
                                    });
                                    row.col(|ui| {
                                        ui.label(is.cat.name());
                                    });
                                    row.col(|ui| {
                                        ui.add(egui::Label::new(&is.detail).truncate()).on_hover_text(&is.detail);
                                    });
                                    row.col(|ui| {
                                        let loc = is.location();
                                        ui.add(egui::Label::new(RichText::new(&loc).weak()).truncate()).on_hover_text(loc);
                                    });
                                });
                            });
                    });
                } else if !self.scanned && !self.busy() && self.last.is_none() {
                    card(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label("Pulsa «Buscar problemas». Solo se marcan como problema las entradas que apuntan a archivos o carpetas que ya no existen.");
                        ui.label(RichText::new("Si algo fuera mal, puedes deshacerlo desde «Copias de seguridad» (a la izquierda).").weak());
                    });
                }
            });
    }

    pub fn dialogs(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        if self.ask_fix {
            let n = self.issues.iter().filter(|i| i.selected).count();
            let text = format!(
                "Se repararán {} entradas del registro.\n\nAntes se guardará una copia de seguridad (.reg) para poder deshacerlo.",
                n
            );
            match widgets::confirm(ctx, "¿Reparar el registro?", &text, "🔧  Reparar") {
                Some(true) => {
                    self.ask_fix = false;
                    let sel: Vec<RegIssue> = self.issues.iter().filter(|i| i.selected).cloned().collect();
                    self.job_fix = Some(Job::spawn(ctx, move |ctl| registry::fix(&sel, ctl)));
                    sh.msg("Reparando el registro…");
                }
                Some(false) => self.ask_fix = false,
                None => {}
            }
        }
        if let Some(p) = self.ask_restore.clone() {
            let text = format!(
                "Se volverán a importar al registro las claves guardadas en:\n{}\n\n{}",
                p.display(),
                if sh.admin { "" } else { "Si la copia contiene claves HKLM, necesitas abrir Barrendero como administrador." }
            );
            match widgets::confirm(ctx, "¿Restaurar copia del registro?", &text, "Restaurar") {
                Some(true) => {
                    self.ask_restore = None;
                    match registry::restore_backup(&p) {
                        Ok(()) => sh.msg("Copia del registro restaurada."),
                        Err(e) => sh.msg(format!("No se pudo restaurar: {}", e)),
                    }
                }
                Some(false) => self.ask_restore = None,
                None => {}
            }
        }
    }
}
