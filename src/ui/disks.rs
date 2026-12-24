// Página «Discos»: particiones, salud y velocidad, recuperación de archivos, clonado e imágenes.
use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};

use super::widgets::{self, card};
use super::{Page, Shared};
use crate::bench::{self, BenchResult};
use crate::carve::{self, CarveResult, Kind};
use crate::diag::{self, Finding, Fix, Level};
use crate::disks::{self, Disk};
use crate::imaging::{self, CopyResult, SurfaceResult};
use crate::jobs::{self, Job};
use crate::ntfs::{self, ScanResult};
use crate::util::*;

enum Dlg {
    Letter { disk: u32, part: u32, cur: Option<char>, new: char },
    Label { letter: char, text: String },
    Format { disk: u32, part: u32, name: String, fs: String, label: String, full: bool, typed: String },
    Resize { disk: u32, part: u32, cur: u64, range: Option<(u64, u64)>, gb: f64 },
    Delete { disk: u32, part: u32, name: String, typed: String },
    Create { disk: u32, max: u64, gb: f64, fs: String, label: String },
    Init { disk: u32, gpt: bool },
}

const CATS: [&str; 9] = ["Todo", "Vídeo", "Imágenes", "Música", "Documentos", "Comprimidos", "Programas", "Juegos y datos", "Otros"];

pub struct DisksPage {
    tab: u8,
    disks: Vec<Disk>,
    load_job: Option<Job<Result<Vec<Disk>, String>>>,
    loaded: bool,
    act_job: Option<Job<Result<String, String>>>,
    size_job: Option<Job<Result<(u64, u64), String>>>,
    dialog: Option<Dlg>,
    // Salud y velocidad
    diag: HashMap<u32, Vec<Finding>>,
    diag_job: Option<Job<(u32, Vec<Finding>)>>,
    bench: HashMap<char, BenchResult>,
    bench_job: Option<Job<(char, Result<BenchResult, String>)>>,
    surface: HashMap<u32, SurfaceResult>,
    surface_job: Option<Job<(u32, Result<SurfaceResult, String>)>>,
    // Recuperar
    rec_letter: char,
    scan_job: Option<Job<Result<ScanResult, String>>>,
    scan: Option<ScanResult>,
    filter: String,
    cat: usize,
    only_ok: bool,
    view: Vec<usize>,
    view_key: (String, usize, bool, usize),
    keep_tree: bool,
    rec_job: Option<Job<Result<(usize, usize, usize, usize, u64), String>>>,
    kinds: Vec<(Kind, bool)>,
    free_only: bool,
    carve_job: Option<Job<Result<CarveResult, String>>>,
    // Clonar
    mode: u8,
    src: Option<u32>,
    dst: Option<u32>,
    img: Option<PathBuf>,
    verify: bool,
    copy_job: Option<Job<Result<CopyResult, String>>>,
    ask_copy: bool,
    typed: String,
    wb_target: char,
}

impl Default for DisksPage {
    fn default() -> Self {
        Self {
            tab: 0,
            disks: Vec::new(),
            load_job: None,
            loaded: false,
            act_job: None,
            size_job: None,
            dialog: None,
            diag: HashMap::new(),
            diag_job: None,
            bench: HashMap::new(),
            bench_job: None,
            surface: HashMap::new(),
            surface_job: None,
            rec_letter: 'C',
            scan_job: None,
            scan: None,
            filter: String::new(),
            cat: 0,
            only_ok: true,
            view: Vec::new(),
            view_key: (String::from("\u{0}"), 99, false, 0),
            keep_tree: true,
            rec_job: None,
            kinds: Kind::ALL.iter().map(|k| (*k, true)).collect(),
            free_only: true,
            carve_job: None,
            mode: 0,
            src: None,
            dst: None,
            img: None,
            verify: true,
            copy_job: None,
            ask_copy: false,
            typed: String::new(),
            wb_target: 'D',
        }
    }
}

fn fs_color(fs: &str, protected: bool) -> Color32 {
    if protected {
        return Color32::from_rgb(0x7b, 0x5c, 0xc4);
    }
    match fs {
        "NTFS" => Color32::from_rgb(0x2f, 0x7f, 0xd0),
        "FAT32" | "FAT" => Color32::from_rgb(0x2b, 0xa8, 0x6a),
        "exFAT" => Color32::from_rgb(0x1f, 0x9e, 0x9e),
        "ReFS" => Color32::from_rgb(0x3a, 0x5a, 0xa8),
        "" => Color32::from_rgb(0x6b, 0x70, 0x78),
        _ => Color32::from_rgb(0xc0, 0x84, 0x30),
    }
}

fn level_color(l: Level) -> Color32 {
    match l {
        Level::Ok => widgets::accent(),
        Level::Info => Color32::from_rgb(0x6a, 0xa6, 0xe8),
        Level::Warn => widgets::warn_color(),
        Level::Bad => widgets::danger(),
    }
}

fn level_icon(l: Level) -> &'static str {
    match l {
        Level::Ok => "✔",
        Level::Info => "ℹ",
        Level::Warn => "⚠",
        Level::Bad => "✖",
    }
}

impl DisksPage {
    fn reload(&mut self, ctx: &egui::Context) {
        if self.load_job.is_none() {
            self.load_job = Some(Job::spawn(ctx, |ctl| {
                ctl.text("Leyendo discos…");
                disks::list()
            }));
        }
    }

    fn run_action(&mut self, ctx: &egui::Context, f: impl FnOnce() -> Result<String, String> + Send + 'static) {
        self.act_job = Some(Job::spawn(ctx, move |_| f()));
    }

