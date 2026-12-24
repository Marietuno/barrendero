// Página de herramientas: programas, inicio, analizador de disco, duplicados, etc.
use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};
use egui_extras::{Column, TableBuilder};

use super::tools_extra::{AdsTool, SpaceTool, UpdaterTool};
use super::widgets::{self, card};
use super::Shared;
use crate::disk::{self, DiskReport};
use crate::finders::{self, BrokenLink, DupGroup};
use crate::jobs::{self, Job};
use crate::programs::{self, Program};
use crate::schedule::{self, Freq};
use crate::startup::{self, ServiceEntry, StartupEntry, TaskEntry};
use crate::system::{self, Drive, RestorePoint};
use crate::util::*;
use crate::wiper::{self, WipeResult};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Programas,
    Actualizar,
    Inicio,
    Espacio,
    Anuncios,
    Disco,
    Duplicados,
    Vacias,
    Accesos,
    Restauracion,
    Borrador,
    Reparacion,
    Programar,
}

const TOOLS: [(Tool, &str); 13] = [
    (Tool::Programas, "📦 Programas"),
    (Tool::Actualizar, "⬆ Actualizar programas"),
    (Tool::Inicio, "🚀 Inicio"),
    (Tool::Espacio, "💾 Espacio oculto"),
    (Tool::Anuncios, "🚫 Anuncios de Windows"),
    (Tool::Disco, "📊 Analizador de disco"),
    (Tool::Duplicados, "📑 Duplicados"),
    (Tool::Vacias, "📁 Carpetas vacías"),
    (Tool::Accesos, "🔗 Accesos rotos"),
    (Tool::Restauracion, "⏪ Restauración"),
    (Tool::Borrador, "🔥 Borrador de disco"),
    (Tool::Reparacion, "⚕ Reparación"),
    (Tool::Programar, "⏰ Limpieza programada"),
];

#[derive(Default)]
pub struct ToolsPage {
    pub tool: Tool,
    programs: ProgramsTool,
    updater: UpdaterTool,
    space: SpaceTool,
    ads: AdsTool,
    startup: StartupTool,
    disk: DiskTool,
    dups: DupTool,
    empty: EmptyTool,
    links: LinksTool,
    restore: RestoreTool,
    wiper: WiperTool,
    repair: RepairTool,
    sched: SchedTool,
}

impl ToolsPage {
    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        widgets::title(ui, "Herramientas", "");
        ui.horizontal_wrapped(|ui| {
            for (t, name) in TOOLS {
                let sel = self.tool == t;
                let txt = if sel { RichText::new(name).strong().color(egui::Color32::WHITE) } else { RichText::new(name) };
                let b = egui::Button::new(txt).rounding(16.0).fill(if sel { widgets::accent_dark() } else { ui.visuals().widgets.inactive.weak_bg_fill });
                if ui.add(b).clicked() {
                    self.tool = t;
                }
            }
        });
        ui.separator();
        ui.add_space(4.0);
        match self.tool {
            Tool::Programas => self.programs.ui(ui, sh),
            Tool::Actualizar => self.updater.ui(ui, sh),
            Tool::Inicio => self.startup.ui(ui, sh),
            Tool::Espacio => self.space.ui(ui, sh),
            Tool::Anuncios => self.ads.ui(ui, sh),
            Tool::Disco => self.disk.ui(ui, sh),
            Tool::Duplicados => self.dups.ui(ui, sh),
            Tool::Vacias => self.empty.ui(ui, sh),
            Tool::Accesos => self.links.ui(ui, sh),
            Tool::Restauracion => self.restore.ui(ui, sh),
            Tool::Borrador => self.wiper.ui(ui, sh),
            Tool::Reparacion => self.repair.ui(ui, sh),
            Tool::Programar => self.sched.ui(ui, sh),
        }
    }
}

fn pick_folder() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_folder()
}

// =====================================================================
// Programas instalados
// =====================================================================

#[derive(Default)]
struct ProgramsTool {
    list: Vec<Program>,
    loaded: bool,
    job: Option<Job<(Vec<Program>, Option<String>)>>,
    filter: String,
    store: bool,
    sort: u8,
    ask_uninstall: Option<usize>,
    ask_remove: Option<usize>,
    store_job: Option<Job<Result<(), String>>>,
}

