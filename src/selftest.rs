// Pruebas de solo lectura contra el equipo real (no borran nada).
// Ejecutar con: cargo test -- --nocapture --test-threads=1
use crate::cleaner;
use crate::config::Config;
use crate::jobs::Ctl;
use crate::util::*;

#[test]
fn analisis_limpieza_solo_lectura() {
    let cfg = Config::default();
    let items = cleaner::build_items(&cfg);
    println!("Elementos detectados: {}", items.len());
    let ctl = Ctl::default();
    let opts = cleaner::Options::from_cfg(&cfg);
    let an = cleaner::analyze(&items, &opts, &ctl);
    let mut reps: Vec<_> = an.reports.iter().collect();
    reps.sort_by_key(|r| std::cmp::Reverse(r.size));
    for r in reps {
        println!("  {:<60} {:>10} {:>8} archivos", r.label, fmt_size(r.size), r.count);
    }
    println!("TOTAL analizable: {} en {} archivos", fmt_size(an.total), an.count);
    assert!(!items.is_empty());
}

#[test]
fn registro_solo_lectura() {
    let ctl = Ctl::default();
    let issues = crate::registry::scan(&crate::registry::RegCat::ALL, &ctl);
    println!("Problemas de registro: {}", issues.len());
    for i in issues.iter().take(40) {
        println!("  [{}] {} | {}", i.cat.name(), i.detail, i.location());
    }
}

#[test]
fn inicio_y_programas() {
    let st = crate::startup::list();
    println!("Entradas de inicio: {}", st.len());
    for e in &st {
        println!("  {} [{}] {} -> {}", if e.enabled { "ON " } else { "OFF" }, e.location, e.name, e.command);
    }
    let progs = crate::programs::list_win32();
    println!("Programas instalados: {} (huérfanos: {})", progs.len(), progs.iter().filter(|p| p.orphan).count());
    for p in progs.iter().filter(|p| p.orphan) {
        println!("  huérfano: {} | {}", p.name, p.uninstall);
    }
}

#[test]
fn sistema() {
    println!("{}", crate::system::os_name());
    println!("{}", crate::system::cpu_name());
    println!("{:?}", crate::system::gpu_names());
    let m = crate::system::memory();
    println!("RAM {} / {} ({}%)", fmt_size(m.total - m.avail), fmt_size(m.total), m.load);
    for d in crate::system::drives() {
        println!("{} {} libres de {}", d.title(), fmt_size(d.free), fmt_size(d.total));
    }
    println!("Papelera: {:?}", crate::system::recycle_bin_info());
    println!("Tarea programada existe: {}", crate::schedule::exists());
}

#[test]
#[ignore]
fn analizador_disco_c() {
    let t = std::time::Instant::now();
    let rep = crate::disk::analyze(std::path::PathBuf::from("C:\\"), &Ctl::default());
    println!("C:\\ -> {} en {} archivos, {:.1} s", fmt_size(rep.total), fmt_num(rep.files), t.elapsed().as_secs_f32());
    // Las 40 carpetas más grandes a cualquier profundidad que no estén dentro de otra de la lista.
    let mut all: Vec<(&std::path::PathBuf, u64)> = rep.dirs.iter().map(|(k, v)| (k, v.size)).collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.1));
    let mut shown: Vec<&std::path::PathBuf> = Vec::new();
    for (k, s) in all {
        if shown.len() >= 40 || s < (1u64 << 30) {
            break;
        }
        // Solo las "hojas grandes": si un hijo tiene casi todo su tamaño, mostrar el hijo.
        let big_child = rep.children.get(k).map(|c| c.iter().any(|ch| rep.dirs[ch].size * 10 >= s * 7)).unwrap_or(false);
        if !big_child {
            println!("  {:>10}  {}", fmt_size(s), k.display());
            shown.push(k);
        }
    }
    for f in rep.largest.iter().take(15) {
        println!("  archivo {:>10}  {}", fmt_size(f.1), f.0.display());
    }
}

#[test]
fn cookies_winget_espacio_solo_lectura() {
    let dbs = crate::cleaner::cookie_databases(&Config::default());
    println!("Bases de cookies: {}", dbs.len());
    let doms = crate::cookies::all_domains(&dbs);
    println!("Dominios con cookies: {} (primeros: {:?})", doms.len(), doms.iter().take(5).collect::<Vec<_>>());
    assert!(crate::cookies::kept("mail.google.com", &["google.com".into()]));
    assert!(crate::cookies::kept(".google.com", &["https://www.google.com/".into()]));
    assert!(!crate::cookies::kept("notgoogle.com", &["google.com".into()]));
    assert_eq!(crate::cookies::base_domain("a.b.bbc.co.uk"), "bbc.co.uk");
    let ups = crate::updater::list().unwrap();
    println!("Actualizaciones winget: {}", ups.len());
    for u in ups.iter().take(5) {
        println!("  {} | {} | {} -> {}", u.name, u.id, u.current, u.available);
    }
    let s = crate::space::scan();
    println!(
        "hiberfil {} (activa {}), pagefile {}, sombras {:?}/{:?} err {:?}, old {:?}",
        fmt_size(s.hiberfil), s.hibernate_on, fmt_size(s.pagefile), s.shadow_used, s.shadow_max, s.shadow_err, s.old_windows
    );
    for t in crate::tweaks::TWEAKS {
        println!("  anuncio '{}': quitado={}", t.name, crate::tweaks::is_blocked(t));
    }
}

