// Barrendero: limpiador y optimizador de Windows sin publicidad.
#![windows_subsystem = "windows"]

mod bench;
mod carve;
mod cleaner;
mod diag;
mod disks;
mod imaging;
mod ntfs;
mod rawio;
mod config;
mod cookies;
mod disk;
mod finders;
mod hogs;
mod icon;
mod jobs;
mod programs;
mod registry;
mod schedule;
#[cfg(test)]
mod selftest;
mod space;
mod startup;
mod system;
mod tweaks;
mod updater;
mod ui;
mod util;
mod wiper;

use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--auto")) {
        cleaner::run_auto();
        return;
    }
    let size = 64;
    let icon = egui::IconData { rgba: icon::icon_rgba(size), width: size, height: size };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if util::is_admin() { "Barrendero (administrador)" } else { "Barrendero" })
            .with_inner_size([1220.0, 780.0])
            .with_min_inner_size([940.0, 620.0])
            .with_icon(std::sync::Arc::new(icon)),
        ..Default::default()
    };
    let _ = eframe::run_native("Barrendero", options, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))));
}