impl ProgramsTool {
    fn load(&mut self, ctx: &egui::Context) {
        let store = self.store;
        self.loaded = true;
        self.job = Some(Job::spawn(ctx, move |_| {
            let mut v = programs::list_win32();
            let mut err = None;
            if store {
                match programs::list_store() {
                    Ok(s) => v.extend(s),
                    Err(e) => err = Some(e),
                }
            }
            v.sort_by_key(|p| p.name.to_lowercase());
            (v, err)
        }));
    }

    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.loaded {
            self.load(ui.ctx());
        }
        if let Some(r) = jobs::take(&mut self.job) {
            if let Ok((v, err)) = r {
                self.list = v;
                if let Some(e) = err {
                    sh.msg(format!("No se pudieron leer las apps de la Tienda: {}", e));
                }
            }
        }
        if let Some(r) = jobs::take(&mut self.store_job) {
            match r {
                Ok(Ok(())) => sh.msg("Aplicación desinstalada."),
                Ok(Err(e)) => sh.msg(format!("No se pudo desinstalar: {}", e)),
                Err(e) => sh.msg(e),
            }
            self.load(ui.ctx());
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("🔍 Buscar programa o editor…").desired_width(260.0));
            if ui.checkbox(&mut self.store, "Incluir apps de la Tienda").changed() {
                self.load(ui.ctx());
            }
            if ui.button("⟳ Actualizar").clicked() {
                self.load(ui.ctx());
            }
            if ui.button("💾 Exportar lista").on_hover_text("Guarda la lista en un .txt en el Escritorio").clicked() {
                match programs::export(&self.list) {
                    Ok(p) => {
                        sh.msg(format!("Lista guardada en {}", p.display()));
                        show_in_explorer(&p);
                    }
                    Err(e) => sh.msg(format!("No se pudo guardar: {}", e)),
                }
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.store_job {
            widgets::job_status(ui, j);
        }
        let f = self.filter.to_lowercase();
        let mut idx: Vec<usize> = (0..self.list.len())
            .filter(|&i| f.is_empty() || self.list[i].name.to_lowercase().contains(&f) || self.list[i].publisher.to_lowercase().contains(&f))
            .collect();
        match self.sort {
            1 => idx.sort_by_key(|&i| std::cmp::Reverse(self.list[i].size)),
            2 => idx.sort_by(|&a, &b| self.list[b].date_sort.cmp(&self.list[a].date_sort)),
            3 => idx.sort_by_key(|&i| self.list[i].publisher.to_lowercase()),
            _ => {}
        }
        let total: u64 = idx.iter().map(|&i| self.list[i].size).sum();
        let orphans = self.list.iter().filter(|p| p.orphan).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} programas · {} en total", idx.len(), fmt_size(total))).weak());
            if orphans > 0 {
                ui.label(RichText::new(format!("· {} entradas huérfanas (⚠)", orphans)).color(widgets::warn_color()));
            }
        });
        let list = &self.list;
        let mut sort = self.sort;
        let mut act_un = None;
        let mut act_rm = None;
        ui.push_id("prog_table", |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::remainder().at_least(220.0).clip(true))
                .column(Column::initial(170.0).at_least(80.0).clip(true))
                .column(Column::initial(100.0).clip(true))
                .column(Column::initial(80.0))
                .column(Column::initial(90.0))
                .column(Column::exact(210.0))
                .min_scrolled_height(0.0)
                .max_scroll_height(f32::INFINITY)
                .header(26.0, |mut h| {
                    h.col(|ui| {
                        if ui.selectable_label(sort == 0, RichText::new("Nombre").strong()).clicked() {
                            sort = 0;
                        }
                    });
                    h.col(|ui| {
                        if ui.selectable_label(sort == 3, RichText::new("Editor").strong()).clicked() {
                            sort = 3;
                        }
                    });
                    h.col(|ui| {
                        ui.strong("Versión");
                    });
                    h.col(|ui| {
                        if ui.selectable_label(sort == 1, RichText::new("Tamaño").strong()).clicked() {
                            sort = 1;
                        }
                    });
                    h.col(|ui| {
                        if ui.selectable_label(sort == 2, RichText::new("Fecha").strong()).clicked() {
                            sort = 2;
                        }
                    });
                    h.col(|_| {});
                })
                .body(|body| {
                    body.rows(30.0, idx.len(), |mut row| {
                        let i = idx[row.index()];
                        let p = &list[i];
                        row.col(|ui| {
                            if p.orphan {
                                ui.label(RichText::new("⚠").color(widgets::warn_color()))
                                    .on_hover_text("El desinstalador y la carpeta ya no existen: es una entrada huérfana.");
                            }
                            if p.is_store() {
                                ui.label(RichText::new("Tienda").small().color(widgets::accent()));
                            }
                            ui.add(egui::Label::new(&p.name).truncate()).on_hover_text(&p.name);
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&p.publisher).truncate());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&p.version).truncate());
                        });
                        row.col(|ui| {
                            if p.size > 0 {
                                ui.label(fmt_size(p.size));
                            }
                        });
                        row.col(|ui| {
                            ui.label(&p.date);
                        });
                        row.col(|ui| {
                            if !p.orphan && ui.button("Desinstalar").clicked() {
                                act_un = Some(i);
                            }
                            if p.orphan && ui.button("Quitar de la lista").clicked() {
                                act_rm = Some(i);
                            }
                            if p.has_location && ui.small_button("📂").on_hover_text("Abrir carpeta").clicked() {
                                open_path(std::path::Path::new(p.location.trim()));
                            }
                        });
                    });
                });
        });
        self.sort = sort;
        if act_un.is_some() {
            self.ask_uninstall = act_un;
        }
        if act_rm.is_some() {
            self.ask_remove = act_rm;
        }

        if let Some(i) = self.ask_uninstall {
            if let Some(p) = self.list.get(i).cloned() {
                let text = format!("Se abrirá el desinstalador de «{}».\n\nSigue sus pasos y, al terminar, pulsa «Actualizar».", p.name);
                match widgets::confirm(ui.ctx(), "¿Desinstalar?", &text, "Desinstalar") {
                    Some(true) => {
                        self.ask_uninstall = None;
                        if p.is_store() {
                            let pc = p.clone();
                            self.store_job = Some(Job::spawn(ui.ctx(), move |_| programs::uninstall(&pc)));
                        } else {
                            match programs::uninstall(&p) {
                                Ok(()) => sh.msg(format!("Desinstalador de {} abierto. Pulsa «Actualizar» cuando termine.", p.name)),
                                Err(e) => sh.msg(format!("No se pudo abrir el desinstalador: {}", e)),
                            }
                        }
                    }
                    Some(false) => self.ask_uninstall = None,
                    None => {}
                }
            } else {
                self.ask_uninstall = None;
            }
        }
        if let Some(i) = self.ask_remove {
            if let Some(p) = self.list.get(i).cloned() {
                let text = format!("«{}» ya no está instalado pero sigue en la lista. ¿Quitar la entrada?", p.name);
                match widgets::confirm(ui.ctx(), "¿Quitar de la lista?", &text, "Quitar") {
                    Some(true) => {
                        self.ask_remove = None;
                        match programs::remove_entry(&p) {
                            Ok(()) => {
                                sh.msg(format!("Entrada de {} eliminada.", p.name));
                                self.list.remove(i);
                            }
                            Err(e) => sh.msg(format!("No se pudo quitar: {}", e)),
                        }
                    }
                    Some(false) => self.ask_remove = None,
                    None => {}
                }
            } else {
                self.ask_remove = None;
            }
        }
    }
}

// =====================================================================
// Inicio: programas, tareas programadas y servicios
// =====================================================================

#[derive(Default)]
struct StartupTool {
    sub: u8,
    entries: Vec<StartupEntry>,
    loaded: bool,
    tasks: Vec<TaskEntry>,
    tasks_job: Option<Job<Result<Vec<TaskEntry>, String>>>,
    tasks_loaded: bool,
    services: Vec<ServiceEntry>,
    svc_job: Option<Job<Result<Vec<ServiceEntry>, String>>>,
    svc_loaded: bool,
    svc_filter: String,
    action_job: Option<Job<(u8, Result<(), String>)>>,
    ask_delete: Option<usize>,
    ask_delete_task: Option<usize>,
}

