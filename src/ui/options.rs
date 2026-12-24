// Página de opciones.
use eframe::egui::{self, RichText, Ui};

use super::widgets::{self, card};
use super::Shared;
use crate::config::IncludeFolder;
use crate::util::*;

#[derive(Default)]
pub struct OptionsPage {
    new_inc: IncludeFolder,
    new_cookie: String,
    cookie_job: Option<crate::jobs::Job<Vec<(String, u64)>>>,
    picker: Option<Vec<(String, u64, bool)>>,
    picker_filter: String,
}

impl OptionsPage {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        widgets::title(ui, "Opciones", "");
        let mut changed = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("General").size(17.0).strong());
                changed |= ui.checkbox(&mut sh.cfg.dark, "Tema oscuro").changed();
                changed |= ui.checkbox(&mut sh.cfg.confirm_clean, "Pedir confirmación antes de limpiar").changed();
                changed |= ui
                    .checkbox(&mut sh.cfg.temp_older_24h, "Borrar solo archivos temporales de más de 24 horas (recomendado)")
                    .on_hover_text("Evita borrar archivos que algún programa abierto esté usando ahora mismo.")
                    .changed();
                changed |= ui
                    .checkbox(&mut sh.cfg.secure_delete, "Borrado seguro: sobrescribir los archivos antes de borrarlos (más lento)")
                    .on_hover_text("Los archivos no se podrán recuperar con programas de recuperación. En SSD no aporta mucho.")
                    .changed();
            });
            ui.add_space(10.0);

            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Carpetas personalizadas para limpiar").size(17.0).strong());
                ui.label(RichText::new("Aparecen en Limpieza → «Carpetas personalizadas». Por seguridad no se admiten carpetas como C:\\, Windows, Archivos de programa o tu carpeta de usuario.").weak());
                let mut remove = None;
                for (i, inc) in sh.cfg.includes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("✖").clicked() {
                            remove = Some(i);
                        }
                        ui.label(RichText::new(&inc.path).strong());
                        let mut desc = Vec::new();
                        desc.push(if inc.recursive { "con subcarpetas" } else { "solo esa carpeta" });
                        if inc.remove_subdirs && inc.recursive {
                            desc.push("borra subcarpetas vacías");
                        }
                        let ext = if inc.exts.trim().is_empty() { "todos los archivos".to_string() } else { format!("solo: {}", inc.exts) };
                        ui.label(RichText::new(format!("({}, {})", desc.join(", "), ext)).weak());
                    });
                }
                if let Some(i) = remove {
                    sh.cfg.includes.remove(i);
                    changed = true;
                    sh.rebuild_items = true;
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("📁 Elegir carpeta…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            self.new_inc.path = p.display().to_string();
                        }
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.new_inc.path).hint_text("Ruta de la carpeta").desired_width(320.0));
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.new_inc.recursive, "Incluir subcarpetas");
                    ui.add_enabled(self.new_inc.recursive, egui::Checkbox::new(&mut self.new_inc.remove_subdirs, "Borrar subcarpetas que queden vacías"));
                    ui.label("Extensiones:");
                    ui.add(egui::TextEdit::singleline(&mut self.new_inc.exts).hint_text("p. ej. tmp, log (vacío = todo)").desired_width(170.0));
                });
                if ui.button("➕ Añadir").clicked() {
                    let p = std::path::PathBuf::from(self.new_inc.path.trim());
                    if self.new_inc.path.trim().is_empty() || !p.is_dir() {
                        sh.msg("Esa carpeta no existe.");
                    } else if is_protected_root(&p) {
                        sh.msg("Por seguridad no se puede limpiar esa carpeta entera.");
                    } else {
                        let mut inc = std::mem::take(&mut self.new_inc);
                        inc.path = p.display().to_string();
                        sh.cfg.includes.push(inc);
                        changed = true;
                        sh.rebuild_items = true;
                        sh.msg("Carpeta añadida a la limpieza.");
                    }
                }
            });
            ui.add_space(10.0);

            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Exclusiones").size(17.0).strong());
                ui.label(RichText::new("Archivos o carpetas que nunca se borrarán.").weak());
                let mut remove = None;
                for (i, e) in sh.cfg.exclusions.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("✖").clicked() {
                            remove = Some(i);
                        }
                        ui.label(e);
                    });
                }
                if let Some(i) = remove {
                    sh.cfg.exclusions.remove(i);
                    changed = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("➕ Excluir carpeta…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_folder() {
                            sh.cfg.exclusions.push(p.display().to_string());
                            changed = true;
                        }
                    }
                    if ui.button("➕ Excluir archivo…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            sh.cfg.exclusions.push(p.display().to_string());
                            changed = true;
                        }
                    }
                });
            });
            ui.add_space(10.0);

            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("🍪 Cookies a conservar").size(17.0).strong());
                ui.label(RichText::new("Al limpiar cookies de los navegadores se conservan las de estas webs, así no tienes que volver a iniciar sesión en ellas. Vale para subdominios (google.com incluye mail.google.com).").weak());
                let mut remove = None;
                ui.horizontal_wrapped(|ui| {
                    for (i, d) in sh.cfg.keep_cookies.iter().enumerate() {
                        if ui.button(format!("{}  ✖", d)).on_hover_text("Quitar").clicked() {
                            remove = Some(i);
                        }
                    }
                    if sh.cfg.keep_cookies.is_empty() {
                        ui.label(RichText::new("Ninguna: se borran todas las cookies.").weak());
                    }
                });
                if let Some(i) = remove {
                    sh.cfg.keep_cookies.remove(i);
                    changed = true;
                    sh.rebuild_items = true;
                }
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.new_cookie).hint_text("p. ej. google.com").desired_width(220.0));
                    if ui.button("➕ Añadir").clicked() {
                        let d = self.new_cookie.trim().trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").trim_matches('/').to_lowercase();
                        if !d.is_empty() && !sh.cfg.keep_cookies.contains(&d) {
                            sh.cfg.keep_cookies.push(d);
                            changed = true;
                            sh.rebuild_items = true;
                        }
                        self.new_cookie.clear();
                    }
                    if ui.add_enabled(self.cookie_job.is_none(), egui::Button::new("🔍 Elegir de mis cookies…")).clicked() {
                        let dbs = crate::cleaner::cookie_databases(&sh.cfg);
                        self.cookie_job = Some(crate::jobs::Job::spawn(ui.ctx(), move |_| crate::cookies::all_domains(&dbs)));
                    }
                    if self.cookie_job.is_some() {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(10.0);

            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Historial de limpiezas").size(17.0).strong());
                ui.label(format!("Total liberado: {}", fmt_size(sh.cfg.total_freed)));
                if sh.cfg.history.is_empty() {
                    ui.label(RichText::new("Todavía no hay limpiezas.").weak());
                }
                egui::Grid::new("hist_grid").striped(true).num_columns(3).spacing([20.0, 4.0]).show(ui, |ui| {
                    for h in sh.cfg.history.iter().take(25) {
                        ui.label(&h.date);
                        ui.label(fmt_size(h.freed));
                        ui.label(RichText::new(format!("{} archivos{}", fmt_num(h.files), if h.auto { " · automática" } else { "" })).weak());
                        ui.end_row();
                    }
                });
                if !sh.cfg.history.is_empty() && ui.small_button("Borrar historial").clicked() {
                    sh.cfg.history.clear();
                    sh.cfg.total_freed = 0;
                    changed = true;
                }
            });
            ui.add_space(10.0);

            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Datos del programa").size(17.0).strong());
                ui.label(RichText::new(format!("Configuración, copias del registro y registros en: {}", data_dir().display())).weak());
                if ui.button("📂 Abrir carpeta de datos").clicked() {
                    open_path(&data_dir());
                }
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Barrendero {} · hecho a medida, sin anuncios ni telemetría.", env!("CARGO_PKG_VERSION"))).weak().small());
            });
        });
        if let Some(r) = crate::jobs::take(&mut self.cookie_job) {
            if let Ok(v) = r {
                self.picker = Some(
                    v.into_iter()
                        .map(|(d, n)| {
                            let on = sh.cfg.keep_cookies.contains(&d);
                            (d, n, on)
                        })
                        .collect(),
                );
            }
        }
        if let Some(list) = &mut self.picker {
            let mut open = true;
            let mut save = false;
            egui::Window::new(RichText::new("Webs con cookies en tus navegadores").strong())
                .open(&mut open)
                .default_size([520.0, 560.0])
                .show(ui.ctx(), |ui| {
                    ui.label(RichText::new("Marca las webs en las que quieres seguir con la sesión iniciada.").weak());
                    ui.add(egui::TextEdit::singleline(&mut self.picker_filter).hint_text("🔍 Filtrar…").desired_width(f32::INFINITY));
                    let f = self.picker_filter.to_lowercase();
                    egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, false]).show(ui, |ui| {
                        for (d, n, on) in list.iter_mut().filter(|x| f.is_empty() || x.0.contains(&f)) {
                            ui.horizontal(|ui| {
                                ui.checkbox(on, RichText::new(d.as_str()).strong());
                                ui.label(RichText::new(format!("{} cookies", fmt_num(*n))).weak());
                            });
                        }
                    });
                    if widgets::primary(ui, "Guardar", true) {
                        save = true;
                    }
                });
            if save {
                for (d, _, on) in list.iter() {
                    let has = sh.cfg.keep_cookies.contains(d);
                    if *on && !has {
                        sh.cfg.keep_cookies.push(d.clone());
                    } else if !*on && has {
                        sh.cfg.keep_cookies.retain(|x| x != d);
                    }
                }
                sh.cfg.keep_cookies.sort();
                changed = true;
                sh.rebuild_items = true;
                sh.msg(format!("{} webs con cookies conservadas.", sh.cfg.keep_cookies.len()));
                open = false;
            }
            if !open {
                self.picker = None;
            }
        }
        if changed {
            sh.cfg.save();
        }
    }
}
