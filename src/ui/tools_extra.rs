// Herramientas añadidas: actualizar programas, espacio oculto y anuncios de Windows.
use eframe::egui::{self, RichText, Ui};
use egui_extras::{Column, TableBuilder};

use super::widgets::{self, card};
use super::tools::Tool;
use super::Shared;
use crate::hogs::{self, Action, Done, Found, Hog};
use crate::jobs::{self, Job};
use crate::space::{self, HiddenSpace};
use crate::tweaks;
use crate::updater::{self, Upgrade};
use crate::util::*;

// =====================================================================
// Actualizar programas (winget)
// =====================================================================

#[derive(Default)]
pub struct UpdaterTool {
    list: Vec<Upgrade>,
    searched: bool,
    job: Option<Job<Result<Vec<Upgrade>, String>>>,
    up_job: Option<Job<Vec<(String, Result<(), String>)>>>,
    results: Vec<(String, Result<(), String>)>,
    ask: bool,
}

impl UpdaterTool {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(Ok(v)) => {
                    sh.msg(format!("{} programas tienen una versión nueva.", v.len()));
                    self.list = v;
                    self.searched = true;
                }
                Ok(Err(e)) => sh.msg(format!("Error: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.up_job) {
            if let Ok(res) = r {
                let ok = res.iter().filter(|x| x.1.is_ok()).count();
                sh.msg(format!("Actualizados {} de {} programas.", ok, res.len()));
                self.list.retain(|u| !res.iter().any(|(id, r)| *id == u.id && r.is_ok()));
                self.results = res;
            }
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Busca versiones nuevas de tus programas con winget, el gestor de paquetes que trae Windows. Sin anuncios ni cuentas.");
            ui.label(RichText::new("Algunos instaladores pedirán permiso de administrador. Cierra los programas que vayas a actualizar.").weak());
            ui.label(RichText::new(format!(
                "Si un instalador se queda colgado más de {} minutos se cierra y se sigue con el siguiente. «Cancelar» corta también el que esté en marcha.",
                updater::MAX_MINUTES
            )).weak());
            ui.horizontal(|ui| {
                let busy = self.job.is_some() || self.up_job.is_some();
                if widgets::primary(ui, "🔍 Buscar actualizaciones", !busy) {
                    self.results.clear();
                    self.job = Some(Job::spawn(ui.ctx(), |ctl| {
                        ctl.text("Consultando winget (puede tardar medio minuto)…");
                        updater::list()
                    }));
                }
                let n = self.list.iter().filter(|u| u.selected).count();
                if widgets::secondary(ui, &format!("⬆ Actualizar {} marcados", n), !busy && n > 0) {
                    self.ask = true;
                }
            });
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.up_job {
            widgets::job_status(ui, j);
        }
        if !self.results.is_empty() {
            egui::CollapsingHeader::new(RichText::new("Resultado de la última actualización").strong()).default_open(true).show(ui, |ui| {
                for (id, r) in &self.results {
                    match r {
                        Ok(()) => ui.label(RichText::new(format!("✔ {}", id)).color(widgets::accent())),
                        Err(e) => ui.label(RichText::new(format!("✖ {}: {}", id, e)).color(widgets::danger())),
                    };
                }
            });
        }
        if self.searched && self.list.is_empty() {
            ui.label(RichText::new("✔ Todo está actualizado.").color(widgets::accent()));
            return;
        }
        if self.list.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            if ui.small_button("Marcar todos").clicked() {
                self.list.iter_mut().for_each(|u| u.selected = true);
            }
            if ui.small_button("Desmarcar todos").clicked() {
                self.list.iter_mut().for_each(|u| u.selected = false);
            }
        });
        let list = &mut self.list;
        ui.push_id("upd_table", |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::exact(28.0))
                .column(Column::remainder().at_least(220.0).clip(true))
                .column(Column::initial(240.0).clip(true))
                .column(Column::initial(140.0).clip(true))
                .column(Column::initial(140.0).clip(true))
                .min_scrolled_height(0.0)
                .max_scroll_height(f32::INFINITY)
                .header(24.0, |mut h| {
                    for t in ["", "Programa", "Id", "Instalada", "Nueva"] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(28.0, list.len(), |mut row| {
                        let u = &mut list[row.index()];
                        row.col(|ui| {
                            ui.checkbox(&mut u.selected, "");
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(&u.name).strong()).truncate());
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&u.id).weak());
                        });
                        row.col(|ui| {
                            ui.label(&u.current);
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&u.available).color(widgets::accent()));
                        });
                    });
                });
        });
        if self.ask {
            let sel: Vec<Upgrade> = self.list.iter().filter(|u| u.selected).cloned().collect();
            let text = format!(
                "Se actualizarán {} programas, uno detrás de otro. Puede tardar varios minutos y algunos pedirán permiso.",
                sel.len()
            );
            match widgets::confirm(ui.ctx(), "¿Actualizar programas?", &text, "Actualizar") {
                Some(true) => {
                    self.ask = false;
                    self.up_job = Some(Job::spawn(ui.ctx(), move |ctl| {
                        let n = sel.len().max(1);
                        let mut res = Vec::new();
                        for (i, u) in sel.iter().enumerate() {
                            if ctl.cancelled() {
                                break;
                            }
                            let label = format!("Actualizando {} ({}/{})", u.name, i + 1, n);
                            ctl.set(label.clone(), i as f32 / n as f32);
                            let r = updater::upgrade(&u.id, &label, ctl);
                            let cancelled = matches!(&r, Err(e) if e == "cancelado");
                            res.push((u.id.clone(), r));
                            if cancelled {
                                break;
                            }
                        }
                        res
                    }));
                }
                Some(false) => self.ask = false,
                None => {}
            }
        }
    }
}