impl StartupTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.loaded {
            self.entries = startup::list();
            self.loaded = true;
        }
        if let Some(r) = jobs::take(&mut self.tasks_job) {
            match r {
                Ok(Ok(v)) => self.tasks = v,
                Ok(Err(e)) => sh.msg(format!("No se pudieron leer las tareas: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.svc_job) {
            match r {
                Ok(Ok(v)) => self.services = v,
                Ok(Err(e)) => sh.msg(format!("No se pudieron leer los servicios: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.action_job) {
            match r {
                Ok((kind, Ok(()))) => {
                    sh.msg("Hecho.");
                    if kind == 1 {
                        self.tasks_loaded = false;
                    } else {
                        self.svc_loaded = false;
                    }
                }
                Ok((_, Err(e))) => sh.msg(format!(
                    "No se pudo: {}{}",
                    e.lines().next().unwrap_or(""),
                    if sh.admin { "" } else { " (prueba a abrir Barrendero como administrador)" }
                )),
                Err(e) => sh.msg(e),
            }
        }

        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.sub, 0, RichText::new("Programas al iniciar Windows").strong());
            ui.selectable_value(&mut self.sub, 1, RichText::new("Tareas programadas").strong());
            ui.selectable_value(&mut self.sub, 2, RichText::new("Servicios").strong());
        });
        ui.add_space(4.0);
        match self.sub {
            0 => self.ui_entries(ui, sh),
            1 => self.ui_tasks(ui, sh),
            _ => self.ui_services(ui, sh),
        }
    }

    fn ui_entries(&mut self, ui: &mut Ui, sh: &mut Shared) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Desactivar un programa no lo borra: simplemente no se abre al encender (igual que en el Administrador de tareas).").weak());
            if ui.button("⟳ Actualizar").clicked() {
                self.entries = startup::list();
            }
        });
        let mut toggle: Option<(usize, bool)> = None;
        let mut del: Option<usize> = None;
        let entries = &self.entries;
        ui.push_id("startup_table", |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::exact(110.0))
                .column(Column::initial(220.0).at_least(120.0).clip(true))
                .column(Column::initial(190.0).clip(true))
                .column(Column::remainder().at_least(200.0).clip(true))
                .column(Column::exact(130.0))
                .min_scrolled_height(0.0)
                .max_scroll_height(f32::INFINITY)
                .header(24.0, |mut h| {
                    for t in ["Estado", "Nombre", "Ubicación", "Comando", ""] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(30.0, entries.len(), |mut row| {
                        let i = row.index();
                        let e = &entries[i];
                        row.col(|ui| {
                            let mut on = e.enabled;
                            if ui.checkbox(&mut on, if e.enabled { "Activo" } else { "Desactivado" }).changed() {
                                toggle = Some((i, on));
                            }
                        });
                        row.col(|ui| {
                            if e.missing {
                                ui.label(RichText::new("⚠").color(widgets::warn_color())).on_hover_text("El programa ya no existe");
                            }
                            ui.add(egui::Label::new(RichText::new(&e.name).strong()).truncate());
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&e.location).weak());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&e.command).truncate()).on_hover_text(&e.command);
                        });
                        row.col(|ui| {
                            if ui.button("Eliminar").clicked() {
                                del = Some(i);
                            }
                            if let Some(exe) = command_exe(&e.command) {
                                if ui.small_button("📂").on_hover_text("Mostrar el programa").clicked() {
                                    show_in_explorer(std::path::Path::new(&exe));
                                }
                            }
                        });
                    });
                });
        });
        if let Some((i, on)) = toggle {
            match startup::set_enabled(&self.entries[i], on) {
                Ok(()) => {
                    sh.msg(format!("{} {}.", self.entries[i].name, if on { "se abrirá al iniciar" } else { "ya no se abrirá al iniciar" }));
                    self.entries[i].enabled = on;
                }
                Err(e) => sh.msg(format!("No se pudo cambiar: {}", e)),
            }
        }
        if del.is_some() {
            self.ask_delete = del;
        }
        if let Some(i) = self.ask_delete {
            let Some(e) = self.entries.get(i).cloned() else {
                self.ask_delete = None;
                return;
            };
            let text = format!(
                "Se quitará «{}» del inicio de Windows (el programa no se desinstala).\nSi solo quieres que no arranque, es mejor desactivarlo.",
                e.name
            );
            match widgets::confirm(ui.ctx(), "¿Eliminar del inicio?", &text, "Eliminar") {
                Some(true) => {
                    self.ask_delete = None;
                    match startup::delete(&e) {
                        Ok(()) => {
                            sh.msg(format!("{} eliminado del inicio.", e.name));
                            self.entries = startup::list();
                        }
                        Err(err) => sh.msg(format!("No se pudo eliminar: {}", err)),
                    }
                }
                Some(false) => self.ask_delete = None,
                None => {}
            }
        }
    }

    fn ui_tasks(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.tasks_loaded && self.tasks_job.is_none() {
            self.tasks_loaded = true;
            self.tasks_job = Some(Job::spawn(ui.ctx(), |_| startup::list_tasks()));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tareas que no son de Microsoft (actualizadores, lanzadores…).").weak());
            if ui.button("⟳ Actualizar").clicked() {
                self.tasks_loaded = false;
            }
        });
        if let Some(j) = &self.tasks_job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.action_job {
            widgets::job_status(ui, j);
        }
        let busy = self.action_job.is_some();
        let mut act: Option<(usize, u8)> = None;
        let tasks = &self.tasks;
        ui.push_id("tasks_table", |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::exact(110.0))
                .column(Column::initial(240.0).clip(true))
                .column(Column::initial(140.0).clip(true))
                .column(Column::remainder().at_least(200.0).clip(true))
                .column(Column::exact(190.0))
                .min_scrolled_height(0.0)
                .max_scroll_height(f32::INFINITY)
                .header(24.0, |mut h| {
                    for t in ["Estado", "Nombre", "Carpeta", "Acción", ""] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(30.0, tasks.len(), |mut row| {
                        let i = row.index();
                        let t = &tasks[i];
                        row.col(|ui| {
                            ui.label(t.state_es());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(&t.name).strong()).truncate()).on_hover_text(&t.name);
                        });
                        row.col(|ui| {
                            ui.label(RichText::new(&t.path).weak());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(&t.exec).truncate()).on_hover_text(&t.exec);
                        });
                        row.col(|ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if ui.button(if t.enabled() { "Desactivar" } else { "Activar" }).clicked() {
                                    act = Some((i, if t.enabled() { 0 } else { 1 }));
                                }
                                if ui.button("Eliminar").clicked() {
                                    act = Some((i, 2));
                                }
                            });
                        });
                    });
                });
        });
        if let Some((i, a)) = act {
            if a == 2 {
                self.ask_delete_task = Some(i);
            } else if let Some(t) = self.tasks.get(i).cloned() {
                self.action_job = Some(Job::spawn(ui.ctx(), move |_| (1, startup::set_task_enabled(&t, a == 1))));
            }
        }
        if let Some(i) = self.ask_delete_task {
            let Some(t) = self.tasks.get(i).cloned() else {
                self.ask_delete_task = None;
                return;
            };
            match widgets::confirm(ui.ctx(), "¿Eliminar tarea?", &format!("Se eliminará la tarea programada «{}».", t.name), "Eliminar") {
                Some(true) => {
                    self.ask_delete_task = None;
                    self.action_job = Some(Job::spawn(ui.ctx(), move |_| (1, startup::delete_task(&t))));
                    sh.msg("Eliminando tarea…");
                }
                Some(false) => self.ask_delete_task = None,
                None => {}
            }
        }
    }

    fn ui_services(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.svc_loaded && self.svc_job.is_none() {
            self.svc_loaded = true;
            self.svc_job = Some(Job::spawn(ui.ctx(), |_| startup::list_services()));
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Servicios de otros fabricantes. «Manual» = solo arranca cuando un programa lo necesita.").weak());
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.svc_filter).hint_text("🔍 Buscar servicio…").desired_width(240.0));
            if ui.button("⟳ Actualizar").clicked() {
                self.svc_loaded = false;
            }
            if !sh.admin {
                ui.label(RichText::new("🛡 Cambiar servicios necesita administrador.").color(widgets::warn_color()));
            }
        });
        if let Some(j) = &self.svc_job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.action_job {
            widgets::job_status(ui, j);
        }
        let busy = self.action_job.is_some();
        let f = self.svc_filter.to_lowercase();
        let idx: Vec<usize> = (0..self.services.len())
            .filter(|&i| f.is_empty() || self.services[i].display.to_lowercase().contains(&f) || self.services[i].name.to_lowercase().contains(&f))
            .collect();
        let mut act: Option<(usize, &'static str)> = None;
        let svcs = &self.services;
        ui.push_id("svc_table", |ui| {
            TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .column(Column::initial(260.0).at_least(150.0).clip(true))
                .column(Column::exact(95.0))
                .column(Column::exact(105.0))
                .column(Column::remainder().at_least(150.0).clip(true))
                .column(Column::exact(330.0))
                .min_scrolled_height(0.0)
                .max_scroll_height(f32::INFINITY)
                .header(24.0, |mut h| {
                    for t in ["Servicio", "Estado", "Inicio", "Ruta", ""] {
                        h.col(|ui| {
                            ui.strong(t);
                        });
                    }
                })
                .body(|body| {
                    body.rows(30.0, idx.len(), |mut row| {
                        let i = idx[row.index()];
                        let s = &svcs[i];
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(&s.display).strong()).truncate()).on_hover_text(&s.name);
                        });
                        row.col(|ui| {
                            ui.label(if s.running() {
                                RichText::new("En marcha").color(widgets::accent())
                            } else {
                                RichText::new("Detenido").weak()
                            });
                        });
                        row.col(|ui| {
                            ui.label(s.start_es());
                        });
                        row.col(|ui| {
                            ui.add(egui::Label::new(RichText::new(&s.path).weak()).truncate()).on_hover_text(&s.path);
                        });
                        row.col(|ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if ui.add_enabled(s.start != "Auto", egui::Button::new("Automático").small()).clicked() {
                                    act = Some((i, "Automatic"));
                                }
                                if ui.add_enabled(s.start != "Manual", egui::Button::new("Manual").small()).clicked() {
                                    act = Some((i, "Manual"));
                                }
                                if ui.add_enabled(s.start != "Disabled", egui::Button::new("Deshabilitar").small()).clicked() {
                                    act = Some((i, "Disabled"));
                                }
                                if ui.add(egui::Button::new(if s.running() { "Detener" } else { "Iniciar" }).small()).clicked() {
                                    act = Some((i, if s.running() { "stop" } else { "start" }));
                                }
                            });
                        });
                    });
                });
        });
        if let Some((i, a)) = act {
            if let Some(s) = self.services.get(i).cloned() {
                self.action_job = Some(Job::spawn(ui.ctx(), move |_| {
                    let r = match a {
                        "stop" => startup::service_run(&s, false),
                        "start" => startup::service_run(&s, true),
                        mode => startup::set_service_start(&s, mode),
                    };
                    (2, r)
                }));
            }
        }
    }
}