    fn poll(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        if let Some(r) = jobs::take(&mut self.load_job) {
            match r {
                Ok(Ok(v)) => self.disks = v,
                Ok(Err(e)) => sh.msg(format!("No se pudieron leer los discos: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.act_job) {
            match r {
                Ok(Ok(m)) => sh.msg(if m.is_empty() { "Hecho.".to_string() } else { m }),
                Ok(Err(e)) => sh.msg(format!("No se pudo: {}", e.lines().next().unwrap_or(""))),
                Err(e) => sh.msg(e),
            }
            self.reload(ctx);
        }
        if let Some(r) = jobs::take(&mut self.size_job) {
            if let Some(Dlg::Resize { range, gb, cur, .. }) = &mut self.dialog {
                match r {
                    Ok(Ok(s)) => {
                        *range = Some(s);
                        *gb = *cur as f64 / 1e9;
                    }
                    Ok(Err(e)) => {
                        sh.msg(format!("No se puede redimensionar: {}", e));
                        self.dialog = None;
                    }
                    Err(e) => sh.msg(e),
                }
            }
        }
        if let Some(Ok((n, f))) = jobs::take(&mut self.diag_job) {
            self.diag.insert(n, f);
        }
        if let Some(r) = jobs::take(&mut self.bench_job) {
            match r {
                Ok((l, Ok(b))) => {
                    sh.msg(format!("{}: lectura {}, escritura {}", l, BenchResult::mbs(b.seq_read), BenchResult::mbs(b.seq_write)));
                    self.bench.insert(l, b);
                }
                Ok((_, Err(e))) => sh.msg(format!("No se pudo medir: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.surface_job) {
            match r {
                Ok((n, Ok(s))) => {
                    sh.msg(format!("Test de superficie del disco {}: {} sectores dañados.", n, s.bad_sectors.len()));
                    self.surface.insert(n, s);
                }
                Ok((_, Err(e))) => sh.msg(format!("No se pudo: {}", e)),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.scan_job) {
            match r {
                Ok(Ok(s)) => {
                    sh.msg(format!(
                        "{} archivos borrados encontrados en {}: (revisados {} registros)",
                        fmt_num(s.files.len() as u64),
                        s.letter,
                        fmt_num(s.records)
                    ));
                    self.scan = Some(s);
                    self.view_key.1 = 99;
                }
                Ok(Err(e)) => sh.msg(e),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.rec_job) {
            match r {
                Ok(Ok((ok, fail, zeros, bad, bytes))) => {
                    let mut m = format!("Recuperados {} archivos ({})", ok, fmt_size(bytes));
                    if fail > 0 {
                        m.push_str(&format!(", {} con error", fail));
                    }
                    if zeros > 0 {
                        m.push_str(&format!(", {} salieron vacíos (borrados por TRIM del SSD)", zeros));
                    }
                    if bad > 0 {
                        m.push_str(&format!(", {} no son lo que dice su extensión", bad));
                    }
                    if fail + zeros + bad > 0 {
                        m.push_str(" — detalles en informe.txt");
                    }
                    sh.msg(m);
                }
                Ok(Err(e)) => sh.msg(e),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.carve_job) {
            match r {
                Ok(Ok(c)) => sh.msg(format!(
                    "Búsqueda profunda {}: {} archivos recuperados ({}).",
                    if c.cancelled { "cancelada" } else { "terminada" },
                    c.found,
                    fmt_size(c.bytes)
                )),
                Ok(Err(e)) => sh.msg(e),
                Err(e) => sh.msg(e),
            }
        }
        if let Some(r) = jobs::take(&mut self.copy_job) {
            match r {
                Ok(Ok(c)) => sh.msg(c.summary()),
                Ok(Err(e)) => sh.msg(format!("No se pudo: {}", e)),
                Err(e) => sh.msg(e),
            }
            self.reload(ctx);
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, sh: &mut Shared) {
        if !self.loaded {
            self.loaded = true;
            self.reload(ui.ctx());
        }
        self.poll(ui.ctx(), sh);
        widgets::title(ui, "Discos", "");
        if !sh.admin {
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("🛡 Casi todas estas funciones leen o escriben el disco directamente y necesitan permisos de administrador.")
                            .color(widgets::warn_color()),
                    );
                    if ui.button("Abrir como administrador").clicked() {
                        sh.cfg.save();
                        if relaunch_as_admin("") {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                });
            });
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            for (i, t) in ["💽 Discos y particiones", "🩺 Salud y velocidad", "♻ Recuperar archivos", "📀 Clonar e imágenes"].iter().enumerate() {
                let sel = self.tab == i as u8;
                let txt = if sel { RichText::new(*t).strong().color(Color32::WHITE) } else { RichText::new(*t) };
                if ui
                    .add(egui::Button::new(txt).rounding(16.0).fill(if sel { widgets::accent_dark() } else { ui.visuals().widgets.inactive.weak_bg_fill }))
                    .clicked()
                {
                    self.tab = i as u8;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(self.load_job.is_none(), egui::Button::new("⟳ Actualizar")).clicked() {
                    self.reload(ui.ctx());
                }
            });
        });
        ui.separator();
        if let Some(j) = &self.load_job {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.act_job {
            widgets::job_status(ui, j);
        }
        match self.tab {
            0 => self.ui_partitions(ui, sh),
            1 => self.ui_health(ui, sh),
            2 => self.ui_recover(ui, sh),
            _ => self.ui_clone(ui, sh),
        }
        self.dialogs(ui.ctx(), sh);
    }

    // ------------------------------------------------------------------ Particiones

    fn part_bar(ui: &mut Ui, d: &Disk) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 38.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
        let total = d.size.max(1) as f64;
        for part in &d.parts {
            let x0 = rect.left() + (rect.width() as f64 * part.offset as f64 / total) as f32;
            let w = ((rect.width() as f64 * part.size as f64 / total) as f32).max(4.0);
            let r = egui::Rect::from_min_size(egui::pos2(x0, rect.top()), egui::vec2(w, rect.height())).shrink(1.5);
            p.rect_filled(r, 4.0, fs_color(&part.fs, part.protected()));
            if !part.fs.is_empty() && part.size > 0 && part.free <= part.size {
                let used = 1.0 - part.free as f32 / part.size as f32;
                let bar = egui::Rect::from_min_size(egui::pos2(r.left(), r.bottom() - 5.0), egui::vec2(r.width() * used, 5.0));
                p.rect_filled(bar, 2.0, Color32::from_black_alpha(110));
            }
            if r.width() > 50.0 {
                p.with_clip_rect(r).text(r.center(), Align2::CENTER_CENTER, part.title(), FontId::proportional(12.5), Color32::WHITE);
            }
        }
    }

    fn ui_partitions(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let busy = self.act_job.is_some();
        let admin = sh.admin;
        let mut open_dlg: Option<Dlg> = None;
        let mut action: Option<Box<dyn FnOnce() -> Result<String, String> + Send>> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for d in &self.disks {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(d.title()).size(17.0).strong());
                        ui.label(RichText::new(format!("{} · {} · {} · {}", fmt_size(d.size), d.media_es(), d.bus, d.style)).weak());
                        let hc = match d.health.as_str() {
                            "Healthy" => widgets::accent(),
                            "Warning" => widgets::warn_color(),
                            "Unhealthy" => widgets::danger(),
                            _ => Color32::GRAY,
                        };
                        ui.label(RichText::new(format!("● {}", d.health_es())).color(hc));
                        if d.is_windows_disk() {
                            ui.label(RichText::new("Disco de Windows").small().color(Color32::from_rgb(0xa8, 0x8c, 0xf0)));
                        }
                        if d.is_offline {
                            ui.label(RichText::new("Sin conexión").color(widgets::warn_color()));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(admin && !busy, |ui| {
                                if d.style == "RAW" && ui.button("Inicializar…").clicked() {
                                    open_dlg = Some(Dlg::Init { disk: d.number, gpt: true });
                                }
                                if d.is_offline && ui.button("Conectar").clicked() {
                                    let n = d.number;
                                    action = Some(Box::new(move || disks::set_offline(n, false).map(|_| "Disco conectado.".into())));
                                }
                                if d.style != "RAW" && d.free_extent > (64 << 20) && ui.button(format!("➕ Crear partición ({})", fmt_size(d.free_extent))).clicked() {
                                    open_dlg = Some(Dlg::Create {
                                        disk: d.number,
                                        max: d.free_extent,
                                        gb: d.free_extent as f64 / 1e9,
                                        fs: "NTFS".into(),
                                        label: "Nuevo vol".into(),
                                    });
                                }
                            });
                        });
                    });
                    Self::part_bar(ui, d);
                    ui.add_space(4.0);
                    egui::Grid::new(("parts", d.number)).striped(true).num_columns(6).spacing([14.0, 6.0]).show(ui, |ui| {
                        for p in &d.parts {
                            let l = p.letter_char();
                            ui.label(RichText::new(p.title()).strong());
                            ui.label(if p.fs.is_empty() { "—".to_string() } else { p.fs.clone() });
                            ui.label(fmt_size(p.size));
                            ui.label(if p.fs.is_empty() { String::new() } else { format!("{} libres", fmt_size(p.free)) });
                            ui.label(RichText::new(p.kind_es()).weak());
                            ui.add_enabled_ui(!busy, |ui| {
                                ui.menu_button("Acciones ▾", |ui| {
                                    if let Some(l) = l {
                                        if ui.button("📂 Abrir").clicked() {
                                            open_path(&PathBuf::from(format!("{}:\\", l)));
                                            ui.close_menu();
                                        }
                                    }
                                    ui.add_enabled_ui(admin, |ui| {
                                        if !p.protected() && ui.button("🔤 Cambiar letra…").clicked() {
                                            let new = disks::free_letters().first().copied().unwrap_or('Z');
                                            open_dlg = Some(Dlg::Letter { disk: d.number, part: p.number, cur: l, new });
                                            ui.close_menu();
                                        }
                                        if let Some(l) = l {
                                            if ui.button("🏷 Cambiar nombre…").clicked() {
                                                open_dlg = Some(Dlg::Label { letter: l, text: p.label.clone() });
                                                ui.close_menu();
                                            }
                                            if ui.button("🔍 Comprobar errores").clicked() {
                                                action = Some(Box::new(move || disks::check_volume(l).map(|r| format!("{}: {}", l, r))));
                                                ui.close_menu();
                                            }
                                            if ui.button("🛠 Reparar errores").clicked() {
                                                action = Some(Box::new(move || disks::repair_volume(l).map(|r| format!("{}: {}", l, r))));
                                                ui.close_menu();
                                            }
                                            if ui.button("🧩 Desfragmentar / optimizar").clicked() {
                                                action = Some(Box::new(move || diag::apply(&Fix::Optimize(l))));
                                                ui.close_menu();
                                            }
                                            if ui.button("🩹 Marcar sectores dañados (chkdsk /r)").clicked() {
                                                action = Some(Box::new(move || diag::apply(&Fix::CheckRepair(l))));
                                                ui.close_menu();
                                            }
                                        }
                                        if !p.fs.is_empty() && ui.button("↔ Ampliar / reducir…").clicked() {
                                            open_dlg = Some(Dlg::Resize { disk: d.number, part: p.number, cur: p.size, range: None, gb: 0.0 });
                                            ui.close_menu();
                                        }
                                        if !p.protected() {
                                            ui.separator();
                                            if ui.button(RichText::new("🧹 Formatear…").color(widgets::danger())).clicked() {
                                                open_dlg = Some(Dlg::Format {
                                                    disk: d.number,
                                                    part: p.number,
                                                    name: p.title(),
                                                    fs: if p.size > 32 << 30 { "NTFS".into() } else { "exFAT".into() },
                                                    label: p.label.clone(),
                                                    full: false,
                                                    typed: String::new(),
                                                });
                                                ui.close_menu();
                                            }
                                            if ui.button(RichText::new("🗑 Eliminar partición…").color(widgets::danger())).clicked() {
                                                open_dlg = Some(Dlg::Delete { disk: d.number, part: p.number, name: p.title(), typed: String::new() });
                                                ui.close_menu();
                                            }
                                        } else {
                                            ui.label(RichText::new("Partición de Windows: protegida").weak().small());
                                        }
                                    });
                                });
                            });
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(d) = open_dlg {
            if let Dlg::Resize { disk, part, .. } = &d {
                let (dn, pn) = (*disk, *part);
                self.size_job = Some(Job::spawn(ui.ctx(), move |_| disks::supported_size(dn, pn)));
            }
            self.dialog = Some(d);
        }
        if let Some(a) = action {
            self.run_action(ui.ctx(), a);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context, sh: &mut Shared) {
        let Some(dlg) = &mut self.dialog else { return };
        let mut close = false;
        let mut action: Option<Box<dyn FnOnce() -> Result<String, String> + Send>> = None;
        match dlg {
            Dlg::Letter { disk, part, cur, new } => {
                let (d, p, c) = (*disk, *part, *cur);
                match widgets_window(ctx, "Cambiar letra", |ui| {
                    ui.label(format!("Letra actual: {}", c.map(|c| format!("{}:", c)).unwrap_or("ninguna".into())));
                    egui::ComboBox::new("new_letter", "Nueva letra").selected_text(format!("{}:", new)).show_ui(ui, |ui| {
                        for l in disks::free_letters() {
                            ui.selectable_value(new, l, format!("{}:", l));
                        }
                    });
                    ui.label(RichText::new("Los programas instalados en esta unidad pueden dejar de encontrar sus archivos.").weak());
                }) {
                    Some(true) => {
                        let n = *new;
                        action = Some(Box::new(move || disks::set_letter(d, p, n).map(|_| format!("Letra cambiada a {}:", n))));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dlg::Label { letter, text } => {
                let l = *letter;
                match widgets_window(ctx, "Cambiar nombre", |ui| {
                    ui.add(egui::TextEdit::singleline(text).desired_width(260.0));
                }) {
                    Some(true) => {
                        let t = text.clone();
                        action = Some(Box::new(move || disks::set_label(l, &t).map(|_| "Nombre cambiado.".into())));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dlg::Format { disk, part, name, fs, label, full, typed } => {
                let mut r = None;
                egui::Window::new(RichText::new(format!("Formatear {}", name)).strong().color(widgets::danger()))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ctx, |ui| {
                        ui.set_max_width(480.0);
                        ui.label(RichText::new("⚠ Se borrará TODO lo que hay en esta partición.").color(widgets::danger()).strong());
                        ui.horizontal(|ui| {
                            ui.label("Sistema de archivos:");
                            for f in ["NTFS", "exFAT", "FAT32"] {
                                ui.radio_value(fs, f.to_string(), f);
                            }
                        });
                        ui.label(RichText::new("NTFS: Windows. exFAT: USB y discos externos (también Mac). FAT32: aparatos antiguos (máx. 32 GB y archivos de 4 GB).").weak().small());
                        ui.horizontal(|ui| {
                            ui.label("Nombre:");
                            ui.add(egui::TextEdit::singleline(label).desired_width(200.0));
                        });
                        ui.checkbox(full, "Formato completo (revisa sectores y borra los datos; mucho más lento)");
                        ui.add_space(6.0);
                        ui.label(RichText::new("Escribe FORMATEAR para continuar:").strong());
                        ui.add(egui::TextEdit::singleline(typed).desired_width(200.0));
                        ui.horizontal(|ui| {
                            let ok = typed.trim().eq_ignore_ascii_case("FORMATEAR");
                            if ui.add_enabled(ok, egui::Button::new(RichText::new("Formatear").color(Color32::WHITE)).fill(widgets::danger())).clicked() {
                                r = Some(true);
                            }
                            if ui.button("Cancelar").clicked() {
                                r = Some(false);
                            }
                        });
                    });
                match r {
                    Some(true) => {
                        let (d, p, f, l, fl) = (*disk, *part, fs.clone(), label.clone(), *full);
                        action = Some(Box::new(move || disks::format(d, p, &f, &l, fl).map(|_| "Partición formateada.".into())));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dlg::Resize { disk, part, cur, range, gb } => {
                let (d, p, c) = (*disk, *part, *cur);
                let rng = *range;
                match widgets_window(ctx, "Ampliar o reducir partición", |ui| {
                    ui.label(format!("Tamaño actual: {}", fmt_size(c)));
                    match rng {
                        None => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Calculando el tamaño posible…");
                            });
                        }
                        Some((min, max)) => {
                            ui.add(
                                egui::Slider::new(gb, (min as f64 / 1e9).ceil()..=(max as f64 / 1e9).floor())
                                    .suffix(" GB")
                                    .max_decimals(1),
                            );
                            ui.label(RichText::new(format!("Mínimo {} · máximo {}", fmt_size(min), fmt_size(max))).weak());
                            ui.label(RichText::new("Para ampliar hace falta espacio sin asignar justo detrás de la partición. Haz copia de lo importante antes.").weak().small());
                        }
                    }
                }) {
                    Some(true) if rng.is_some() => {
                        let (min, max) = rng.unwrap();
                        let bytes = ((*gb * 1e9) as u64).clamp(min, max);
                        action = Some(Box::new(move || disks::resize(d, p, bytes).map(|_| format!("Nuevo tamaño: {}", fmt_size(bytes)))));
                        close = true;
                    }
                    Some(false) => close = true,
                    _ => {}
                }
            }
            Dlg::Delete { disk, part, name, typed } => {
                let (d, p) = (*disk, *part);
                let text = format!("Se eliminará la partición «{}» y se perderá todo su contenido.", name);
                match widgets::confirm_typed(ctx, "Eliminar partición", &text, "ELIMINAR", typed) {
                    Some(true) => {
                        action = Some(Box::new(move || disks::delete(d, p).map(|_| "Partición eliminada.".into())));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dlg::Create { disk, max, gb, fs, label } => {
                let (d, mx) = (*disk, *max);
                match widgets_window(ctx, "Crear partición", |ui| {
                    ui.add(egui::Slider::new(gb, 0.1..=(mx as f64 / 1e9)).suffix(" GB").max_decimals(1));
                    ui.horizontal(|ui| {
                        for f in ["NTFS", "exFAT", "FAT32"] {
                            ui.radio_value(fs, f.to_string(), f);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Nombre:");
                        ui.add(egui::TextEdit::singleline(label).desired_width(200.0));
                    });
                }) {
                    Some(true) => {
                        let size = (*gb * 1e9) as u64;
                        let size = if size + (16 << 20) >= mx { None } else { Some(size) };
                        let (f, l) = (fs.clone(), label.clone());
                        action = Some(Box::new(move || disks::create(d, size, &f, &l).map(|_| "Partición creada.".into())));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
            Dlg::Init { disk, gpt } => {
                let d = *disk;
                match widgets_window(ctx, "Inicializar disco", |ui| {
                    ui.label("El disco no tiene tabla de particiones. Elige el tipo:");
                    ui.radio_value(gpt, true, "GPT (recomendado, discos de más de 2 TB)");
                    ui.radio_value(gpt, false, "MBR (equipos muy antiguos)");
                }) {
                    Some(true) => {
                        let g = *gpt;
                        action = Some(Box::new(move || disks::initialize(d, g).map(|_| "Disco inicializado.".into())));
                        close = true;
                    }
                    Some(false) => close = true,
                    None => {}
                }
            }
        }
        if close {
            self.dialog = None;
        }
        if let Some(a) = action {
            sh.msg("Trabajando…");
            self.run_action(ctx, a);
        }
    }

    // ------------------------------------------------------------------ Salud y velocidad

    fn ui_health(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let busy_bench = self.bench_job.is_some();
        let busy_surf = self.surface_job.is_some();
        let busy_diag = self.diag_job.is_some();
        if let Some(j) = &self.bench_job {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.surface_job {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.diag_job {
            widgets::job_status(ui, j);
        }
        let mut start_diag: Option<Disk> = None;
        let mut start_bench: Option<char> = None;
        let mut start_surface: Option<Disk> = None;
        let mut fix: Option<Fix> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for d in &self.disks {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(d.title()).size(17.0).strong());
                        ui.label(RichText::new(format!("{} · {} · {}", fmt_size(d.size), d.media_es(), d.bus)).weak());
                    });
                    ui.horizontal_wrapped(|ui| {
                        let stat = |ui: &mut Ui, k: &str, v: String, c: Color32| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(k).weak().small());
                                ui.label(RichText::new(v).strong().color(c));
                            });
                            ui.add_space(18.0);
                        };
                        let hc = match d.health.as_str() {
                            "Healthy" => widgets::accent(),
                            "Warning" => widgets::warn_color(),
                            "Unhealthy" => widgets::danger(),
                            _ => Color32::GRAY,
                        };
                        stat(ui, "Estado", d.health_es().into(), hc);
                        let fg = ui.visuals().text_color();
                        stat(ui, "Temperatura", d.temp.map(|t| format!("{} °C", t)).unwrap_or("—".into()), fg);
                        stat(ui, "Desgaste", d.wear.map(|w| format!("{}%", w)).unwrap_or("—".into()), fg);
                        stat(ui, "Horas encendido", d.hours.map(|h| fmt_num(h)).unwrap_or("—".into()), fg);
                        stat(ui, "Encendidos", d.starts.map(|h| fmt_num(h)).unwrap_or("—".into()), fg);
                        stat(
                            ui,
                            "Errores lectura/escritura",
                            match (d.read_err, d.write_err) {
                                (Some(r), Some(w)) => format!("{} / {}", r, w),
                                _ => "—".into(),
                            },
                            fg,
                        );
                    });
                    if d.temp.is_none() && !sh.admin {
                        ui.label(RichText::new("Abre Barrendero como administrador para ver temperatura, desgaste y errores.").weak().small());
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.add_enabled(!busy_diag, egui::Button::new("🩺 Diagnosticar")).on_hover_text("Busca por qué el disco puede ir lento o fallar").clicked() {
                            start_diag = Some(d.clone());
                        }
                        for l in d.letters() {
                            if ui.add_enabled(!busy_bench, egui::Button::new(format!("⚡ Velocidad de {}:", l))).clicked() {
                                start_bench = Some(l);
                            }
                        }
                        if ui
                            .add_enabled(!busy_surf && sh.admin, egui::Button::new("🔍 Test de superficie"))
                            .on_hover_text("Lee todo el disco buscando sectores dañados (solo lectura; puede tardar horas)")
                            .clicked()
                        {
                            start_surface = Some(d.clone());
                        }
                    });
                    for l in d.letters() {
                        if let Some(b) = self.bench.get(&l) {
                            ui.label(format!(
                                "{}:  lectura {} · escritura {} · aleatoria 4K: lectura {} ({:.0} IOPS), escritura {}",
                                l,
                                BenchResult::mbs(b.seq_read),
                                BenchResult::mbs(b.seq_write),
                                BenchResult::mbs(b.rnd_read),
                                b.rnd_read_iops,
                                BenchResult::mbs(b.rnd_write)
                            ));
                        }
                    }
                    if let Some(s) = self.surface.get(&d.number) {
                        let c = if s.bad_sectors.is_empty() { widgets::accent() } else { widgets::danger() };
                        ui.label(
                            RichText::new(format!(
                                "Superficie: {} sectores dañados, {} zonas lentas · media {}/s, mínima {}/s{}",
                                s.bad_sectors.len(),
                                s.slow_blocks,
                                fmt_size(s.avg_speed as u64),
                                fmt_size(s.min_speed as u64),
                                if s.cancelled { " (incompleto)" } else { "" }
                            ))
                            .color(c),
                        );
                        if !s.bad_sectors.is_empty() {
                            ui.label(RichText::new("Hay sectores dañados: copia tus datos y usa «Marcar sectores dañados» en cada unidad del disco para que Windows no los vuelva a usar.").color(widgets::warn_color()));
                        }
                    }
                    if let Some(findings) = self.diag.get(&d.number) {
                        ui.add_space(4.0);
                        for f in findings {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(level_icon(f.level)).color(level_color(f.level)));
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&f.title).strong().color(level_color(f.level)));
                                    if !f.detail.is_empty() {
                                        ui.label(RichText::new(&f.detail).weak());
                                    }
                                });
                                if let Some(x) = &f.fix {
                                    if ui.button(x.label()).clicked() {
                                        fix = Some(x.clone());
                                    }
                                }
                            });
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(d) = start_diag {
            let bench = d.letters().iter().find_map(|l| self.bench.get(l).map(|b| (*l, *b)));
            self.diag_job = Some(Job::spawn(ui.ctx(), move |ctl| {
                ctl.text("Revisando el disco…");
                (d.number, diag::diagnose(&d, bench))
            }));
        }
        if let Some(l) = start_bench {
            self.bench_job = Some(Job::spawn(ui.ctx(), move |ctl| (l, bench::run(l, 1 << 30, ctl))));
        }
        if let Some(d) = start_surface {
            self.surface_job = Some(Job::spawn(ui.ctx(), move |ctl| (d.number, imaging::surface_test(&d, ctl))));
        }
        if let Some(x) = fix {
            if x == Fix::FreeSpace {
                sh.goto = Some(Page::Limpieza);
            } else {
                self.run_action(ui.ctx(), move || diag::apply(&x));
            }
        }
    }

    // ------------------------------------------------------------------ Recuperar archivos

    fn ui_recover(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let letters: Vec<(char, String, bool)> = self
            .disks
            .iter()
            .flat_map(|d| {
                d.parts.iter().filter_map(move |p| {
                    p.letter_char().map(|l| (l, format!("{}: {} ({}) — {}", l, p.label, p.fs, d.media_es()), d.media == "SSD" || d.bus == "NVMe"))
                })
            })
            .collect();
        let is_ssd = letters.iter().find(|x| x.0 == self.rec_letter).map(|x| x.2).unwrap_or(false);
        let busy = self.scan_job.is_some() || self.rec_job.is_some() || self.carve_job.is_some();
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label("Unidad:");
                egui::ComboBox::new("rec_letter", "")
                    .selected_text(letters.iter().find(|x| x.0 == self.rec_letter).map(|x| x.1.clone()).unwrap_or(format!("{}:", self.rec_letter)))
                    .width(330.0)
                    .show_ui(ui, |ui| {
                        for (l, t, _) in &letters {
                            ui.selectable_value(&mut self.rec_letter, *l, t);
                        }
                    });
                if widgets::primary(ui, "🔍 Buscar archivos borrados", !busy && sh.admin) {
                    let l = self.rec_letter;
                    self.scan = None;
                    self.scan_job = Some(Job::spawn(ui.ctx(), move |ctl| ntfs::scan(l, ctl)));
                }
            });
            ui.label(RichText::new("Búsqueda rápida (NTFS): encuentra los archivos borrados con su nombre y carpeta. Para USB/tarjetas FAT32 o exFAT, o discos formateados, usa la búsqueda profunda de abajo.").weak());
            if is_ssd {
                ui.label(
                    RichText::new("⚠ Es un SSD: Windows borra físicamente los datos de los archivos eliminados (TRIM) poco después. Es normal que muchos salgan vacíos.")
                        .color(widgets::warn_color()),
                );
            }
            ui.label(RichText::new("💡 Cuanto antes intentes recuperar, mejor. Y guarda lo recuperado SIEMPRE en otra unidad.").weak());
        });
        if let Some(j) = &self.scan_job {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.rec_job {
            widgets::job_status(ui, j);
        }
        if let Some(j) = &self.carve_job {
            widgets::job_status(ui, j);
        }
        // Resultados de la búsqueda rápida
        let mut do_recover = false;
        if let Some(scan) = &mut self.scan {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text("🔍 Nombre o carpeta…").desired_width(220.0));
                egui::ComboBox::new("rec_cat", "").selected_text(CATS[self.cat]).show_ui(ui, |ui| {
                    for (i, c) in CATS.iter().enumerate() {
                        ui.selectable_value(&mut self.cat, i, *c);
                    }
                });
                ui.checkbox(&mut self.only_ok, "Solo recuperables");
            });
            let key = (self.filter.to_lowercase(), self.cat, self.only_ok, scan.files.len());
            if key != self.view_key {
                self.view = scan
                    .files
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| {
                        (!key.2 || f.state.recoverable())
                            && (key.1 == 0 || crate::disk::category(std::path::Path::new(&f.name)) + 1 == key.1)
                            && (key.0.is_empty() || f.name.to_lowercase().contains(&key.0) || f.path.to_lowercase().contains(&key.0))
                    })
                    .map(|(i, _)| i)
                    .collect();
                self.view_key = key;
            }
            let sel = scan.files.iter().filter(|f| f.selected).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{} mostrados de {} · {} marcados", fmt_num(self.view.len() as u64), fmt_num(scan.files.len() as u64), sel)).strong());
                if ui.small_button("Marcar mostrados").clicked() {
                    for &i in &self.view {
                        let f = &mut scan.files[i];
                        f.selected = matches!(f.state, ntfs::State::Good | ntfs::State::Partial(_)) && f.check != Some(false);
                    }
                }
                if ui.small_button("Desmarcar todo").clicked() {
                    scan.files.iter_mut().for_each(|f| f.selected = false);
                }
                ui.checkbox(&mut self.keep_tree, "Recrear las carpetas originales");
                if ui.add_enabled(sel > 0 && !busy, egui::Button::new(RichText::new(format!("♻ Recuperar {} marcados…", sel)).strong())).clicked() {
                    do_recover = true;
                }
            });
            let view = &self.view;
            let files = &mut scan.files;
            ui.push_id("rec_table", |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(28.0))
                    .column(Column::initial(240.0).clip(true))
                    .column(Column::remainder().at_least(200.0).clip(true))
                    .column(Column::exact(85.0))
                    .column(Column::exact(125.0))
                    .column(Column::exact(110.0))
                    .min_scrolled_height(0.0)
                    .max_scroll_height(f32::INFINITY)
                    .header(24.0, |mut h| {
                        for t in ["", "Nombre", "Carpeta original", "Tamaño", "Modificado", "Estado"] {
                            h.col(|ui| {
                                ui.strong(t);
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(26.0, view.len(), |mut row| {
                            let f = &mut files[view[row.index()]];
                            row.col(|ui| {
                                ui.add_enabled(f.state.recoverable(), egui::Checkbox::without_text(&mut f.selected));
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(RichText::new(&f.name).strong()).truncate()).on_hover_text(&f.name);
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(RichText::new(&f.path).weak()).truncate()).on_hover_text(&f.path);
                            });
                            row.col(|ui| {
                                ui.label(fmt_size(f.size));
                            });
                            row.col(|ui| {
                                ui.label(ntfs::filetime_str(f.mtime));
                            });
                            row.col(|ui| {
                                if f.check == Some(false) && f.state.recoverable() {
                                    ui.label(RichText::new("⚠ No es un .".to_string() + f.name.rsplit_once('.').map(|x| x.1).unwrap_or("") + " real").color(widgets::warn_color()))
                                        .on_hover_text("Su contenido no corresponde a su extensión: suele ser un archivo temporal o un marcador de descarga, no el archivo de verdad.");
                                } else {
                                    let c = match f.state {
                                        ntfs::State::Good => widgets::accent(),
                                        ntfs::State::Partial(_) | ntfs::State::Reused => widgets::warn_color(),
                                        _ => Color32::GRAY,
                                    };
                                    ui.label(RichText::new(f.state.text()).color(c)).on_hover_text(
                                        "«Bueno» significa que su espacio no lo usa ningún archivo actual. \
                                         Si el disco es un SSD, o ese espacio lo usó y borró otro archivo después, el contenido puede no ser el original.",
                                    );
                                }
                            });
                        });
                    });
            });
        } else {
            // Búsqueda profunda (solo cuando no hay resultados de la rápida a la vista)
            ui.add_space(6.0);
            card(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("🔬 Búsqueda profunda por tipo de archivo").size(17.0).strong());
                ui.label(RichText::new("Recorre la unidad entera buscando archivos por su contenido. Encuentra fotos y documentos aunque la unidad esté formateada o sea FAT32/exFAT, pero sin nombres originales y solo si no estaban troceados.").weak());
                ui.horizontal_wrapped(|ui| {
                    for (k, on) in self.kinds.iter_mut() {
                        ui.checkbox(on, k.name());
                    }
                });
                ui.checkbox(&mut self.free_only, "Mirar solo el espacio libre (más rápido; solo NTFS)");
                if widgets::primary(ui, "🔬 Empezar búsqueda profunda…", !busy && sh.admin) {
                    if let Some(dest) = rfd::FileDialog::new().set_title("Carpeta donde guardar lo recuperado (en OTRA unidad)").pick_folder() {
                        let l = self.rec_letter;
                        if dest.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase()) == Some(l) {
                            sh.msg("Elige una carpeta en OTRA unidad: guardar en la misma sobrescribiría lo que intentas recuperar.");
                        } else {
                            let kinds: Vec<Kind> = self.kinds.iter().filter(|k| k.1).map(|k| k.0).collect();
                            let fo = self.free_only;
                            let d = dest.join(format!("Recuperado de {} {}", l, now_file_str()));
                            self.carve_job = Some(Job::spawn(ui.ctx(), move |ctl| carve::carve(l, &kinds, &d, fo, ctl)));
                        }
                    }
                }
            });
        }
        if do_recover {
            let Some(scan) = &self.scan else { return };
            if let Some(dest) = rfd::FileDialog::new().set_title("Carpeta donde guardar lo recuperado (en OTRA unidad)").pick_folder() {
                let l = scan.letter;
                if dest.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase()) == Some(l) {
                    sh.msg("Elige una carpeta en OTRA unidad: guardar en la misma sobrescribiría lo que intentas recuperar.");
                    return;
                }
                let sel: Vec<ntfs::Deleted> = scan.files.iter().filter(|f| f.selected).cloned().collect();
                let keep = self.keep_tree;
                let base = dest.join(format!("Recuperado de {} {}", l, now_file_str()));
                self.rec_job = Some(Job::spawn(ui.ctx(), move |ctl| {
                    let fs = ntfs::Ntfs::open(l)?;
                    let (mut ok, mut fail, mut zeros, mut bad, mut bytes) = (0, 0, 0, 0, 0u64);
                    let mut report = String::new();
                    let n = sel.len().max(1);
                    for (i, f) in sel.iter().enumerate() {
                        if ctl.cancelled() {
                            break;
                        }
                        ctl.set(format!("Recuperando {} ({}/{})", f.name, i + 1, n), i as f32 / n as f32);
                        let dir = if keep {
                            let rel: String = f.path.chars().skip(3).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
                            base.join(rel.replace('…', "_"))
                        } else {
                            base.clone()
                        };
                        if std::fs::create_dir_all(&dir).is_err() {
                            fail += 1;
                            continue;
                        }
                        let out = ntfs::unique_path(&dir, &f.name);
                        let shown = out.strip_prefix(&base).map(|p| p.display().to_string()).unwrap_or_else(|_| f.name.clone());
                        match ntfs::recover(&fs, f, &out, ctl) {
                            Ok(r) => {
                                ok += 1;
                                bytes += f.size;
                                if r.zeros {
                                    zeros += 1;
                                    report.push_str(&format!("VACÍO (TRIM del SSD, ya no existen los datos): {}\r\n", shown));
                                } else if r.check == Some(false) {
                                    bad += 1;
                                    report.push_str(&format!(
                                        "NO ES LO QUE DICE SU EXTENSIÓN (contenido de otro archivo o un archivo temporal): {}\r\n",
                                        shown
                                    ));
                                }
                            }
                            Err(e) => {
                                fail += 1;
                                report.push_str(&format!("ERROR: {}: {}\r\n", shown, e));
                            }
                        }
                    }
                    if !report.is_empty() {
                        let head = "Archivos recuperados con problemas.\r\nLos marcados como «no es lo que dice su extensión» \
                                    no se abrirán con su programa: su contenido no corresponde a ese tipo de archivo.\r\n\r\n";
                        let _ = std::fs::write(base.join("informe.txt"), format!("{}{}", head, report));
                    }
                    let _ = std::process::Command::new("explorer.exe").arg(&base).spawn();
                    Ok((ok, fail, zeros, bad, bytes))
                }));
            }
        }
        if self.scan.is_some() && !busy && ui.button("⬅ Volver a la búsqueda profunda / nueva búsqueda").clicked() {
            self.scan = None;
        }
    }

    // ------------------------------------------------------------------ Clonar e imágenes

    fn ui_clone(&mut self, ui: &mut Ui, sh: &mut Shared) {
        let busy = self.copy_job.is_some();
        if let Some(j) = &self.copy_job {
            widgets::job_status(ui, j);
        }
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.mode, 0, "Disco → imagen");
            ui.radio_value(&mut self.mode, 1, "Imagen → disco");
            ui.radio_value(&mut self.mode, 2, "Disco → disco (clonar)");
            ui.radio_value(&mut self.mode, 3, "Copia del sistema (Windows)");
        });
        ui.add_space(4.0);
        let disks = self.disks.clone();
        let disk_name = |n: Option<u32>| {
            n.and_then(|n| disks.iter().find(|d| d.number == n))
                .map(|d| format!("{} ({})", d.title(), fmt_size(d.size)))
                .unwrap_or_else(|| "Elegir…".into())
        };
        let pick_disk = |ui: &mut Ui, id: &str, sel: &mut Option<u32>, allow_windows: bool| {
            egui::ComboBox::new(id, "").selected_text(disk_name(*sel)).width(380.0).show_ui(ui, |ui| {
                for d in &disks {
                    if !allow_windows && d.is_windows_disk() {
                        continue;
                    }
                    ui.selectable_value(sel, Some(d.number), format!("{} ({}){}", d.title(), fmt_size(d.size), if d.is_windows_disk() { " — Windows" } else { "" }));
                }
            });
        };
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            match self.mode {
                0 => {
                    ui.label("Copia un disco entero (sector a sector) a un archivo .img. Útil para guardar un USB, una tarjeta o un disco antes de tocarlo.");
                    ui.horizontal(|ui| {
                        ui.label("Disco:");
                        pick_disk(ui, "img_src", &mut self.src, false);
                    });
                    ui.horizontal(|ui| {
                        if ui.button("📁 Guardar como…").clicked() {
                            self.img = rfd::FileDialog::new().add_filter("Imagen de disco", &["img"]).set_file_name("disco.img").save_file();
                        }
                        ui.label(self.img.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "sin elegir".into()));
                    });
                }
                1 => {
                    ui.label(RichText::new("Escribe una imagen .img en un disco. ⚠ Se borra todo lo que haya en el disco de destino.").color(widgets::warn_color()));
                    ui.horizontal(|ui| {
                        if ui.button("📁 Elegir imagen…").clicked() {
                            self.img = rfd::FileDialog::new().add_filter("Imagen de disco", &["img", "bin", "iso"]).pick_file();
                        }
                        ui.label(self.img.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "sin elegir".into()));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Disco de destino:");
                        pick_disk(ui, "img_dst", &mut self.dst, false);
                    });
                    ui.checkbox(&mut self.verify, "Verificar después de escribir (recomendado)");
                }
                2 => {
                    ui.label(RichText::new("Copia un disco entero en otro, sector a sector. ⚠ Se borra todo lo que haya en el disco de destino.").color(widgets::warn_color()));
                    ui.label(RichText::new("El disco de Windows no se puede clonar con Windows en marcha (saldría una copia inconsistente): usa «Copia del sistema».").weak());
                    ui.horizontal(|ui| {
                        ui.label("Origen:");
                        pick_disk(ui, "cl_src", &mut self.src, false);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Destino:");
                        pick_disk(ui, "cl_dst", &mut self.dst, false);
                    });
                    ui.checkbox(&mut self.verify, "Verificar después de copiar (recomendado)");
                    ui.label(RichText::new("Los sectores dañados del origen se rellenan con ceros y se informa de cuántos había.").weak().small());
                }
                _ => {
                    ui.label("Crea una «imagen del sistema» con la herramienta de Windows: copia completa de Windows, programas y archivos de C:. Se restaura desde el arranque (Solucionar problemas → Recuperación de imagen del sistema), incluso en un disco nuevo.");
                    let windows_letters: Vec<char> = self.disks.iter().filter(|d| d.is_windows_disk()).flat_map(|d| d.letters()).collect();
                    let targets: Vec<(char, String)> = self
                        .disks
                        .iter()
                        .flat_map(|d| d.parts.iter().map(move |p| (p, d)))
                        .filter(|(p, _)| p.fs == "NTFS")
                        .filter_map(|(p, _)| p.letter_char().map(|l| (l, format!("{}: {} — {} libres", l, p.label, fmt_size(p.free)))))
                        .filter(|(l, _)| !windows_letters.contains(l))
                        .collect();
                    ui.horizontal(|ui| {
                        ui.label("Guardar en:");
                        egui::ComboBox::new("wb_target", "")
                            .selected_text(targets.iter().find(|t| t.0 == self.wb_target).map(|t| t.1.clone()).unwrap_or("Elegir…".into()))
                            .width(320.0)
                            .show_ui(ui, |ui| {
                                for (l, t) in &targets {
                                    ui.selectable_value(&mut self.wb_target, *l, t);
                                }
                            });
                    });
                    ui.label(RichText::new("Necesita tanto espacio libre como lo que ocupa C:. Se abre una ventana con el progreso.").weak());
                    if widgets::primary(ui, "📀 Crear copia del sistema", targets.iter().any(|t| t.0 == self.wb_target)) {
                        let cmd = format!("wbAdmin start backup -backupTarget:{}: -include:{} -allCritical -quiet", self.wb_target, system_drive());
                        if admin_console(&cmd) {
                            sh.msg("Copia del sistema en marcha en otra ventana.");
                        } else {
                            sh.msg("No se concedieron permisos de administrador.");
                        }
                    }
                }
            }
            if self.mode < 3 {
                ui.add_space(6.0);
                let ready = match self.mode {
                    0 => self.src.is_some() && self.img.is_some(),
                    1 => self.dst.is_some() && self.img.is_some(),
                    _ => self.src.is_some() && self.dst.is_some() && self.src != self.dst,
                };
                if widgets::primary(ui, "Empezar", ready && !busy && sh.admin) {
                    self.typed.clear();
                    self.ask_copy = true;
                }
            }
        });
        if self.ask_copy {
            let find = |n: Option<u32>| n.and_then(|n| self.disks.iter().find(|d| d.number == n)).cloned();
            let (src, dst, img) = (find(self.src), find(self.dst), self.img.clone());
            let all = self.disks.clone();
            let verify = self.verify;
            let res = match self.mode {
                0 => {
                    let (Some(s), Some(i)) = (src.clone(), img.clone()) else {
                        self.ask_copy = false;
                        return;
                    };
                    let text = format!("Se copiará {} ({}) a {}. Necesitas ese espacio libre en el destino.", s.title(), fmt_size(s.size), i.display());
                    widgets::confirm(ui.ctx(), "¿Crear imagen?", &text, "Crear imagen")
                }
                _ => {
                    let Some(d) = dst.clone() else {
                        self.ask_copy = false;
                        return;
                    };
                    let text = format!("Se BORRARÁ TODO el contenido de {} ({}) y se sustituirá por la copia.", d.title(), fmt_size(d.size));
                    widgets::confirm_typed(ui.ctx(), "Borrar el disco de destino", &text, &format!("BORRAR DISCO {}", d.number), &mut self.typed)
                }
            };
            match res {
                Some(true) => {
                    self.ask_copy = false;
                    let mode = self.mode;
                    if mode == 0 {
                        let (Some(s), Some(i)) = (src.as_ref(), img.as_ref()) else { return };
                        let dl = i.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase());
                        if dl.map(|c| s.letters().contains(&c)).unwrap_or(false) {
                            sh.msg("La imagen no puede guardarse en el mismo disco que se copia.");
                            return;
                        }
                    }
                    self.copy_job = Some(Job::spawn(ui.ctx(), move |ctl| match mode {
                        0 => imaging::disk_to_image(src.as_ref().unwrap(), img.as_ref().unwrap(), ctl),
                        1 => imaging::image_to_disk(img.as_ref().unwrap(), dst.as_ref().unwrap(), &all, verify, ctl),
                        _ => imaging::clone_disk(src.as_ref().unwrap(), dst.as_ref().unwrap(), &all, verify, ctl),
                    }));
                }
                Some(false) => self.ask_copy = false,
                None => {}
            }
        }
    }
}

/// Ventana sencilla con Aceptar/Cancelar alrededor de un contenido.
fn widgets_window(ctx: &egui::Context, title: &str, content: impl FnOnce(&mut Ui)) -> Option<bool> {
    let mut r = None;
    egui::Window::new(RichText::new(title).strong())
        .id(egui::Id::new(("dlg", title)))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            content(ui);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::primary(ui, "Aceptar", true) {
                    r = Some(true);
                }
                if widgets::secondary(ui, "Cancelar", true) {
                    r = Some(false);
                }
            });
        });
    r
}
