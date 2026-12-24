// Página de limpieza (archivos temporales, navegadores, aplicaciones…).
use eframe::egui::{self, Align2, RichText};
use egui_extras::{Column, TableBuilder};

use super::widgets::{self, card};
use super::Shared;
use crate::cleaner::{self, Analysis, CleanItem, CleanSummary, Options, Section};
use crate::jobs::{self, Job};
use crate::util::*;

#[derive(Clone)]
enum Mode {
    Normal,
    Skip(Vec<String>),
    Close(Vec<String>),
}

pub struct CleanPage {
    pub items: Vec<CleanItem>,
    pub analysis: Option<Analysis>,
    pub summary: Option<CleanSummary>,
    pub job_an: Option<Job<Analysis>>,
    pub job_cl: Option<Job<CleanSummary>>,
    detail: Option<usize>,
    ask_running: Option<Vec<String>>,
    ask_confirm: bool,
    pending: Option<Mode>,
    start_now: Option<Mode>,
}

impl CleanPage {
    pub fn new(cfg: &crate::config::Config) -> Self {
        Self {
            items: cleaner::build_items(cfg),
            analysis: None,
            summary: None,
            job_an: None,
            job_cl: None,
            detail: None,
            ask_running: None,
            ask_confirm: false,
            pending: None,
            start_now: None,
        }
    }

    pub fn rebuild(&mut self, cfg: &crate::config::Config) {
        self.items = cleaner::build_items(cfg);
        self.analysis = None;
        self.detail = None;
    }

    pub fn busy(&self) -> bool {
        self.job_an.is_some() || self.job_cl.is_some()
    }

    fn selected(&self, sh: &Shared) -> Vec<CleanItem> {
        self.items.iter().filter(|i| sh.cfg.is_on(&i.id, i.default_on)).cloned().collect()
    }

    pub fn start_analysis(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        if self.busy() {
            return;
        }
        let items = self.selected(sh);
        if items.is_empty() {
            sh.msg("No hay nada marcado para analizar.");
            return;
        }
        let opts = Options::from_cfg(&sh.cfg);
        self.summary = None;
        self.detail = None;
        self.job_an = Some(Job::spawn(ctx, move |ctl| cleaner::analyze(&items, &opts, ctl)));
        sh.msg("Analizando…");
    }

    pub fn request_clean(&mut self, sh: &mut Shared) {
        if self.busy() {
            return;
        }
        let items = self.selected(sh);
        if items.is_empty() {
            sh.msg("No hay nada marcado para limpiar.");
            return;
        }
        let running = cleaner::running_apps(&items);
        if !running.is_empty() {
            self.ask_running = Some(running);
        } else if sh.cfg.confirm_clean {
            self.pending = Some(Mode::Normal);
            self.ask_confirm = true;
        } else {
            self.start_now = Some(Mode::Normal);
        }
    }

    fn start_clean(&mut self, ctx: &egui::Context, sh: &mut Shared, mode: Mode) {
        let mut items = self.selected(sh);
        if let Mode::Skip(r) = &mode {
            items.retain(|i| !i.processes.iter().any(|p| r.iter().any(|x| x.eq_ignore_ascii_case(p))));
        }
        let close = if let Mode::Close(r) = &mode { r.clone() } else { Vec::new() };
        let opts = Options::from_cfg(&sh.cfg);
        self.summary = None;
        self.detail = None;
        self.job_cl = Some(Job::spawn(ctx, move |ctl| {
            if !close.is_empty() {
                ctl.set("Cerrando programas…", 0.0);
                close_programs(&close);
            }
            let an = cleaner::analyze(&items, &opts, ctl);
            if ctl.cancelled() {
                return CleanSummary { cancelled: true, ..Default::default() };
            }
            cleaner::clean(&items, &an, &opts, ctl)
        }));
        sh.msg("Limpiando…");
    }