// =====================================================================
// Analizador de disco
// =====================================================================

#[derive(Default)]
struct DiskTool {
    drives: Vec<Drive>,
    root: String,
    job: Option<Job<DiskReport>>,
    report: Option<DiskReport>,
    cur: Option<PathBuf>,
    view: u8,
    ask_delete: Option<PathBuf>,
}

impl DiskTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.drives.is_empty() {
            self.drives = system::drives();
            if let Some(d) = self.drives.first() {
                self.root = d.root.clone();
            }
        }
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(rep) => {
                    sh.msg(format!("Análisis de {}: {} en {} archivos.", rep.root.display(), fmt_size(rep.total), fmt_num(rep.files)));
                    self.cur = Some(rep.root.clone());
                    self.report = Some(rep);
                }
                Err(e) => sh.msg(e),
            }
        }
        ui.horizontal(|ui| {
            ui.label("Analizar:");
            egui::ComboBox::new("disk_root", "")
                .selected_text(self.root.clone())
                .width(260.0)
                .show_ui(ui, |ui| {
                    for d in &self.drives {
                        ui.selectable_value(&mut self.root, d.root.clone(), format!("{}  —  {} libres", d.title(), fmt_size(d.free)));
                    }
                });
            if ui.button("📁 Elegir carpeta…").clicked() {
                if let Some(p) = pick_folder() {
                    self.root = p.display().to_string();
                }
            }
            if widgets::primary(ui, "📊 Analizar", self.job.is_none()) {
                let root = PathBuf::from(&self.root);
                self.report = None;
                self.job = Some(Job::spawn(ui.ctx(), move |ctl| disk::analyze(root, ctl)));
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        let Some(rep) = &self.report else {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label("Elige una unidad o carpeta y pulsa «Analizar» para ver qué ocupa más espacio.");
                ui.label(RichText::new("Analizar un disco entero puede tardar uno o dos minutos. Como administrador verás también las carpetas protegidas.").weak());
            });
            return;
        };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(fmt_size(rep.total)).size(22.0).strong().color(widgets::accent()));
            ui.label(format!("en {} archivos", fmt_num(rep.files)));
            if rep.cancelled {
                ui.label(RichText::new("(análisis cancelado: resultados parciales)").color(widgets::warn_color()));
            }
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.view, 0, RichText::new("📁 Carpetas").strong());
            ui.selectable_value(&mut self.view, 1, RichText::new("📄 Archivos más grandes").strong());
            ui.selectable_value(&mut self.view, 2, RichText::new("🗂 Por tipo").strong());
        });
        ui.separator();
        let mut goto: Option<PathBuf> = None;
        match self.view {
            0 => {
                let cur = self.cur.clone().unwrap_or_else(|| rep.root.clone());
                let cur_size = rep.dirs.get(&cur).map(|n| n.size).unwrap_or(0).max(1);
                ui.horizontal(|ui| {
                    if ui.add_enabled(cur != rep.root, egui::Button::new("⬆ Subir")).clicked() {
                        goto = cur.parent().map(|p| p.to_path_buf());
                    }
                    if ui.button("📂").on_hover_text("Abrir en el Explorador").clicked() {
                        open_path(&cur);
                    }
                    ui.label(RichText::new(cur.display().to_string()).strong());
                    ui.label(RichText::new(fmt_size(cur_size)).weak());
                });
                let empty: Vec<PathBuf> = Vec::new();
                let children: &Vec<PathBuf> = rep.children.get(&cur).unwrap_or(&empty);
                let child_sum: u64 = children.iter().map(|c| rep.dirs.get(c).map(|n| n.size).unwrap_or(0)).sum();
                let own_files = cur_size.saturating_sub(child_sum);
                let row_h = 28.0;
                let n = children.len() + 1;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, n, |ui, range| {
                    for r in range {
                        ui.horizontal(|ui| {
                            if r == children.len() {
                                ui.add_sized([180.0, 20.0], egui::ProgressBar::new(own_files as f32 / cur_size as f32).fill(widgets::accent_dark()));
                                ui.add_sized([80.0, 20.0], egui::Label::new(fmt_size(own_files)));
                                ui.label(RichText::new("(archivos sueltos en esta carpeta)").weak());
                            } else {
                                let c = &children[r];
                                let node = rep.dirs.get(c).copied().unwrap_or_default();
                                let frac = node.size as f32 / cur_size as f32;
                                ui.add_sized([180.0, 20.0], egui::ProgressBar::new(frac).fill(widgets::accent_dark()).text(format!("{:.0}%", frac * 100.0)));
                                ui.add_sized([80.0, 20.0], egui::Label::new(RichText::new(fmt_size(node.size)).strong()));
                                let name = c.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                let has_kids = rep.children.get(c).map(|v| !v.is_empty()).unwrap_or(false);
                                if ui.link(format!("📁 {}", name)).on_hover_text(format!("{} archivos", fmt_num(node.files))).clicked() {
                                    goto = Some(c.clone());
                                }
                                if !has_kids {
                                    ui.label(RichText::new(format!("{} archivos", fmt_num(node.files))).weak().small());
                                }
                                if ui.small_button("📂").on_hover_text("Abrir en el Explorador").clicked() {
                                    open_path(c);
                                }
                            }
                        });
                    }
                });
            }
            1 => {
                let row_h = 26.0;
                let mut del = None;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rep.largest.len(), |ui, range| {
                    for (p, s) in &rep.largest[range] {
                        ui.horizontal(|ui| {
                            ui.add_sized([80.0, 20.0], egui::Label::new(RichText::new(fmt_size(*s)).strong()));
                            if ui.small_button("📂").on_hover_text("Mostrar en el Explorador").clicked() {
                                show_in_explorer(p);
                            }
                            if ui.small_button("🗑").on_hover_text("Enviar a la papelera").clicked() {
                                del = Some(p.clone());
                            }
                            widgets::path_label(ui, p);
                        });
                    }
                });
                if del.is_some() {
                    self.ask_delete = del;
                }
            }
            _ => {
                let total = rep.total.max(1);
                egui::Grid::new("cats_grid").num_columns(4).spacing([16.0, 8.0]).striped(true).show(ui, |ui| {
                    let mut order: Vec<usize> = (0..8).collect();
                    order.sort_by_key(|&i| std::cmp::Reverse(rep.cats[i].0));
                    for i in order {
                        let (s, c) = rep.cats[i];
                        ui.label(RichText::new(disk::CATEGORIES[i]).strong());
                        ui.add_sized([260.0, 20.0], egui::ProgressBar::new(s as f32 / total as f32).fill(widgets::accent_dark()).text(format!("{:.1}%", s as f32 * 100.0 / total as f32)));
                        ui.label(fmt_size(s));
                        ui.label(RichText::new(format!("{} archivos", fmt_num(c))).weak());
                        ui.end_row();
                    }
                });
            }
        }
        if goto.is_some() {
            self.cur = goto;
        }
        if let Some(p) = self.ask_delete.clone() {
            match widgets::confirm(ui.ctx(), "¿Enviar a la papelera?", &format!("{}", p.display()), "Enviar a la papelera") {
                Some(true) => {
                    self.ask_delete = None;
                    match trash::delete(&p) {
                        Ok(()) => {
                            sh.msg(format!("Enviado a la papelera: {}", p.display()));
                            if let Some(r) = &mut self.report {
                                r.largest.retain(|(x, _)| *x != p);
                            }
                        }
                        Err(e) => sh.msg(format!("No se pudo: {}", e)),
                    }
                }
                Some(false) => self.ask_delete = None,
                None => {}
            }
        }
    }
}