// =====================================================================
// Espacio oculto: hibernación, paginación, puntos de restauración, Windows.old
// =====================================================================

#[derive(Default)]
pub struct SpaceTool {
    info: Option<HiddenSpace>,
    job: Option<Job<HiddenSpace>>,
    act_job: Option<Job<Result<(), String>>>,
    hogs: Option<Found>,
    hog_scan: Option<Job<Found>>,
    hog_job: Option<Job<Result<Done, String>>>,
    ask_hog: Option<Hog>,
}

impl SpaceTool {
    /// Recoge resultados de la búsqueda y de la acción en marcha.
    fn poll_hogs(&mut self, ui: &Ui, sh: &mut Shared) {
        if self.hogs.is_none() && self.hog_scan.is_none() {
            self.hog_scan = Some(Job::spawn(ui.ctx(), hogs::scan));
        }
        if let Some(r) = jobs::take(&mut self.hog_scan) {
            if let Err(e) = &r {
                sh.msg(format!("Error al buscar: {}", e));
            }
            self.hogs = Some(r.unwrap_or_default());
        }
        if let Some(r) = jobs::take(&mut self.hog_job) {
            match r {
                Ok(Ok(d)) => {
                    if d.freed > 0 {
                        sh.cfg.add_history(d.freed, 0, false);
                        sh.cfg.save();
                    }
                    sh.msg(d.msg);
                }
                Ok(Err(e)) => sh.msg(format!("No se pudo: {}", e)),
                Err(e) => sh.msg(e),
            }
            self.hogs = None;
        }
    }