#[test]
#[ignore]
fn tiempos_hilo_interfaz() {
    let t = |name: &str, f: &dyn Fn()| {
        let mut worst = 0u128;
        let mut sum = 0u128;
        for _ in 0..5 {
            let s = std::time::Instant::now();
            f();
            let ms = s.elapsed().as_millis();
            worst = worst.max(ms);
            sum += ms;
        }
        println!("{:<28} media {:>5} ms   peor {:>5} ms", name, sum / 5, worst);
    };
    t("drives()", &|| {
        crate::system::drives();
    });
    t("recycle_bin_info()", &|| {
        crate::system::recycle_bin_info();
    });
    t("memory()", &|| {
        crate::system::memory();
    });
    t("startup::list()", &|| {
        crate::startup::list();
    });
    t("build_items()", &|| {
        crate::cleaner::build_items(&Config::default());
    });
    t("schedule::exists()", &|| {
        crate::schedule::exists();
    });
    t("programs::list_win32()", &|| {
        crate::programs::list_win32();
    });
    t("tweaks::is_blocked (todos)", &|| {
        for x in crate::tweaks::TWEAKS {
            crate::tweaks::is_blocked(x);
        }
    });
}

#[test]
fn discos_solo_lectura() {
    let disks = crate::disks::list().expect("Get-Disk");
    for d in &disks {
        println!(
            "Disco {} {} {} {} {} salud={} windows={} temp={:?} desgaste={:?} horas={:?}",
            d.number, d.model, fmt_size(d.size), d.media, d.bus, d.health, d.is_windows_disk(), d.temp, d.wear, d.hours
        );
        for p in &d.parts {
            println!("   part {} {:?} {} {} {} protegida={}", p.number, p.letter_char(), p.fs, fmt_size(p.size), p.kind, p.protected());
        }
        for f in crate::diag::diagnose(d, None) {
            println!("   [{:?}] {} {:?}", f.level, f.title, f.fix);
        }
    }
    assert!(disks.iter().any(|d| d.is_windows_disk()));
}

#[test]
#[ignore]
fn velocidad_c() {
    let r = crate::bench::run('C', 256 << 20, &Ctl::default()).unwrap();
    println!("C: {:?}", r);
}

/// Pruebas que necesitan administrador (lectura directa del disco). Escribe el resultado en un archivo.
#[test]
#[ignore]
fn elevado_solo_lectura() {
    let out = std::env::var("LIMPIADOR_TEST_OUT").unwrap_or_else(|_| "elevado.txt".into());
    let mut s = String::new();
    let ctl = Ctl::default();
    let t = std::time::Instant::now();
    match crate::ntfs::scan('C', &ctl) {
        Ok(r) => {
            let good = r.files.iter().filter(|f| f.state == crate::ntfs::State::Good).count();
            s += &format!(
                "NTFS C: {} registros, {} borrados, {} en buen estado, {:.1} s\n",
                r.records,
                r.files.len(),
                good,
                t.elapsed().as_secs_f32()
            );
            for f in r.files.iter().take(15) {
                s += &format!("  {} | {} | {} | {}\n", f.name, f.path, fmt_size(f.size), f.state.text());
            }
        }
        Err(e) => s += &format!("NTFS C: ERROR {}\n", e),
    }
    let dest = std::path::PathBuf::from(&out).with_extension("carve");
    let t = std::time::Instant::now();
    let kinds = [crate::carve::Kind::Jpeg, crate::carve::Kind::Png, crate::carve::Kind::Pdf];
    match crate::carve::carve('E', &kinds, &dest, true, &ctl) {
        Ok(c) => s += &format!("Carving E: (espacio libre) {} archivos, {}, {:.1} s → {}\n", c.found, fmt_size(c.bytes), t.elapsed().as_secs_f32(), dest.display()),
        Err(e) => s += &format!("Carving E: ERROR {}\n", e),
    }
    for d in crate::disks::list().unwrap_or_default() {
        s += &format!("SMART disco {}: temp {:?} desgaste {:?} horas {:?} errores {:?}/{:?}\n", d.number, d.temp, d.wear, d.hours, d.read_err, d.write_err);
    }
    std::fs::write(&out, s).unwrap();
}

#[test]
fn utilidades() {
    assert_eq!(fmt_size(1536), "1,5 KB");
    assert_eq!(fmt_num(1234567), "1.234.567");
    assert_eq!(
        command_exe("\"C:\\Program Files\\App\\app.exe\" --min").as_deref(),
        Some("C:\\Program Files\\App\\app.exe")
    );
    assert_eq!(command_exe("C:\\Program Files\\App\\app.exe --min").as_deref(), Some("C:\\Program Files\\App\\app.exe"));
    assert_eq!(command_exe("MsiExec.exe /X{1234}"), None);
    assert_eq!(command_exe("rundll32.exe shell32.dll,Foo"), None);
    assert!(is_protected_root(std::path::Path::new("C:\\")));
    assert!(is_protected_root(&windir()));
    assert!(!is_protected_root(&std::env::temp_dir()));
    assert!(!path_missing("C:\\Windows\\System32\\notepad.exe"));
    assert!(path_missing("C:\\NoExiste_Limpiador_123\\x.exe"));
    assert!(!path_missing("Q:\\unidad_que_no_existe\\x.exe"));
}