// =====================================================================
// Duplicados
// =====================================================================

struct DupTool {
    folders: Vec<PathBuf>,
    init: bool,
    min_mb: f32,
    by_content: bool,
    job: Option<Job<Vec<DupGroup>>>,
    groups: Vec<DupGroup>,
    searched: bool,
    ask_delete: bool,
    del_job: Option<Job<(usize, usize, u64, Vec<PathBuf>)>>,
}

impl Default for DupTool {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            init: false,
            min_mb: 1.0,
            by_content: true,
            job: None,
            groups: Vec::new(),
            searched: false,
            ask_delete: false,
            del_job: None,
        }
    }
}

impl DupTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.init {
            self.init = true;
            if sh.cfg.dup_folders.is_empty() {
                let up = user_profile();
                for d in ["Documents", "Pictures", "Videos", "Music", "Downloads", "Desktop"] {
                    let p = up.join(d);
                    if p.is_dir() {
                        self.folders.push(p);
                    }
                }
            } else {
                self.folders = sh.cfg.dup_folders.iter().map(PathBuf::from).collect();
            }
        }
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(g) => {
                    let waste: u64 = g.iter().map(|g| g.size * (g.files.len() as u64 - 1)).sum();
                    sh.msg(format!("{} grupos de duplicados · {} ocupados por copias.", g.len(), fmt_size(waste)));
                    self.groups = g;
                    self.searched = true;
                }
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.del_job) {
            if let Ok((ok, fail, bytes, deleted)) = r {
                sh.msg(format!(
                    "{} archivos enviados a la papelera ({}){}.",
                    ok,
                    fmt_size(bytes),
                    if fail > 0 { format!(", {} no se pudieron", fail) } else { String::new() }
                ));
                for g in self.groups.iter_mut() {
                    g.files.retain(|f| !deleted.contains(&f.path));
                }
                self.groups.retain(|g| g.files.len() > 1);
            }
        }
        let busy = self.job.is_some() || self.del_job.is_some();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Carpetas donde buscar").strong());
            let mut remove = None;
            for (i, f) in self.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() {
                        remove = Some(i);
                    }
                    ui.label(f.display().to_string());
                });
            }
            let mut changed = false;
            if let Some(i) = remove {
                self.folders.remove(i);
                changed = true;
            }
            ui.horizontal(|ui| {
                if ui.button("➕ Añadir carpeta").clicked() {
                    if let Some(p) = pick_folder() {
                        if !self.folders.contains(&p) {
                            self.folders.push(p);
                            changed = true;
                        }
                    }
                }
                ui.separator();
                ui.label("Tamaño mínimo:");
                ui.add(egui::Slider::new(&mut self.min_mb, 0.0..=1000.0).logarithmic(true).suffix(" MB").max_decimals(1));
                ui.separator();
                ui.radio_value(&mut self.by_content, true, "Mismo contenido (exacto)");
                ui.radio_value(&mut self.by_content, false, "Mismo nombre y tamaño (rápido)");
            });
            if changed {
                sh.cfg.dup_folders = self.folders.iter().map(|p| p.display().to_string()).collect();
                sh.cfg.save();
            }
            ui.add_space(4.0);
            if widgets::primary(ui, "🔍 Buscar duplicados", !busy && !self.folders.is_empty()) {
                let folders = self.folders.clone();
                let min = (self.min_mb as f64 * 1024.0 * 1024.0) as u64;
                let by_content = self.by_content;
                self.groups.clear();
                self.job = Some(Job::spawn(ui.ctx(), move |ctl| finders::find_duplicates(&folders, min, by_content, ctl)));
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.del_job {
            widgets::job_status(ui, j);
            return;
        }
        if self.searched && self.groups.is_empty() {
            ui.label(RichText::new("✔ No se han encontrado archivos duplicados.").color(widgets::accent()));
            return;
        }
        if self.groups.is_empty() {
            return;
        }
        let sel: Vec<(u64, usize)> = self.groups.iter().map(|g| (g.size, g.files.iter().filter(|f| f.selected).count())).collect();
        let sel_count: usize = sel.iter().map(|s| s.1).sum();
        let sel_bytes: u64 = sel.iter().map(|s| s.0 * s.1 as u64).sum();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Marcar todo menos el más antiguo").clicked() {
                for g in self.groups.iter_mut() {
                    for (i, f) in g.files.iter_mut().enumerate() {
                        f.selected = i > 0;
                    }
                }
            }
            if ui.button("Marcar todo menos el más reciente").clicked() {
                for g in self.groups.iter_mut() {
                    let n = g.files.len();
                    for (i, f) in g.files.iter_mut().enumerate() {
                        f.selected = i + 1 < n;
                    }
                }
            }
            if ui.button("Desmarcar todo").clicked() {
                for g in self.groups.iter_mut() {
                    g.files.iter_mut().for_each(|f| f.selected = false);
                }
            }
            if ui.add_enabled(sel_count > 0, egui::Button::new(RichText::new(format!("🗑 Eliminar {} marcados ({})", sel_count, fmt_size(sel_bytes))).strong())).clicked() {
                self.ask_delete = true;
            }
        });
        // Lista plana: cabecera de grupo + archivos.
        let mut rows: Vec<(usize, Option<usize>)> = Vec::new();
        for (gi, g) in self.groups.iter().enumerate() {
            rows.push((gi, None));
            for fi in 0..g.files.len() {
                rows.push((gi, Some(fi)));
            }
        }
        let row_h = 26.0;
        let groups = &mut self.groups;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
            for r in range {
                let (gi, fi) = rows[r];
                match fi {
                    None => {
                        let g = &groups[gi];
                        ui.horizontal(|ui| {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("Grupo {} · {} copias de {}", gi + 1, g.files.len(), fmt_size(g.size)))
                                    .strong()
                                    .color(widgets::accent()),
                            );
                            if g.files.iter().all(|f| f.selected) {
                                ui.label(RichText::new("⚠ todas marcadas").color(widgets::danger()));
                            }
                        });
                    }
                    Some(fi) => {
                        let f = &mut groups[gi].files[fi];
                        ui.horizontal(|ui| {
                            ui.add_space(14.0);
                            ui.checkbox(&mut f.selected, "");
                            ui.add_sized([120.0, 20.0], egui::Label::new(RichText::new(fmt_time(f.modified)).weak()));
                            if ui.small_button("📂").clicked() {
                                show_in_explorer(&f.path);
                            }
                            widgets::path_label(ui, &f.path);
                        });
                    }
                }
            }
        });
        if self.ask_delete {
            let all_sel = self.groups.iter().filter(|g| g.files.iter().all(|f| f.selected)).count();
            let mut text = format!("Se enviarán {} archivos ({}) a la papelera de reciclaje.", sel_count, fmt_size(sel_bytes));
            if all_sel > 0 {
                text.push_str(&format!("\n\n⚠ En {} grupos has marcado TODAS las copias: no quedará ninguna.", all_sel));
            }
            match widgets::confirm(ui.ctx(), "¿Eliminar duplicados?", &text, "Enviar a la papelera") {
                Some(true) => {
                    self.ask_delete = false;
                    let files: Vec<(PathBuf, u64)> = self
                        .groups
                        .iter()
                        .flat_map(|g| g.files.iter().filter(|f| f.selected).map(move |f| (f.path.clone(), g.size)))
                        .collect();
                    self.del_job = Some(Job::spawn(ui.ctx(), move |ctl| {
                        let (mut ok, mut fail, mut bytes) = (0, 0, 0u64);
                        let mut deleted = Vec::new();
                        let n = files.len().max(1);
                        for (i, (p, s)) in files.into_iter().enumerate() {
                            if ctl.cancelled() {
                                break;
                            }
                            ctl.set(format!("Enviando a la papelera {}/{}", i + 1, n), i as f32 / n as f32);
                            if trash::delete(&p).is_ok() {
                                ok += 1;
                                bytes += s;
                                deleted.push(p);
                            } else {
                                fail += 1;
                            }
                        }
                        (ok, fail, bytes, deleted)
                    }));
                }
                Some(false) => self.ask_delete = false,
                None => {}
            }
        }
    }
}