    fn hogs_card(&mut self, ui: &mut Ui, sh: &Shared) {
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("🔍 Cosas grandes que se pueden reducir").size(17.0).strong());
            if let Some(j) = &self.hog_scan {
                widgets::job_status(ui, j);
                return;
            }
            if let Some(j) = &self.hog_job {
                widgets::job_status(ui, j);
            }
            let Some(found) = &self.hogs else { return };
            let list = &found.hogs;
            if !found.partial.is_empty() {
                ui.label(
                    RichText::new(format!("{} tiene muchísimos archivos y solo se ha mirado una parte. Para verlo entero usa «Analizador de disco».", found.partial.join(", ")))
                        .color(widgets::warn_color()),
                );
            }
            if list.is_empty() {
                ui.label(RichText::new("✔ No hay nada grande de este tipo.").color(widgets::accent()));
                return;
            }
            ui.label(RichText::new("Nada de esto se borra solo: tú eliges qué hacer con cada cosa.").weak());
            let busy = self.hog_job.is_some();
            let mut ask = None;
            for h in list {
                let title = format!("{} {}   —   {}", h.icon, h.title, fmt_size(h.size));
                widgets::action_row(ui, &title, &h.detail, 230.0, |ui| {
                    if h.action != Action::Info {
                        let can = !busy && (!h.admin || sh.admin);
                        let text = if h.admin { format!("🛡 {}", h.button) } else { h.button.to_string() };
                        if ui
                            .add_enabled(can, egui::Button::new(text).min_size(egui::vec2(110.0, 30.0)))
                            .on_disabled_hover_text(if busy { "Espera a que termine lo que está en marcha" } else { "Necesita abrir Barrendero como administrador" })
                            .clicked()
                        {
                            ask = Some(h.clone());
                        }
                    }
                    if ui.add(egui::Button::new("Ver").min_size(egui::vec2(60.0, 30.0))).on_hover_text(h.path.display().to_string()).clicked() {
                        show_in_explorer(&h.path);
                    }
                });
            }
            if ask.is_some() {
                self.ask_hog = ask;
            }
        });
    }

    fn hog_dialog(&mut self, ui: &Ui, sh: &mut Shared) {
        let Some(h) = self.ask_hog.clone() else { return };
        match widgets::confirm(ui.ctx(), &h.title, &h.confirm, h.button) {
            Some(true) => {
                self.ask_hog = None;
                sh.msg(format!("{}…", h.title));
                self.hog_job = Some(Job::spawn(ui.ctx(), move |ctl| hogs::apply(&h, ctl)));
            }
            Some(false) => self.ask_hog = None,
            None => {}
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.info.is_none() && self.job.is_none() {
            self.job = Some(Job::spawn(ui.ctx(), |ctl| {
                ctl.text("Midiendo…");
                space::scan()
            }));
        }
        if let Some(Ok(i)) = jobs::take(&mut self.job) {
            self.info = Some(i);
        }
        if let Some(r) = jobs::take(&mut self.act_job) {
            match r {
                Ok(Ok(())) => sh.msg("Hecho."),
                Ok(Err(e)) => sh.msg(format!("No se pudo: {}", e)),
                Err(e) => sh.msg(e),
            }
            self.info = None;
        }
        self.poll_hogs(ui, sh);
        self.hog_dialog(ui, sh);
        ui.label(RichText::new("Cosas grandes que no aparecen en la limpieza normal.").weak());
        if !sh.admin {
            ui.label(RichText::new("🛡 La hibernación, los puntos de restauración y lo marcado con este escudo necesitan abrir Barrendero como administrador.").color(widgets::warn_color()));
        }
        if let Some(j) = &self.act_job {
            widgets::job_status(ui, j);
        }
        let info = self.info.clone();
        let busy = self.act_job.is_some();
        let mut action: Option<Box<dyn FnOnce() -> Result<(), String> + Send>> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            self.hogs_card(ui, sh);
            ui.add_space(8.0);
            let Some(info) = info else {
                if let Some(j) = &self.job {
                    widgets::job_status(ui, j);
                }
                return;
            };
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("😴 Hibernación (hiberfil.sys)").size(17.0).strong());
                let estado = if !info.hibernate_on {
                    "Desactivada".to_string()
                } else if info.hiber_reduced {
                    format!("Activada, tamaño reducido ({})", fmt_size(info.hiberfil))
                } else {
                    format!("Activada, completa ({})", fmt_size(info.hiberfil))
                };
                ui.label(format!("Estado: {}", estado));
                ui.label(RichText::new("Guarda la memoria en disco para «Hibernar» e «Inicio rápido». Desactivarla libera todo ese espacio; «reducida» mantiene el inicio rápido ocupando la mitad.").weak());
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui.add_enabled(info.hibernate_on, egui::Button::new("Desactivar")).clicked() {
                            action = Some(Box::new(|| space::set_hibernation("off")));
                        }
                        if ui.add_enabled(!(info.hibernate_on && info.hiber_reduced), egui::Button::new("Reducida (solo inicio rápido)")).clicked() {
                            action = Some(Box::new(|| space::set_hibernation("reduced")));
                        }
                        if ui.add_enabled(!(info.hibernate_on && !info.hiber_reduced), egui::Button::new("Completa")).clicked() {
                            action = Some(Box::new(|| space::set_hibernation("full")));
                        }
                    });
                });
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("📄 Memoria virtual (pagefile.sys / swapfile.sys)").size(17.0).strong());
                ui.label(format!("Ocupa {} + {}", fmt_size(info.pagefile), fmt_size(info.swapfile)));
                ui.label(RichText::new("Windows la gestiona solo; no se recomienda quitarla. Si quieres cambiar su tamaño, ábrelo aquí (pestaña Opciones avanzadas → Memoria virtual).").weak());
                if ui.button("Abrir opciones de rendimiento").clicked() {
                    shell_execute("open", "SystemPropertiesPerformance.exe", "");
                }
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("⏪ Puntos de restauración").size(17.0).strong());
                match (&info.shadow_used, &info.shadow_err) {
                    (Some(u), _) => ui.label(format!(
                        "Usan {} (máximo permitido: {})",
                        fmt_size(*u),
                        info.shadow_max.map(fmt_size).unwrap_or_default()
                    )),
                    (None, Some(e)) => ui.label(RichText::new(format!("No se pudo medir: {}", e)).weak()),
                    _ => ui.label(""),
                };
                ui.label(RichText::new("Puedes limitar cuánto disco pueden ocupar. Windows borra los más antiguos cuando se llena.").weak());
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        for p in [5u32, 10, 15] {
                            if ui.button(format!("Limitar al {}% de {}", p, system_drive())).clicked() {
                                action = Some(Box::new(move || space::limit_restore_space(p)));
                            }
                        }
                    });
                    if ui.button("Ver y borrar puntos").clicked() {
                        sh.goto_tool = Some(Tool::Restauracion);
                    }
                });
            });
            ui.add_space(8.0);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("🗂 Windows anterior (Windows.old)").size(17.0).strong());
                if info.old_windows.is_empty() {
                    ui.label(RichText::new("✔ No hay restos de una versión anterior de Windows.").color(widgets::accent()));
                } else {
                    for (p, s) in &info.old_windows {
                        ui.label(format!("{}  —  {}", p.display(), fmt_size(*s)));
                    }
                    ui.label(RichText::new("Se borra con el Liberador de espacio: pulsa «Limpiar archivos del sistema» y marca «Instalaciones anteriores de Windows». Después ya no podrás volver a la versión anterior.").weak());
                    if ui.button("Abrir Liberador de espacio").clicked() {
                        shell_execute("open", "cleanmgr.exe", "");
                    }
                }
            });
            ui.add_space(8.0);
            if ui.add_enabled(self.hog_job.is_none(), egui::Button::new("⟳ Volver a medir")).clicked() {
                self.info = None;
                self.hogs = None;
            }
        });
        if let Some(a) = action {
            self.act_job = Some(Job::spawn(ui.ctx(), move |_| a()));
        }
    }
}