    pub fn poll(&mut self, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.job_an) {
            match r {
                Ok(a) => {
                    sh.msg(format!("Análisis terminado: se pueden liberar {} ({} archivos).", fmt_size(a.total), fmt_num(a.count)));
                    self.analysis = Some(a);
                }
                Err(e) => sh.msg(format!("Error durante el análisis: {}", e)),
            }
        }
        if let Some(r) = jobs::take(&mut self.job_cl) {
            match r {
                Ok(s) => {
                    if s.freed > 0 || s.deleted > 0 {
                        sh.cfg.add_history(s.freed, s.deleted, false);
                        sh.cfg.save();
                    }
                    sh.msg(if s.cancelled {
                        format!("Limpieza cancelada. Liberado hasta ahora: {}", fmt_size(s.freed))
                    } else {
                        format!("Limpieza terminada: {} liberados.", fmt_size(s.freed))
                    });
                    self.analysis = None;
                    self.summary = Some(s);
                }
                Err(e) => sh.msg(format!("Error durante la limpieza: {}", e)),
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &mut Shared) {
        widgets::title(ui, "Limpieza", "Marca lo que quieras limpiar. «Analizar» solo mira; «Limpiar» borra.");
        egui::SidePanel::left("clean_items")
            .resizable(true)
            .default_width(350.0)
            .width_range(270.0..=560.0)
            .frame(egui::Frame::none().inner_margin(egui::Margin { left: 0.0, right: 12.0, top: 0.0, bottom: 0.0 }))
            .show_inside(ui, |ui| self.items_tree(ui, sh));
        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin { left: 14.0, right: 0.0, top: 0.0, bottom: 0.0 }))
            .show_inside(ui, |ui| self.results(ui, sh));
    }

    fn items_tree(&mut self, ui: &mut egui::Ui, sh: &mut Shared) {
        ui.horizontal(|ui| {
            if ui.button("✔ Recomendado").on_hover_text("Vuelve a la selección recomendada").clicked() {
                sh.cfg.selected.clear();
                sh.cfg.save();
            }
            if ui.button("Todo").clicked() {
                for it in &self.items {
                    sh.cfg.set_on(&it.id, true);
                }
                sh.cfg.save();
                sh.msg("Ojo: has marcado también cookies, historial y otros elementos con aviso ⚠.");
            }
            if ui.button("Nada").clicked() {
                for it in &self.items {
                    sh.cfg.set_on(&it.id, false);
                }
                sh.cfg.save();
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for sec in Section::ALL {
                let idx: Vec<usize> = self.items.iter().enumerate().filter(|(_, i)| i.section == sec).map(|(n, _)| n).collect();
                if idx.is_empty() {
                    continue;
                }
                egui::CollapsingHeader::new(RichText::new(sec.name()).size(17.0).strong())
                    .default_open(true)
                    .show(ui, |ui| {
                        let mut last_group = String::new();
                        for &n in &idx {
                            let it = &self.items[n];
                            if sec != Section::Windows && it.group != last_group {
                                last_group = it.group.clone();
                                let gids: Vec<(String, bool)> = idx
                                    .iter()
                                    .filter(|&&m| self.items[m].group == it.group)
                                    .map(|&m| (self.items[m].id.clone(), self.items[m].default_on))
                                    .collect();
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&it.group).strong().color(widgets::accent()));
                                    if gids.len() > 1 {
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("ninguno").clicked() {
                                                for (id, _) in &gids {
                                                    sh.cfg.set_on(id, false);
                                                }
                                                sh.cfg.save();
                                            }
                                            if ui.small_button("todos").clicked() {
                                                for (id, _) in &gids {
                                                    sh.cfg.set_on(id, true);
                                                }
                                                sh.cfg.save();
                                            }
                                        });
                                    }
                                });
                            }
                            let mut on = sh.cfg.is_on(&it.id, it.default_on);
                            let mut hover = it.desc.clone();
                            if let Some(w) = &it.warning {
                                hover.push_str(&format!("\n\n⚠ {}", w));
                            }
                            if it.admin {
                                hover.push_str("\n\n🛡 Necesita permisos de administrador para limpiarse por completo.");
                            }
                            if !it.processes.is_empty() {
                                hover.push_str(&format!("\n\nSe debe cerrar: {}", it.processes.join(", ")));
                            }
                            let resp = ui
                                .horizontal(|ui| {
                                    let r = ui.checkbox(&mut on, it.name.as_str());
                                    if it.warning.is_some() {
                                        ui.label(RichText::new("⚠").color(widgets::warn_color()));
                                    }
                                    if it.admin && !sh.admin {
                                        ui.label(RichText::new("🛡").weak());
                                    }
                                    r
                                })
                                .inner
                                .on_hover_text(hover);
                            if resp.changed() {
                                sh.cfg.set_on(&it.id, on);
                                sh.cfg.save();
                                if on {
                                    if let Some(w) = &it.warning {
                                        sh.msg(format!("⚠ {}: {}", it.label(), w));
                                    }
                                }
                            }
                        }
                    });
                ui.add_space(6.0);
            }
        });
    }

    fn results(&mut self, ui: &mut egui::Ui, sh: &mut Shared) {
        ui.horizontal(|ui| {
            let busy = self.busy();
            if widgets::secondary(ui, "🔍  Analizar", !busy) {
                self.start_analysis(ui.ctx(), sh);
            }
            if widgets::primary(ui, "🗑  Limpiar", !busy) {
                self.request_clean(sh);
            }
        });
        ui.add_space(10.0);
        if let Some(j) = &self.job_an {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.job_cl {
            widgets::job_status(ui, j);
        }

        if let Some(s) = &self.summary {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(if s.cancelled { "Limpieza cancelada" } else { "✔ Limpieza terminada" }).size(18.0).strong().color(widgets::accent()));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_size(s.freed)).size(34.0).strong());
                    ui.label(RichText::new("liberados").size(18.0));
                });
                ui.label(format!("{} archivos eliminados.", fmt_num(s.deleted)));
                if s.failed > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{} archivos no se pudieron borrar (están en uso o protegidos). Es normal.",
                            fmt_num(s.failed)
                        ))
                        .weak(),
                    );
                }
                egui::CollapsingHeader::new("Detalle por elemento").show(ui, |ui| {
                    egui::Grid::new("sum_grid").striped(true).num_columns(3).show(ui, |ui| {
                        for (label, freed, del, fail) in &s.per_item {
                            ui.label(label);
                            ui.label(fmt_size(*freed));
                            ui.label(if *fail > 0 {
                                format!("{} borrados, {} en uso", fmt_num(*del), fmt_num(*fail))
                            } else {
                                format!("{} borrados", fmt_num(*del))
                            });
                            ui.end_row();
                        }
                    });
                });
            });
            ui.add_space(10.0);
        }

        if let Some(an) = &self.analysis {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(fmt_size(an.total)).size(34.0).strong().color(widgets::accent()));
                    ui.vertical(|ui| {
                        ui.add_space(6.0);
                        ui.label(RichText::new("se pueden liberar").size(17.0));
                        ui.label(RichText::new(format!("{} archivos", fmt_num(an.count))).weak());
                    });
                });
            });
            ui.add_space(8.0);
            let mut order: Vec<usize> = (0..an.reports.len()).collect();
            order.sort_by_key(|&i| std::cmp::Reverse(an.reports[i].size));
            let mut open_detail = None;
            ui.push_id("an_table", |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::remainder().at_least(220.0).clip(true))
                    .column(Column::exact(100.0))
                    .column(Column::exact(100.0))
                    .column(Column::exact(70.0))
                    .min_scrolled_height(0.0)
                    .max_scroll_height(f32::INFINITY)
                    .header(24.0, |mut h| {
                        h.col(|ui| {
                            ui.strong("Elemento");
                        });
                        h.col(|ui| {
                            ui.strong("Archivos");
                        });
                        h.col(|ui| {
                            ui.strong("Tamaño");
                        });
                        h.col(|_| {});
                    })
                    .body(|body| {
                        body.rows(28.0, order.len(), |mut row| {
                            let i = order[row.index()];
                            let r = &an.reports[i];
                            row.col(|ui| {
                                ui.label(&r.label);
                                if let Some(n) = &r.note {
                                    ui.label(RichText::new(n).weak().small());
                                }
                            });
                            row.col(|ui| {
                                ui.label(fmt_num(r.count));
                            });
                            row.col(|ui| {
                                ui.label(RichText::new(fmt_size(r.size)).strong());
                            });
                            row.col(|ui| {
                                if !r.files.is_empty() && ui.small_button("Ver").clicked() {
                                    open_detail = Some(i);
                                }
                            });
                        });
                    });
            });
            if open_detail.is_some() {
                self.detail = open_detail;
            }
        } else if self.summary.is_none() && !self.busy() {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("¿Cómo funciona?").size(17.0).strong());
                ui.label("1. Marca a la izquierda lo que quieres limpiar (pasa el ratón por encima para ver qué hace cada cosa).");
                ui.label("2. Pulsa «Analizar» para ver cuánto espacio ocuparía, sin borrar nada.");
                ui.label("3. Pulsa «Limpiar» para borrar. Si hay programas abiertos que lo impiden, te preguntaré.");
                ui.add_space(6.0);
                ui.label(RichText::new("⚠ = conviene leer el aviso antes de marcarlo.   🛡 = necesita administrador.").weak());
            });
        }
    }

    /// Ventanas emergentes (se dibujan aunque se esté en otra página).
    pub fn dialogs(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        if let Some(mode) = self.start_now.take() {
            self.start_clean(ctx, sh, mode);
        }
        if let Some(apps) = self.ask_running.clone() {
            let mut choice: Option<Option<Mode>> = None;
            egui::Window::new(RichText::new("Hay programas abiertos").strong())
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(480.0);
                    ui.label("Para limpiar algunos de los elementos marcados hay que cerrar estos programas:");
                    ui.add_space(4.0);
                    for a in &apps {
                        ui.label(RichText::new(format!("  •  {}", a)).strong());
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new("Si los cierro, guarda antes lo que tengas abierto en ellos.").weak());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::primary(ui, "Cerrarlos y limpiar", true) {
                            choice = Some(Some(Mode::Close(apps.clone())));
                        }
                        if widgets::secondary(ui, "Limpiar sin ellos", true) {
                            choice = Some(Some(Mode::Skip(apps.clone())));
                        }
                        if widgets::secondary(ui, "Cancelar", true) {
                            choice = Some(None);
                        }
                    });
                });
            if let Some(c) = choice {
                self.ask_running = None;
                if let Some(mode) = c {
                    if sh.cfg.confirm_clean {
                        self.pending = Some(mode);
                        self.ask_confirm = true;
                    } else {
                        self.start_clean(ctx, sh, mode);
                    }
                }
            }
        }
        if self.ask_confirm {
            let sel = self.selected(sh);
            let warned: Vec<String> = sel.iter().filter(|i| i.warning.is_some()).map(|i| i.label()).collect();
            let mut text = match &self.analysis {
                Some(a) => format!("Se borrarán unos {} ({} archivos) de los elementos marcados.", fmt_size(a.total), fmt_num(a.count)),
                None => format!("Se borrarán los archivos de los {} elementos marcados.", sel.len()),
            };
            text.push_str(" Esta acción no se puede deshacer.");
            if !warned.is_empty() {
                text.push_str("\n\n⚠ Tienes marcados elementos con aviso:\n");
                for w in warned {
                    text.push_str(&format!("   • {}\n", w));
                }
            }
            match widgets::confirm(ctx, "¿Limpiar ahora?", &text, "🗑  Limpiar") {
                Some(true) => {
                    self.ask_confirm = false;
                    let mode = self.pending.take().unwrap_or(Mode::Normal);
                    self.start_clean(ctx, sh, mode);
                }
                Some(false) => {
                    self.ask_confirm = false;
                    self.pending = None;
                }
                None => {}
            }
        }
        if let (Some(i), Some(an)) = (self.detail, &self.analysis) {
            let Some(rep) = an.reports.get(i) else {
                self.detail = None;
                return;
            };
            let mut open = true;
            let mut exclude: Option<String> = None;
            egui::Window::new(RichText::new(format!("Archivos: {}", rep.label)).strong())
                .id(egui::Id::new("detail_win"))
                .open(&mut open)
                .default_size([820.0, 520.0])
                .show(ctx, |ui| {
                    ui.label(RichText::new(format!("{} archivos · {}", fmt_num(rep.files.len() as u64), fmt_size(rep.size))).weak());
                    ui.separator();
                    let row_h = 24.0;
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rep.files.len(), |ui, range| {
                        for (p, s) in &rep.files[range] {
                            ui.horizontal(|ui| {
                                if ui.small_button("📂").on_hover_text("Mostrar en el Explorador").clicked() {
                                    show_in_explorer(p);
                                }
                                if ui.small_button("Excluir").on_hover_text("No volver a borrar este archivo").clicked() {
                                    exclude = Some(p.display().to_string());
                                }
                                ui.add_sized([80.0, row_h], egui::Label::new(fmt_size(*s)));
                                widgets::path_label(ui, p);
                            });
                        }
                    });
                });
            if let Some(e) = exclude {
                if !sh.cfg.exclusions.contains(&e) {
                    sh.cfg.exclusions.push(e.clone());
                    sh.cfg.save();
                }
                sh.msg(format!("Excluido: {} (se aplicará en el próximo análisis)", e));
            }
            if !open {
                self.detail = None;
            }
        }
    }
}