// =====================================================================
// Carpetas vacías
// =====================================================================

#[derive(Default)]
struct EmptyTool {
    root: Option<PathBuf>,
    job: Option<Job<Vec<PathBuf>>>,
    found: Vec<(PathBuf, bool)>,
    searched: bool,
    ask: bool,
}

fn risky_for_empty(p: &std::path::Path) -> bool {
    let s = p.to_string_lossy().to_lowercase();
    let w = windir().to_string_lossy().to_lowercase();
    let pd = program_data().to_string_lossy().to_lowercase();
    s.trim_end_matches('\\').len() <= 2 || s.starts_with(&w) || s.contains("\\program files") || s.starts_with(&pd) || s.contains("\\appdata")
}

impl EmptyTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(v) => {
                    sh.msg(format!("{} carpetas vacías encontradas.", v.len()));
                    self.found = v.into_iter().map(|p| (p, true)).collect();
                    self.searched = true;
                }
                Err(e) => sh.msg(e),
            }
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Busca carpetas que no contienen ningún archivo (ni en sus subcarpetas).");
            ui.label(RichText::new("No se permite buscar en carpetas de programas o del sistema: algunos programas necesitan sus carpetas vacías.").weak());
            ui.horizontal_wrapped(|ui| {
                let up = user_profile();
                for (d, name) in [("Documents", "Documentos"), ("Downloads", "Descargas"), ("Desktop", "Escritorio"), ("Pictures", "Imágenes"), ("Videos", "Vídeos"), ("Music", "Música")] {
                    let p = up.join(d);
                    if p.is_dir() && ui.selectable_label(self.root.as_ref() == Some(&p), name).clicked() {
                        self.root = Some(p);
                    }
                }
                if ui.button("📁 Elegir…").clicked() {
                    if let Some(p) = pick_folder() {
                        self.root = Some(p);
                    }
                }
            });
            if let Some(r) = &self.root {
                ui.label(RichText::new(format!("Carpeta: {}", r.display())).strong());
            }
            let can = self.job.is_none() && self.root.is_some();
            if widgets::primary(ui, "🔍 Buscar", can) {
                if let Some(r) = self.root.clone() {
                    if risky_for_empty(&r) {
                        sh.msg("Esa carpeta es del sistema o de programas: elige una carpeta personal.");
                    } else {
                        self.found.clear();
                        self.job = Some(Job::spawn(ui.ctx(), move |ctl| finders::find_empty_dirs(&r, ctl)));
                    }
                }
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if self.searched && self.found.is_empty() {
            ui.label(RichText::new("✔ No hay carpetas vacías.").color(widgets::accent()));
            return;
        }
        if self.found.is_empty() {
            return;
        }
        let n_sel = self.found.iter().filter(|f| f.1).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} carpetas vacías · {} marcadas", self.found.len(), n_sel)).strong());
            if ui.small_button("Marcar todas").clicked() {
                self.found.iter_mut().for_each(|f| f.1 = true);
            }
            if ui.small_button("Desmarcar todas").clicked() {
                self.found.iter_mut().for_each(|f| f.1 = false);
            }
            if ui.add_enabled(n_sel > 0, egui::Button::new("🗑 Eliminar marcadas")).clicked() {
                self.ask = true;
            }
        });
        let found = &mut self.found;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 26.0, found.len(), |ui, range| {
            for (p, on) in &mut found[range] {
                ui.horizontal(|ui| {
                    ui.checkbox(on, "");
                    if ui.small_button("📂").clicked() {
                        open_path(p);
                    }
                    widgets::path_label(ui, p);
                });
            }
        });
        if self.ask {
            match widgets::confirm(ui.ctx(), "¿Eliminar carpetas vacías?", &format!("Se eliminarán {} carpetas vacías.", n_sel), "Eliminar") {
                Some(true) => {
                    self.ask = false;
                    let (mut ok, mut fail) = (0, 0);
                    // La lista va de dentro hacia fuera, así que se pueden borrar en orden.
                    for (p, on) in &self.found {
                        if *on {
                            if std::fs::remove_dir(p).is_ok() {
                                ok += 1;
                            } else {
                                fail += 1;
                            }
                        }
                    }
                    self.found.retain(|(p, _)| p.exists());
                    sh.msg(format!("{} carpetas eliminadas{}.", ok, if fail > 0 { format!(", {} no se pudieron", fail) } else { String::new() }));
                }
                Some(false) => self.ask = false,
                None => {}
            }
        }
    }
}

// =====================================================================
// Accesos directos rotos
// =====================================================================

#[derive(Default)]
struct LinksTool {
    job: Option<Job<Result<Vec<BrokenLink>, String>>>,
    found: Vec<BrokenLink>,
    searched: bool,
    ask: bool,
}

impl LinksTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(Ok(v)) => {
                    sh.msg(format!("{} accesos directos rotos.", v.len()));
                    self.found = v;
                    self.searched = true;
                }
                Ok(Err(e)) => sh.msg(format!("Error: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Busca accesos directos del Escritorio y del menú Inicio que apuntan a programas o archivos que ya no existen.");
            if widgets::primary(ui, "🔍 Buscar", self.job.is_none()) {
                self.job = Some(Job::spawn(ui.ctx(), |_| finders::find_broken_shortcuts()));
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if self.searched && self.found.is_empty() {
            ui.label(RichText::new("✔ No hay accesos directos rotos.").color(widgets::accent()));
            return;
        }
        if self.found.is_empty() {
            return;
        }
        let n_sel = self.found.iter().filter(|f| f.selected).count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} encontrados · {} marcados", self.found.len(), n_sel)).strong());
            if ui.add_enabled(n_sel > 0, egui::Button::new("🗑 Enviar marcados a la papelera")).clicked() {
                self.ask = true;
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("links_grid").striped(true).num_columns(3).show(ui, |ui| {
                for l in self.found.iter_mut() {
                    ui.checkbox(&mut l.selected, "");
                    ui.label(&l.link);
                    ui.label(RichText::new(format!("→ {}", l.target)).weak());
                    ui.end_row();
                }
            });
        });
        if self.ask {
            match widgets::confirm(ui.ctx(), "¿Eliminar accesos rotos?", &format!("Se enviarán {} accesos directos a la papelera.", n_sel), "Enviar a la papelera") {
                Some(true) => {
                    self.ask = false;
                    let (mut ok, mut fail) = (0, 0);
                    for l in self.found.iter().filter(|l| l.selected) {
                        if trash::delete(&l.link).is_ok() {
                            ok += 1;
                        } else {
                            fail += 1;
                        }
                    }
                    self.found.retain(|l| std::path::Path::new(&l.link).exists());
                    sh.msg(format!(
                        "{} accesos eliminados{}.",
                        ok,
                        if fail > 0 { format!(", {} no se pudieron (los de «todos los usuarios» necesitan administrador)", fail) } else { String::new() }
                    ));
                }
                Some(false) => self.ask = false,
                None => {}
            }
        }
    }
}