// =====================================================================
// Anuncios de Windows
// =====================================================================

#[derive(Default)]
pub struct AdsTool {
    state: Vec<bool>,
}

impl AdsTool {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.state.len() != tweaks::TWEAKS.len() {
            self.state = tweaks::TWEAKS.iter().map(tweaks::is_blocked).collect();
        }
        let blocked = self.state.iter().filter(|b| **b).count();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Windows muestra publicidad y sugerencias en varios sitios. Aquí puedes quitarlas. Solo afecta a tu usuario y se puede deshacer.");
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} de {} quitados", blocked, tweaks::TWEAKS.len())).strong());
                if widgets::primary(ui, "🚫 Quitar todos los anuncios", blocked < tweaks::TWEAKS.len()) {
                    let mut err = None;
                    for t in tweaks::TWEAKS {
                        if let Err(e) = tweaks::block(t) {
                            err = Some(e);
                        }
                    }
                    sh.msg(match err {
                        None => "Anuncios de Windows desactivados. Algunos cambios se notan al reiniciar el Explorador o cerrar sesión.".into(),
                        Some(e) => format!("Algunos no se pudieron cambiar: {}", e),
                    });
                    self.state.clear();
                }
                if ui.button("Reiniciar el Explorador").on_hover_text("Aplica los cambios del menú Inicio y la búsqueda").clicked() {
                    std::thread::spawn(restart_explorer);
                    sh.msg("Reiniciando el Explorador…");
                }
            });
        });
        ui.add_space(6.0);
        let mut toggle: Option<(usize, bool)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (i, t) in tweaks::TWEAKS.iter().enumerate() {
                let off = self.state.get(i).copied().unwrap_or(false);
                widgets::action_row(ui, t.name, t.desc, 230.0, |ui| {
                    ui.add_sized(
                        [110.0, 24.0],
                        egui::Label::new(if off {
                            RichText::new("✔ Quitado").color(widgets::accent())
                        } else {
                            RichText::new("● Activo").color(widgets::warn_color())
                        }),
                    );
                    if ui.add_sized([100.0, 30.0], egui::Button::new(if off { "Restaurar" } else { "Quitar" })).clicked() {
                        toggle = Some((i, !off));
                    }
                });
            }
        });
        if let Some((i, block)) = toggle {
            let t = &tweaks::TWEAKS[i];
            let r = if block { tweaks::block(t) } else { tweaks::restore(t) };
            match r {
                Ok(()) => sh.msg(format!("{}: {}", t.name, if block { "quitado" } else { "restaurado" })),
                Err(e) => sh.msg(format!("No se pudo: {}", e)),
            }
            self.state.clear();
        }
    }
}