// =====================================================================
// Puntos de restauración
// =====================================================================

#[derive(Default)]
struct RestoreTool {
    points: Vec<RestorePoint>,
    loaded: bool,
    job: Option<Job<Result<Vec<RestorePoint>, String>>>,
    err: Option<String>,
    desc: String,
    act_job: Option<Job<Result<(), String>>>,
    ask_delete: Option<RestorePoint>,
}

impl RestoreTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.loaded && self.job.is_none() {
            self.loaded = true;
            self.job = Some(Job::spawn(ui.ctx(), |_| system::restore_points()));
        }
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(Ok(v)) => {
                    self.points = v;
                    self.err = None;
                }
                Ok(Err(e)) => self.err = Some(e),
                Err(e) => self.err = Some(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.act_job) {
            match r {
                Ok(Ok(())) => sh.msg("Hecho."),
                Ok(Err(e)) => sh.msg(format!("No se pudo: {}", e)),
                Err(e) => sh.msg(e),
            }
            self.loaded = false;
        }
        if self.desc.is_empty() {
            self.desc = "Barrendero - punto manual".into();
        }
        if !sh.admin {
            ui.label(RichText::new("🛡 Los puntos de restauración necesitan abrir Barrendero como administrador.").color(widgets::warn_color()));
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Un punto de restauración permite devolver Windows a un estado anterior (sin tocar tus documentos).");
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.desc).desired_width(280.0));
                if ui.add_enabled(self.act_job.is_none(), egui::Button::new("➕ Crear punto")).clicked() {
                    let d = self.desc.clone();
                    self.act_job = Some(Job::spawn(ui.ctx(), move |_| system::create_restore_point(&d)));
                    sh.msg("Creando punto de restauración (puede tardar un minuto)…");
                }
                if ui.button("⟳ Actualizar").clicked() {
                    self.loaded = false;
                }
                if ui.button("Abrir «Restaurar sistema»").clicked() {
                    shell_execute("open", "rstrui.exe", "");
                }
            });
            ui.label(RichText::new("Windows solo permite crear un punto cada 24 horas; si ya hay uno reciente no creará otro.").weak().small());
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
            return;
        }
        if let Some(j) = &self.act_job {
            widgets::job_status(ui, j);
        }
        if let Some(e) = &self.err {
            ui.label(RichText::new(format!("No se pudieron leer los puntos: {}", e)).color(widgets::warn_color()));
        }
        if self.points.is_empty() && self.err.is_none() {
            ui.label("No hay puntos de restauración (o la Protección del sistema está desactivada).");
        }
        let mut del = None;
        egui::Grid::new("rp_grid").striped(true).num_columns(4).spacing([18.0, 8.0]).show(ui, |ui| {
            if !self.points.is_empty() {
                ui.strong("Fecha");
                ui.strong("Descripción");
                ui.strong("Tipo");
                ui.label("");
                ui.end_row();
            }
            for p in self.points.iter().rev() {
                ui.label(&p.date);
                ui.label(&p.desc);
                ui.label(RichText::new(p.kind_name()).weak());
                if ui.add_enabled(self.act_job.is_none(), egui::Button::new("Eliminar").small()).clicked() {
                    del = Some(p.clone());
                }
                ui.end_row();
            }
        });
        if del.is_some() {
            self.ask_delete = del;
        }
        if let Some(p) = self.ask_delete.clone() {
            match widgets::confirm(ui.ctx(), "¿Eliminar punto de restauración?", &format!("{} — {}", p.date, p.desc), "Eliminar") {
                Some(true) => {
                    self.ask_delete = None;
                    let seq = p.seq;
                    self.act_job = Some(Job::spawn(ui.ctx(), move |_| system::delete_restore_point(seq)));
                }
                Some(false) => self.ask_delete = None,
                None => {}
            }
        }
    }
}

// =====================================================================
// Borrador de espacio libre
// =====================================================================

struct WiperTool {
    drives: Vec<Drive>,
    root: String,
    passes: u32,
    job: Option<Job<WipeResult>>,
    ask: bool,
}

impl Default for WiperTool {
    fn default() -> Self {
        Self { drives: Vec::new(), root: String::new(), passes: 1, job: None, ask: false }
    }
}

impl WiperTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.drives.is_empty() {
            self.drives = system::drives();
            if let Some(d) = self.drives.first() {
                self.root = d.root.clone();
            }
        }
        if let Some(r) = jobs::take(&mut self.job) {
            match r {
                Ok(res) => sh.msg(match (&res.error, res.cancelled) {
                    (Some(e), _) => format!("Error: {}", e),
                    (None, true) => "Borrado cancelado. Se han quitado los archivos temporales.".into(),
                    (None, false) => format!("Espacio libre borrado de forma segura ({} pasadas, {} escritos).", res.passes_done, fmt_size(res.written)),
                }),
                Err(e) => sh.msg(e),
            }
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Borra de forma segura el espacio libre").strong());
            ui.label("Los archivos borrados normalmente se pueden recuperar con programas especiales. Esto sobrescribe todo el espacio libre para que no se puedan recuperar. Tus archivos actuales no se tocan.");
            ui.label(
                RichText::new("⚠ En discos SSD no hace falta (TRIM ya lo hace) y solo gasta vida útil. Úsalo en discos duros (HDD) o memorias USB.")
                    .color(widgets::warn_color()),
            );
            ui.label(RichText::new("Mientras dure, el disco se llenará por completo durante un rato. Puede tardar mucho.").weak());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Unidad:");
                egui::ComboBox::new("wipe_drive", "").selected_text(self.root.clone()).width(260.0).show_ui(ui, |ui| {
                    for d in &self.drives {
                        ui.selectable_value(&mut self.root, d.root.clone(), format!("{} — {} libres", d.title(), fmt_size(d.free)));
                    }
                });
                ui.separator();
                ui.radio_value(&mut self.passes, 1, "1 pasada (rápido)");
                ui.radio_value(&mut self.passes, 3, "3 pasadas");
                ui.radio_value(&mut self.passes, 7, "7 pasadas (muy lento)");
            });
            ui.add_space(4.0);
            if widgets::primary(ui, "🔥 Borrar espacio libre", self.job.is_none() && !self.root.is_empty()) {
                self.ask = true;
            }
        });
        if let Some(j) = &self.job {
            widgets::job_status(ui, j);
        }
        if self.ask {
            let free = self.drives.iter().find(|d| d.root == self.root).map(|d| d.free).unwrap_or(0);
            let text = format!(
                "Se escribirán unos {} en {} ({} pasada/s). Cierra otros programas mientras tanto. Puedes cancelar cuando quieras.",
                fmt_size(free * self.passes as u64),
                self.root,
                self.passes
            );
            match widgets::confirm(ui.ctx(), "¿Borrar espacio libre?", &text, "Empezar") {
                Some(true) => {
                    self.ask = false;
                    let (root, passes) = (self.root.clone(), self.passes);
                    self.job = Some(Job::spawn(ui.ctx(), move |ctl| wiper::wipe_free_space(root, passes, ctl)));
                }
                Some(false) => self.ask = false,
                None => {}
            }
        }
    }
}

// =====================================================================
// Reparación del sistema
// =====================================================================

#[derive(Default)]
struct RepairTool {
    ram_job: Option<Job<(usize, u64)>>,
}

impl RepairTool {
    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.ram_job) {
            if let Ok((n, freed)) = r {
                sh.msg(format!("Memoria liberada: {} ({} procesos).", fmt_size(freed), n));
            }
        }
        ui.label(RichText::new("Herramientas de Windows para reparar problemas. Las marcadas con 🛡 abren una consola de administrador.").weak());
        ui.add_space(6.0);
        let items: [(&str, &str, &str, u8); 10] = [
            ("🛡 Comprobar archivos del sistema (SFC)", "Busca y repara archivos de Windows dañados. Tarda unos 10-20 minutos.", "sfc /scannow", 0),
            ("🛡 Reparar la imagen de Windows (DISM)", "Repara el almacén de componentes de Windows (necesita Internet). Úsalo si SFC no puede reparar algo.", "DISM /Online /Cleanup-Image /RestoreHealth", 0),
            ("🛡 Limpiar componentes de Windows Update", "Elimina versiones antiguas de componentes tras las actualizaciones. Puede liberar varios GB.", "DISM /Online /Cleanup-Image /StartComponentCleanup", 0),
            ("🛡 Comprobar el disco de Windows (solo lectura)", "Busca errores en el sistema de archivos sin reiniciar.", "chkdsk %SystemDrive% /scan", 0),
            ("🛡 Restablecer la red", "Restablece Winsock y TCP/IP. Útil si Internet falla sin motivo. Hay que reiniciar después.", "netsh winsock reset && netsh int ip reset && ipconfig /flushdns", 0),
            ("Reiniciar el Explorador de Windows", "Útil si la barra de tareas o el escritorio se quedan colgados.", "", 1),
            ("Liberador de espacio de Windows", "Herramienta clásica de Windows (incluye limpiar archivos del sistema).", "cleanmgr.exe", 2),
            ("Optimizar unidades", "Desfragmenta discos duros y aplica TRIM a los SSD.", "dfrgui.exe", 2),
            ("Sensor de almacenamiento", "Configuración de Windows para liberar espacio automáticamente.", "ms-settings:storagesense", 2),
            ("Windows Update", "Busca actualizaciones de Windows y de controladores.", "ms-settings:windowsupdate", 2),
        ];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (name, desc, cmd, kind) in items {
                let mut clicked = false;
                widgets::action_row(ui, name, desc, 120.0, |ui| {
                    clicked = ui.add_sized([100.0, 30.0], egui::Button::new("Ejecutar")).clicked();
                });
                if clicked {
                    match kind {
                            0 => {
                                if !admin_console(cmd) {
                                    sh.msg("No se concedieron permisos de administrador.");
                                }
                            }
                            1 => {
                                std::thread::spawn(restart_explorer);
                                sh.msg("Reiniciando el Explorador…");
                            }
                            _ => {
                                shell_execute("open", cmd, "");
                            }
                        }
                }
            }
            let mut ram = false;
            let can_ram = self.ram_job.is_none();
            widgets::action_row(ui, "Liberar memoria RAM", "Pide a los programas que suelten la memoria que no usan.", 120.0, |ui| {
                ram = ui.add_enabled(can_ram, egui::Button::new("Ejecutar").min_size(egui::vec2(100.0, 30.0))).clicked();
            });
            if ram {
                self.ram_job = Some(Job::spawn(ui.ctx(), |_| system::free_ram()));
            }
        });
    }
}

// =====================================================================
// Limpieza programada
// =====================================================================

struct SchedTool {
    freq: Freq,
    time: String,
    day: usize,
    exists: Option<bool>,
    info: Option<String>,
}

impl Default for SchedTool {
    fn default() -> Self {
        Self { freq: Freq::Weekly, time: "21:00".into(), day: 0, exists: None, info: None }
    }
}

impl SchedTool {
    fn refresh(&mut self) {
        self.exists = Some(schedule::exists());
        self.info = if self.exists == Some(true) { schedule::info() } else { None };
    }

    fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if self.exists.is_none() {
            self.refresh();
        }
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Limpieza automática").size(17.0).strong());
            ui.label("Limpia sola, sin abrir ventanas, usando lo que tengas marcado en «Limpieza». Si un navegador u otro programa está abierto, se salta sus elementos.");
            ui.add_space(6.0);
            match self.exists {
                Some(true) => {
                    ui.label(RichText::new("✔ La limpieza automática está activada.").color(widgets::accent()).strong());
                    if let Some(i) = &self.info {
                        egui::CollapsingHeader::new("Detalles de la tarea").show(ui, |ui| {
                            ui.label(RichText::new(i).monospace().small());
                        });
                    }
                }
                _ => {
                    ui.label(RichText::new("La limpieza automática está desactivada.").weak());
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.freq, Freq::Daily, "Cada día");
                ui.radio_value(&mut self.freq, Freq::Weekly, "Cada semana");
                ui.radio_value(&mut self.freq, Freq::Logon, "Al iniciar sesión");
            });
            ui.horizontal(|ui| {
                if self.freq == Freq::Weekly {
                    ui.label("Día:");
                    egui::ComboBox::new("sched_day", "").selected_text(schedule::DAYS[self.day].1).show_ui(ui, |ui| {
                        for (i, (_, n)) in schedule::DAYS.iter().enumerate() {
                            ui.selectable_value(&mut self.day, i, *n);
                        }
                    });
                }
                if self.freq != Freq::Logon {
                    ui.label("Hora (HH:MM):");
                    ui.add(egui::TextEdit::singleline(&mut self.time).desired_width(60.0));
                } else if !sh.admin {
                    ui.label(RichText::new("🛡 «Al iniciar sesión» necesita administrador.").color(widgets::warn_color()));
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::primary(ui, if self.exists == Some(true) { "Actualizar" } else { "Activar" }, true) {
                    let ok_time = {
                        let p: Vec<&str> = self.time.trim().split(':').collect();
                        p.len() == 2
                            && p[0].parse::<u32>().map(|h| h < 24).unwrap_or(false)
                            && p[1].len() == 2
                            && p[1].parse::<u32>().map(|m| m < 60).unwrap_or(false)
                    };
                    if !ok_time && self.freq != Freq::Logon {
                        sh.msg("Escribe la hora como HH:MM, por ejemplo 21:00.");
                    } else {
                        let t = format!("{:0>5}", self.time.trim());
                        match schedule::create(self.freq, &t, schedule::DAYS[self.day].0) {
                            Ok(()) => sh.msg("Limpieza automática programada."),
                            Err(e) => sh.msg(format!("No se pudo programar: {}", e)),
                        }
                        self.refresh();
                    }
                }
                if self.exists == Some(true) && widgets::secondary(ui, "Desactivar", true) {
                    match schedule::delete() {
                        Ok(()) => sh.msg("Limpieza automática desactivada."),
                        Err(e) => sh.msg(format!("No se pudo: {}", e)),
                    }
                    self.refresh();
                }
            });
        });
        ui.add_space(8.0);
        let log = data_dir().join("limpieza_automatica.log");
        if log.exists() && ui.button("📄 Ver registro de limpiezas automáticas").clicked() {
            open_path(&log);
        }
        ui.label(RichText::new("Si mueves Barrendero.exe a otra carpeta, vuelve a pulsar «Actualizar».").weak().small());
    }
}
