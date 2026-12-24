// Devoradores de espacio: cosas grandes que la limpieza normal no puede tratar como simples archivos basura
// (discos virtuales, carpetas de compilación, extensiones viejas, restos atascados en la papelera, Sandbox).
// Aquí nada se borra solo: cada hallazgo se enseña con su tamaño y el usuario decide.
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use walkdir::WalkDir;
use windows_sys::Win32::Foundation::{GetLastError, SetLastError};
use windows_sys::Win32::Storage::FileSystem::GetCompressedFileSizeW;
use winreg::enums::*;
use winreg::RegKey;

use crate::jobs::Ctl;
use crate::util::*;

const MB: u64 = 1 << 20;
/// Por debajo de esto no merece la pena enseñarlo.
const MIN_SHOW: u64 = 50 * MB;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// Archivos de OneDrive (y similares) que están en la nube y no ocupan sitio aquí.
const CLOUD_ONLY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
/// Lo máximo que se mira en cada disco aparte de las carpetas personales (un disco duro lento puede tardar mucho).
const DRIVE_TIME: Duration = Duration::from_secs(25);
const VDISK_EXT: [&str; 6] = ["vhdx", "vhd", "avhdx", "vmdk", "vdi", "qcow2"];

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Encoge el disco de una distribución de WSL sin perder nada.
    CompactWsl { distro: String, vhd: PathBuf },
    /// Borra lo intermedio de una carpeta `target` de Rust y conserva los programas ya compilados.
    CleanRust(PathBuf),
    /// Borra elementos que tienen que estar dentro de `root`.
    Delete { root: PathBuf, items: Vec<PathBuf> },
    DisableSandbox,
    /// Solo informa: lo gestiona otro programa.
    Info,
}

#[derive(Clone, Debug)]
pub struct Hog {
    pub icon: &'static str,
    pub title: String,
    pub path: PathBuf,
    pub size: u64,
    pub detail: String,
    pub action: Action,
    /// Texto del botón.
    pub button: &'static str,
    /// Qué pasa al aceptar (ventana de confirmación).
    pub confirm: String,
    pub admin: bool,
    /// Programas que tienen que estar cerrados.
    pub blockers: Vec<String>,
}

pub struct Done {
    pub freed: u64,
    pub msg: String,
}

// ---------- Medir ----------

/// Espacio que un archivo ocupa de verdad en el disco (los discos virtuales dispersos ocupan menos de lo que dicen).
pub fn allocated(p: &Path) -> u64 {
    let w = wide(p.as_os_str());
    unsafe {
        let mut high = 0u32;
        SetLastError(0);
        let low = GetCompressedFileSizeW(w.as_ptr(), &mut high);
        if low == u32::MAX && GetLastError() != 0 {
            return std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        }
        ((high as u64) << 32) | low as u64
    }
}

fn is_reparse(p: &Path) -> bool {
    std::fs::symlink_metadata(p)
        .map(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
        .unwrap_or(false)
}

fn size_of(p: &Path) -> u64 {
    WalkDir::new(p)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.metadata().map(|m| if m.file_attributes() & CLOUD_ONLY != 0 { 0 } else { m.len() }).unwrap_or(0))
        .sum()
}

fn days_since(p: &Path) -> Option<u64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(t).ok()?.as_secs() / 86400)
}

fn age_text(days: Option<u64>) -> String {
    match days {
        None => String::new(),
        Some(0) => " Último uso: hoy.".into(),
        Some(1) => " Último uso: ayer.".into(),
        Some(d) => format!(" Último uso: hace {} días.", d),
    }
}

// ---------- Búsqueda ----------

#[derive(Default)]
pub struct Found {
    pub hogs: Vec<Hog>,
    /// Discos demasiado grandes o lentos para mirarlos enteros.
    pub partial: Vec<String>,
}

/// Una zona del equipo que hay que recorrer.
struct Area {
    root: PathBuf,
    depth: usize,
    /// Carpetas de primer nivel que no se miran (en minúsculas).
    skip_top: Vec<String>,
    /// Buscar también carpetas de proyectos (en las de datos de programas solo interesan los discos virtuales).
    projects: bool,
    limit: Option<Duration>,
}

fn key(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('\\').to_lowercase()
}

/// Zonas donde buscar en este equipo: carpetas personales (estén donde estén), datos de programas y todos los discos fijos.
fn areas() -> Vec<Area> {
    let up = user_profile();
    let full = |root: PathBuf, projects: bool, skip: &[&str]| Area {
        root,
        depth: if projects { 7 } else { 10 },
        skip_top: skip.iter().map(|s| s.to_string()).collect(),
        projects,
        limit: None,
    };
    let mut v = vec![full(up.clone(), true, &["appdata"])];
    for d in [known_folder("Desktop", "Desktop"), known_folder("Personal", "Documents")] {
        if !key(&d).starts_with(&format!("{}\\", key(&up))) {
            v.push(full(d, true, &[]));
        }
    }
    let public = std::env::var_os("PUBLIC").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!(r"{}\Users\Public", system_drive())));
    for d in [local_appdata(), appdata(), program_data(), public] {
        v.push(full(d, false, &[]));
    }
    for d in crate::system::drives().into_iter().filter(|d| !d.removable) {
        let mut skip: Vec<String> = [
            "windows", "windows.old", "program files", "program files (x86)", "programdata", "recovery", "perflogs", "msocache",
            "system volume information", "windowsapps", "wpsystem", "xboxgames", "steamlibrary", "steam", "epic games", "riot games",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        if d.root.trim_end_matches('\\').eq_ignore_ascii_case(&system_drive()) {
            skip.push("users".into());
        }
        v.push(Area { root: PathBuf::from(&d.root), depth: 6, skip_top: skip, projects: true, limit: Some(DRIVE_TIME) });
    }
    v
}

pub fn scan(ctl: &Ctl) -> Found {
    ctl.set("Buscando en todos los discos…", 0.05);
    let areas = areas();
    // Cada zona en su hilo: un disco lento no retrasa a los demás.
    let walked: Vec<Walked> = std::thread::scope(|s| {
        let hs: Vec<_> = areas.iter().map(|a| s.spawn(move || walk_area(a, ctl))).collect();
        hs.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut f = Found::default();
    let mut vdisks = Vec::new();
    for (a, w) in areas.iter().zip(walked) {
        vdisks.extend(w.vdisks);
        f.hogs.extend(w.hogs);
        if w.partial {
            f.partial.push(a.root.to_string_lossy().trim_end_matches('\\').to_string());
        }
    }
    ctl.set("Midiendo discos virtuales…", 0.5);
    f.hogs.extend(virtual_disks(vdisks));
    ctl.set("Buscando cachés grandes de otros programas…", 0.6);
    let mut roots: Vec<PathBuf> = vec![appdata(), local_appdata(), user_profile().join(r"AppData\LocalLow"), program_data()];
    roots.extend(subdirs(&user_profile()).into_iter().filter(|d| d.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false)));
    f.hogs.extend(loose_caches(&roots, &crate::cleaner::covered_dirs(), ctl));
    ctl.set("Mirando editores, papelera y Sandbox…", 0.9);
    f.hogs.extend(old_extensions(&user_profile()));
    f.hogs.extend(stuck_recycle());
    f.hogs.extend(sandbox());
    f.hogs.retain(|h| h.size >= MIN_SHOW);
    // Dos zonas pueden llegar a la misma carpeta (por ejemplo, un perfil de usuario guardado en D:).
    let mut seen = HashSet::new();
    f.hogs.retain(|h| seen.insert((key(&h.path), h.title.clone())));
    f.hogs.sort_by_key(|h| std::cmp::Reverse(h.size));
    f
}

/// Quita el prefijo `\\?\` para enseñar y comparar rutas.
fn plain(p: &str) -> PathBuf {
    PathBuf::from(p.strip_prefix(r"\\?\").unwrap_or(p))
}

/// Distribuciones de WSL registradas: (nombre, archivo del disco).
fn wsl_distros() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Lxss") else {
        return v;
    };
    for id in k.enum_keys().flatten() {
        let Ok(d) = k.open_subkey(&id) else { continue };
        let (Ok(name), Ok(base)) = (d.get_value::<String, _>("DistributionName"), d.get_value::<String, _>("BasePath")) else {
            continue;
        };
        let file: String = d.get_value("VhdFileName").unwrap_or_else(|_| "ext4.vhdx".into());
        let p = plain(&base).join(file);
        if p.is_file() {
            v.push((name, p));
        }
    }
    v
}

/// Programa al que pertenece un disco virtual, según dónde está guardado.
fn vdisk_owner(p: &Path) -> &'static str {
    // Sin la carpeta del usuario: alguien puede llamarse «docker».
    let s = short(p).to_lowercase();
    for (needle, name) in [
        (".avd", "un emulador de Android"),
        ("claudevm.bundle", "Claude"),
        ("virtualbox", "VirtualBox"),
        ("vmware", "VMware"),
        ("bluestacks", "BlueStacks"),
        ("docker", "Docker"),
        ("ldplayer", "LDPlayer"),
        ("hyper-v", "Hyper-V"),
        ("virtual hard disks", "Hyper-V"),
    ] {
        if s.contains(needle) {
            return name;
        }
    }
    "otro programa"
}

fn virtual_disks(mut found: Vec<PathBuf>) -> Vec<Hog> {
    let mut v = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (name, vhd) in wsl_distros() {
        seen.insert(key(&vhd));
        let low = name.to_lowercase();
        let (who, blockers): (&str, Vec<String>) = if low.contains("salad") {
            ("Lo usa Salad para sus trabajos.", vec!["Salad.exe".into()])
        } else if low.starts_with("docker-desktop") {
            // Las imágenes y contenedores están en otro disco, al lado de este.
            if let Some(up) = vhd.parent().and_then(|p| p.parent()) {
                found.push(up.join(r"disk\docker_data.vhdx"));
            }
            ("Lo usa Docker Desktop.", vec!["Docker Desktop.exe".into()])
        } else {
            ("Es un Linux instalado en Windows.", Vec::new())
        };
        v.push(Hog {
            icon: "🐧",
            title: format!("Disco virtual de WSL: {}", name),
            size: allocated(&vhd),
            path: vhd.clone(),
            detail: format!("{} El archivo crece cuando hace falta, pero no encoge solo aunque se borren cosas dentro. Compactarlo devuelve ese hueco a Windows sin perder nada.", who),
            action: Action::CompactWsl { distro: name.clone(), vhd },
            button: "Compactar",
            confirm: format!("Se cerrará «{}» y se encogerá su disco. No se borra nada de lo que hay dentro. Puede tardar unos minutos; no apagues el equipo mientras tanto.", name),
            admin: false,
            blockers,
        });
    }
    for p in found {
        if !p.is_file() || !seen.insert(key(&p)) {
            continue;
        }
        let owner = vdisk_owner(&p);
        let detail = if owner == "Docker" {
            "Aquí guarda Docker sus imágenes y contenedores. Se vacía desde Docker Desktop (Troubleshoot → Clean / Purge data) o con «docker system prune».".to_string()
        } else {
            format!("Lo gestiona {}: para reducirlo hay que hacerlo desde ese programa. No lo borres a mano.", owner)
        };
        v.push(Hog {
            icon: "💿",
            title: format!("Disco virtual de {}", owner),
            size: allocated(&p),
            path: p,
            detail,
            action: Action::Info,
            button: "",
            confirm: String::new(),
            admin: false,
            blockers: Vec::new(),
        });
    }
    v
}

const LOCKFILES: [&str; 5] = ["package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "bun.lockb"];

fn is_rust_target(p: &Path) -> bool {
    p.join("CACHEDIR.TAG").is_file() && p.join(".rustc_info.json").is_file()
}

/// Un `node_modules` de un proyecto propio (con su archivo de bloqueo), no el de una aplicación ya empaquetada.
fn is_project_modules(p: &Path) -> bool {
    let Some(parent) = p.parent() else { return false };
    let packaged = parent.components().any(|c| c.as_os_str().eq_ignore_ascii_case("resources"));
    !packaged && parent.join("package.json").is_file() && LOCKFILES.iter().any(|l| parent.join(l).is_file())
}

#[derive(Default)]
struct Walked {
    vdisks: Vec<PathBuf>,
    hogs: Vec<Hog>,
    partial: bool,
}

/// Ruta corta para enseñar: relativa a la carpeta del usuario si está dentro.
fn short(p: &Path) -> String {
    p.strip_prefix(user_profile()).unwrap_or(p).display().to_string()
}

fn cloud_note(p: &Path) -> &'static str {
    if p.components().any(|c| c.as_os_str().to_string_lossy().to_lowercase().starts_with("onedrive")) {
        " Está en OneDrive: también desaparecerá de la nube y de tus otros equipos."
    } else {
        ""
    }
}

fn walk_area(area: &Area, ctl: &Ctl) -> Walked {
    let mut out = Walked::default();
    let start = Instant::now();
    let root = area.root.as_path();
    let mut it = WalkDir::new(root).min_depth(1).max_depth(area.depth).follow_links(false).into_iter();
    while let Some(e) = it.next() {
        if ctl.cancelled() {
            break;
        }
        if area.limit.map(|l| start.elapsed() > l).unwrap_or(false) {
            out.partial = true;
            break;
        }
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().to_lowercase();
        let p = e.path();
        if e.file_type().is_file() {
            if p.extension().map(|x| VDISK_EXT.contains(&x.to_string_lossy().to_lowercase().as_str())).unwrap_or(false) {
                out.vdisks.push(p.to_path_buf());
            }
            continue;
        }
        if !e.file_type().is_dir() {
            continue;
        }
        if name.starts_with('$') || name == "steamapps" || (e.depth() == 1 && area.skip_top.contains(&name)) {
            it.skip_current_dir();
            continue;
        }
        if !area.projects {
            continue;
        }
        // Las carpetas ocultas no son proyectos, salvo la de los emuladores de Android.
        if name.starts_with('.') && name != ".android" && !name.ends_with(".avd") {
            it.skip_current_dir();
            continue;
        }
        let project = || p.parent().map(short).unwrap_or_default();
        if name == "target" && is_rust_target(p) {
            let (dirs, files) = rust_leftovers(p);
            let size = dirs.iter().map(|d| size_of(d)).sum::<u64>() + files.iter().map(|f| f.1).sum::<u64>();
            out.hogs.push(Hog {
                icon: "🔨",
                title: format!("Restos de compilación (Rust): {}", project()),
                path: p.to_path_buf(),
                size,
                detail: format!("Archivos intermedios que se crean solos al compilar. Los programas ya compilados se conservan.{}{}", age_text(dirs.iter().chain(files.iter().map(|f| &f.0)).filter_map(|x| days_since(x)).min()), cloud_note(p)),
                action: Action::CleanRust(p.to_path_buf()),
                button: "Limpiar",
                confirm: "Se borran los archivos intermedios y se conservan los .exe y .dll ya compilados. La próxima compilación tardará más.".into(),
                admin: false,
                blockers: vec!["cargo.exe".into(), "rustc.exe".into()],
            });
            it.skip_current_dir();
        } else if name == "node_modules" {
            if is_project_modules(p) {
                out.hogs.push(Hog {
                    icon: "📦",
                    title: format!("Dependencias de Node: {}", project()),
                    path: p.to_path_buf(),
                    size: size_of(p),
                    detail: format!("Paquetes descargados de un proyecto web.{}{}", age_text(p.parent().and_then(|x| days_since(&x.join("package.json")))), cloud_note(p)),
                    action: Action::Delete { root: p.parent().unwrap_or(p).to_path_buf(), items: vec![p.to_path_buf()] },
                    button: "Borrar",
                    confirm: "El proyecto no funcionará hasta que se vuelvan a instalar (npm install o similar), y para eso hace falta Internet.".into(),
                    admin: false,
                    blockers: vec!["node.exe".into(), "bun.exe".into()],
                });
            }
            it.skip_current_dir();
        }
    }
    out
}

/// Nombre de carpeta que un programa usa para cosas que puede volver a crear.
fn is_cache_name(n: &str) -> bool {
    let n = n.to_lowercase();
    // «Package Cache» guarda los instaladores que Windows necesita para reparar y desinstalar: no es prescindible.
    n != "package cache" && (n.ends_with("cache") || ["caches", "cachedata", "crashdumps", "crash dumps", "crashes", "dumps"].contains(&n.as_str()))
}

/// Cachés grandes de cualquier programa que Barrendero no conoce por su nombre.
/// No se sabe qué hay dentro, así que solo se enseñan, con lo que más ocupa, y decide el usuario.
fn loose_caches(roots: &[PathBuf], covered: &[PathBuf], ctl: &Ctl) -> Vec<Hog> {
    const MIN_CACHE: u64 = 300 * MB;
    let covered: Vec<String> = covered.iter().map(|c| key(c)).collect();
    let inside = |a: &str, b: &str| a == b || (a.starts_with(b) && a[b.len()..].starts_with('\\'));
    let mut v = Vec::new();
    for r in roots {
        let mut it = WalkDir::new(r).max_depth(4).follow_links(false).into_iter();
        while let Some(e) = it.next() {
            if ctl.cancelled() {
                return v;
            }
            let Ok(e) = e else { continue };
            if !e.file_type().is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if e.depth() == 1 && ["temp", "packages", "microsoft", "package cache"].contains(&name.as_str()) || name == "node_modules" {
                it.skip_current_dir();
                continue;
            }
            // La propia raíz solo cuenta si es una carpeta como «.cache».
            if !is_cache_name(&name) || is_reparse(e.path()) {
                continue;
            }
            it.skip_current_dir();
            let p = e.path();
            let k = key(p);
            if is_protected_root(p) || covered.iter().any(|c| inside(&k, c)) {
                continue;
            }
            // Lo que ya limpia la página «Limpieza» se descuenta.
            let mut parts: Vec<(u64, PathBuf)> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|c| c.path())
                .filter(|c| {
                    let ck = key(c);
                    !covered.iter().any(|x| inside(&ck, x) || inside(x, &ck))
                })
                .map(|c| (size_of(&c), c))
                .collect();
            let size = parts.iter().map(|x| x.0).sum::<u64>();
            if size < MIN_CACHE {
                continue;
            }
            parts.sort_by_key(|x| std::cmp::Reverse(x.0));
            let top: Vec<String> = parts
                .iter()
                .take(3)
                .map(|(s, c)| format!("{} ({})", c.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), fmt_size(*s)))
                .collect();
            v.push(Hog {
                icon: "📂",
                title: format!("Caché grande de otro programa: {}", short(p)),
                path: p.to_path_buf(),
                size,
                detail: format!("Lo que más ocupa: {}.{}", top.join(", "), age_text(parts.iter().filter_map(|x| days_since(&x.1)).min())),
                action: Action::Delete { root: p.to_path_buf(), items: parts.into_iter().map(|x| x.1).collect() },
                button: "Borrar",
                confirm: format!(
                    "Contiene: {}. Lo normal es que el programa lo vuelva a crear o a descargar, pero Barrendero no conoce este programa: algunos guardan ahí cosas descargadas (modelos de IA, contenido sin conexión…). Si no te suena, mira antes la carpeta con «Ver». Cierra el programa antes de borrar.",
                    top.join(", ")
                ),
                admin: false,
                blockers: Vec::new(),
            });
        }
    }
    v
}

/// Lo que sobra en una carpeta `target`: carpetas intermedias y archivos auxiliares sueltos.
fn rust_leftovers(target: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, u64)>) {
    // «deps» y «.fingerprint» solo existen en versiones antiguas de cargo; «.cargo-lock» está en todas.
    let is_profile = |d: &Path| d.join(".cargo-lock").is_file() || d.join(".fingerprint").is_dir() || d.join("deps").is_dir();
    let mut profiles = Vec::new();
    for d in subdirs(target) {
        if is_profile(&d) {
            profiles.push(d);
        } else {
            // target\<plataforma>\release
            profiles.extend(subdirs(&d).into_iter().filter(|s| is_profile(s)));
        }
    }
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for p in profiles {
        for n in ["deps", "build", "incremental", ".fingerprint"] {
            let d = p.join(n);
            if d.is_dir() && !is_reparse(&d) {
                dirs.push(d);
            }
        }
        for e in std::fs::read_dir(&p).into_iter().flatten().flatten() {
            let f = e.path();
            let ext = f.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["d", "pdb", "rlib", "rmeta"].contains(&ext.as_str()) {
                if let Ok(m) = e.metadata() {
                    if m.is_file() {
                        files.push((f, m.len()));
                    }
                }
            }
        }
    }
    (dirs, files)
}

/// Extensiones que el propio editor ha marcado como sustituidas por otra versión (archivo `.obsolete`).
fn old_extensions(profile: &Path) -> Vec<Hog> {
    let mut v = Vec::new();
    for (dir, name, exe) in [
        (".vscode", "Visual Studio Code", "Code.exe"),
        (".vscode-insiders", "VS Code Insiders", "Code - Insiders.exe"),
        (".cursor", "Cursor", "Cursor.exe"),
        (".windsurf", "Windsurf", "Windsurf.exe"),
    ] {
        let root = profile.join(dir).join("extensions");
        let items = obsolete_dirs(&root);
        if items.is_empty() {
            continue;
        }
        v.push(Hog {
            icon: "🔌",
            title: format!("Extensiones viejas de {}", name),
            size: items.iter().map(|p| size_of(p)).sum(),
            path: root.clone(),
            detail: format!("{} versiones antiguas que {} ya ha sustituido por otras más nuevas.", items.len(), name),
            action: Action::Delete { root, items },
            button: "Borrar",
            confirm: format!("Se borran solo las versiones que {} tiene marcadas como obsoletas. Las que usas ahora no se tocan.", name),
            admin: false,
            blockers: vec![exe.into()],
        });
    }
    v
}

fn obsolete_dirs(root: &Path) -> Vec<PathBuf> {
    let Ok(txt) = std::fs::read_to_string(root.join(".obsolete")) else { return Vec::new() };
    let Ok(map) = serde_json::from_str::<std::collections::HashMap<String, bool>>(&txt) else { return Vec::new() };
    let mut v: Vec<PathBuf> = map
        .into_iter()
        .filter(|(n, old)| *old && !n.is_empty() && !n.contains(['/', '\\', ':']) && !n.starts_with('.'))
        .map(|(n, _)| root.join(n))
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

fn current_sid() -> Option<String> {
    let out = run("whoami", &["/user", "/fo", "csv", "/nh"]).ok()?;
    let sid = out.trim().rsplit(',').next()?.trim().trim_matches('"').to_string();
    sid.starts_with("S-1-").then_some(sid)
}

/// Contenido de la papelera ($R…) cuyo índice ($I…) ya no existe: Windows no lo enseña ni lo borra al vaciarla.
fn orphans_in(bin: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(bin) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.strip_prefix("$R").map(|rest| !bin.join(format!("$I{}", rest)).exists()).unwrap_or(false)
        })
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

fn stuck_recycle() -> Vec<Hog> {
    let Some(sid) = current_sid() else { return Vec::new() };
    let mut v = Vec::new();
    for l in b'A'..=b'Z' {
        let bin = PathBuf::from(format!(r"{}:\$Recycle.Bin\{}", l as char, sid));
        let items = orphans_in(&bin);
        if items.is_empty() {
            continue;
        }
        // Enseñar qué hay dentro de lo más grande: por el nombre ($Rxxxx) no se sabe qué es.
        let mut sized: Vec<(u64, &PathBuf)> = items.iter().map(|p| (size_of(p), p)).collect();
        sized.sort_by_key(|x| std::cmp::Reverse(x.0));
        let inside: Vec<String> = sized
            .first()
            .and_then(|(_, p)| std::fs::read_dir(p).ok())
            .map(|rd| rd.flatten().take(3).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        let hint = if inside.is_empty() { String::new() } else { format!(" El mayor contiene: {}.", inside.join(", ")) };
        let (count, size) = (sized.len(), sized.iter().map(|x| x.0).sum());
        v.push(Hog {
            icon: "🗑",
            title: format!("Restos atascados en la papelera de {}:", l as char),
            size,
            path: bin.clone(),
            detail: format!("{} elementos borrados que Windows ya no enseña y que «Vaciar papelera» no quita.{}", count, hint),
            action: Action::Delete { root: bin, items },
            button: "Borrar",
            confirm: format!("Se borran para siempre {} elementos que ya estaban en la papelera.{}", count, hint),
            admin: false,
            blockers: Vec::new(),
        });
    }
    v
}

fn sandbox() -> Vec<Hog> {
    let p = program_data().join(r"Microsoft\Windows\Containers");
    if !windir().join(r"System32\WindowsSandbox.exe").is_file() || !p.is_dir() {
        return Vec::new();
    }
    vec![Hog {
        icon: "📦",
        title: "Windows Sandbox".into(),
        size: size_of(&p),
        path: p,
        detail: "Imagen de Windows que usa el «Espacio aislado». Si no lo utilizas, puedes desactivarlo.".into(),
        action: Action::DisableSandbox,
        button: "Desactivar",
        confirm: "Se desactiva Windows Sandbox. El espacio se libera al reiniciar. WSL y Docker no se tocan, y puedes volver a activarlo en «Características de Windows».".into(),
        admin: true,
        blockers: vec!["WindowsSandbox.exe".into(), "WindowsSandboxClient.exe".into()],
    }]
}

// ---------- Actuar ----------

/// Programas abiertos que impiden actuar sobre un hallazgo.
pub fn blocked_by(h: &Hog) -> Vec<String> {
    if h.blockers.is_empty() {
        return Vec::new();
    }
    let running = running_names();
    h.blockers.iter().filter(|b| running.contains(&b.to_lowercase())).cloned().collect()
}

pub fn apply(h: &Hog, ctl: &Ctl) -> Result<Done, String> {
    let open = blocked_by(h);
    if !open.is_empty() {
        return Err(format!("cierra antes {}", open.join(", ")));
    }
    if h.admin && !is_admin() {
        return Err("hace falta abrir Barrendero como administrador".into());
    }
    match &h.action {
        Action::CompactWsl { distro, vhd } => compact_wsl(distro, vhd, ctl),
        Action::CleanRust(t) => {
            // Se vuelve a comprobar aquí: la carpeta pudo cambiar desde la búsqueda.
            if !is_rust_target(t) {
                return Err("la carpeta ya no es de compilación de Rust".into());
            }
            let (dirs, files) = rust_leftovers(t);
            let mut items = dirs;
            items.extend(files.into_iter().map(|f| f.0));
            delete_inside(t, &items, ctl)
        }
        Action::Delete { root, items } => delete_inside(root, items, ctl),
        Action::DisableSandbox => {
            ctl.text("Desactivando Windows Sandbox…");
            let out = hidden("dism.exe")
                .args(["/online", "/disable-feature", "/featurename:Containers-DisposableClientVM", "/norestart"])
                .output()
                .map_err(|e| e.to_string())?;
            // 3010 = hecho, pero hay que reiniciar.
            match out.status.code() {
                Some(0) | Some(3010) => Ok(Done { freed: 0, msg: "Windows Sandbox desactivado. Reinicia para recuperar el espacio.".into() }),
                _ => Err(decode_oem(&out.stdout).trim().to_string()),
            }
        }
        Action::Info => Err("esto se gestiona desde su propio programa".into()),
    }
}

/// Borra elementos comprobando antes que están estrictamente dentro de `root`.
fn delete_inside(root: &Path, items: &[PathBuf], ctl: &Ctl) -> Result<Done, String> {
    let (mut freed, mut fail, mut last) = (0u64, 0usize, String::new());
    let n = items.len().max(1) as f32;
    for (i, p) in items.iter().enumerate() {
        if ctl.cancelled() {
            break;
        }
        let inside = p != root && p.starts_with(root) && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
        if !inside || is_protected_root(p) {
            fail += 1;
            last = format!("ruta no permitida: {}", p.display());
            continue;
        }
        ctl.set(format!("Borrando {}", p.display()), i as f32 / n);
        let before = size_of(p);
        // Un enlace a otra carpeta se quita como enlace, sin tocar a dónde apunta.
        let r = match std::fs::symlink_metadata(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => Err(e),
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
            Ok(_) => crate::cleaner::delete_file(p, false),
        };
        if let Err(e) = r {
            fail += 1;
            last = e.to_string();
        }
        freed += before.saturating_sub(if p.exists() { size_of(p) } else { 0 });
    }
    if fail > 0 && freed == 0 {
        return Err(format!("{}{}", last, if is_admin() { "" } else { ". Prueba abriendo Barrendero como administrador" }));
    }
    Ok(Done {
        freed,
        msg: if fail > 0 {
            format!("Liberados {}, pero {} elementos no se pudieron borrar ({}).", fmt_size(freed), fail, last)
        } else {
            format!("Liberados {}.", fmt_size(freed))
        },
    })
}

fn wsl(args: &[&str]) -> Result<String, String> {
    let out = hidden("wsl.exe").env("WSL_UTF8", "1").args(args).output().map_err(|e| format!("no se pudo ejecutar WSL: {}", e))?;
    // Las versiones antiguas de WSL no hacen caso a WSL_UTF8 y contestan en UTF-16.
    let text = format!("{}{}", decode_oem(&out.stdout), decode_oem(&out.stderr)).replace('\0', "");
    if out.status.success() {
        Ok(text)
    } else {
        Err(text.trim().to_string())
    }
}

pub fn compact_wsl(distro: &str, vhd: &Path, ctl: &Ctl) -> Result<Done, String> {
    let before = allocated(vhd);
    // Linux avisa de qué bloques están libres; sin esto se recupera menos. Si falla, se compacta igual.
    ctl.set(format!("Preparando {}…", distro), 0.1);
    let _ = wsl(&["-d", distro, "-u", "root", "--", "fstrim", "/"]);
    ctl.set(format!("Cerrando {}…", distro), 0.3);
    wsl(&["--terminate", distro])?;
    ctl.set(format!("Compactando el disco de {}… (puede tardar unos minutos)", distro), 0.4);
    wsl(&["--manage", distro, "--compact"]).map_err(|e| format!("WSL no pudo compactarlo ({}). Si tu WSL es antiguo, actualízalo con «wsl --update».", e))?;
    let after = allocated(vhd);
    let freed = before.saturating_sub(after);
    Ok(Done {
        freed,
        msg: if freed < MB {
            format!("El disco de {} ya estaba compacto: no había hueco que recuperar.", distro)
        } else {
            format!("Disco de {}: de {} a {} ({} liberados).", distro, fmt_size(before), fmt_size(after), fmt_size(freed))
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(n: &str) -> Self {
            let p = std::env::temp_dir().join(format!("barrendero_prueba_{}_{}", n, std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        fn file(&self, rel: &str, len: usize) -> PathBuf {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, vec![1u8; len]).unwrap();
            p
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn projects_in(root: &Path) -> Vec<Hog> {
        walk_area(&Area { root: root.to_path_buf(), depth: 7, skip_top: Vec::new(), projects: true, limit: None }, &Ctl::default()).hogs
    }

    /// Un ordenador cualquiera: programas que Barrendero no conoce, otro disco y carpetas del sistema.
    #[test]
    fn otro_ordenador() {
        let t = Tmp::new("otro_pc");
        let grande = |rel: &str, mb: u64| {
            let p = t.file(rel, 1);
            // Archivo grande sin escribirlo: solo se reserva el tamaño.
            fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(mb * MB).unwrap();
            p
        };
        grande("Roaming/ProgramaRaro/cache/blobs/a.bin", 400);
        grande("Roaming/ProgramaRaro/cache/shaders/b.bin", 900);
        grande("Local/Empresa/Editor/MediaCache/c.bin", 350);
        grande("Local/Otro/datos/partida.bin", 800);
        grande("Local/Pequeno/cache/d.bin", 10);
        grande("ProgramData/Package Cache/setup.msi", 700);
        let roots = [t.0.join("Roaming"), t.0.join("Local"), t.0.join("ProgramData")];
        let covered = [t.0.join("Roaming").join("ProgramaRaro").join("cache").join("shaders")];
        let mut v: Vec<(String, u64)> = loose_caches(&roots, &covered, &Ctl::default())
            .into_iter()
            .map(|h| (h.path.strip_prefix(&t.0).unwrap().display().to_string(), h.size / MB))
            .collect();
        v.sort();
        assert_eq!(v, [(r"Local\Empresa\Editor\MediaCache".to_string(), 350), (r"Roaming\ProgramaRaro\cache".to_string(), 400)]);

        // Otro disco: encuentra discos virtuales y proyectos, y no entra en las carpetas del sistema ni en los juegos.
        grande("D/Maquinas/linux.vhdx", 200);
        grande("D/Windows/no.vhdx", 200);
        grande("D/Juegos/steamapps/no.vhdx", 200);
        t.file("D/dev/web/package.json", 2);
        t.file("D/dev/web/yarn.lock", 2);
        t.file("D/dev/web/node_modules/a.js", 2);
        let w = walk_area(
            &Area { root: t.0.join("D"), depth: 6, skip_top: vec!["windows".into()], projects: true, limit: Some(DRIVE_TIME) },
            &Ctl::default(),
        );
        assert_eq!(w.vdisks, [t.0.join("D").join("Maquinas").join("linux.vhdx")]);
        assert_eq!(w.hogs.len(), 1);
        assert!(!w.partial);
        // Un disco que no da tiempo a mirar se avisa como parcial en vez de quedarse colgado.
        let lento = Area { root: t.0.join("D"), depth: 6, skip_top: Vec::new(), projects: true, limit: Some(Duration::ZERO) };
        assert!(walk_area(&lento, &Ctl::default()).partial);
    }

    #[test]
    fn dueno_del_disco_virtual() {
        let up = user_profile();
        assert_eq!(vdisk_owner(&up.join(r"VirtualBox VMs\docker\a.vdi")), "VirtualBox");
        assert_eq!(vdisk_owner(&up.join(r"VirtualBox VMs\linux\a.vdi")), "VirtualBox");
        assert_eq!(vdisk_owner(&up.join(r"cosas\a.vdi")), "otro programa");
    }

    #[test]
    fn rust_conserva_los_programas() {
        let t = Tmp::new("rust");
        t.file("app/target/CACHEDIR.TAG", 1);
        t.file("app/target/.rustc_info.json", 1);
        let exe = t.file("app/target/release/app.exe", 100);
        let dll = t.file("app/target/x86_64-pc-windows-gnu/release/app.dll", 100);
        let deps = t.file("app/target/release/deps/libx.rlib", 5000);
        let deps2 = t.file("app/target/x86_64-pc-windows-gnu/release/deps/y.rlib", 5000);
        let pdb = t.file("app/target/release/app.pdb", 300);
        // Estructura nueva de cargo: sin «deps», todo dentro de «build».
        t.file("app/target/debug/.cargo-lock", 0);
        let exe2 = t.file("app/target/debug/app.exe", 100);
        let nuevo = t.file("app/target/debug/build/app/0a1b/out/app.o", 2000);
        let v = projects_in(&t.0);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].size, 12300);
        let Action::CleanRust(target) = &v[0].action else { panic!() };
        let (mut items, files) = rust_leftovers(target);
        items.extend(files.into_iter().map(|f| f.0));
        let d = delete_inside(target, &items, &Ctl::default()).unwrap();
        assert_eq!(d.freed, 12300);
        assert!(exe.is_file() && dll.is_file() && exe2.is_file() && !nuevo.exists());
        assert!(!deps.exists() && !deps2.exists() && !pdb.exists());
    }

    #[test]
    fn carpetas_parecidas_no_se_tocan() {
        let t = Tmp::new("parecidas");
        // Una carpeta «target» cualquiera, sin las marcas de Rust.
        t.file("fotos/target/release/deps/foto.jpg", 10);
        // node_modules de un programa ya empaquetado y otro sin archivo de bloqueo.
        t.file("juego/resources/app/package.json", 2);
        t.file("juego/resources/app/package-lock.json", 2);
        t.file("juego/resources/app/node_modules/a/i.js", 10);
        t.file("suelto/package.json", 2);
        t.file("suelto/node_modules/a/i.js", 10);
        assert!(projects_in(&t.0).is_empty());
        t.file("suelto/package-lock.json", 2);
        assert_eq!(projects_in(&t.0).len(), 1);
    }

    #[test]
    fn borrar_no_sale_de_su_carpeta() {
        let t = Tmp::new("limites");
        let fuera = t.file("fuera/importante.txt", 10);
        let root = t.0.join("dentro");
        let ok = t.file("dentro/x/basura.bin", 10);
        assert!(delete_inside(&root, &[t.0.join("fuera")], &Ctl::default()).is_err());
        assert!(delete_inside(&root, &[root.join("..").join("fuera")], &Ctl::default()).is_err());
        assert!(delete_inside(&root, &[root.clone()], &Ctl::default()).is_err());
        // Un enlace dentro de lo que se borra no arrastra su destino.
        let link = root.join("x").join("enlace");
        run("cmd", &["/c", "mklink", "/J", &link.to_string_lossy(), &t.0.join("fuera").to_string_lossy()]).unwrap();
        delete_inside(&root, &[root.join("x")], &Ctl::default()).unwrap();
        assert!(!ok.exists());
        assert!(fuera.is_file());
    }

    #[test]
    fn papelera_y_extensiones() {
        let t = Tmp::new("papelera");
        t.file("bin/$RAAAAAA.txt", 5);
        t.file("bin/$IAAAAAA.txt", 5);
        t.file("bin/$RBBBBBB/dentro.bin", 5);
        t.file("bin/desktop.ini", 5);
        assert_eq!(orphans_in(&t.0.join("bin")), vec![t.0.join("bin").join("$RBBBBBB")]);

        t.file(".vscode/extensions/a.b-1.0.0/x.js", 5);
        t.file(".vscode/extensions/a.b-2.0.0/x.js", 5);
        t.file("secreto/x", 5);
        fs::write(
            t.0.join(".vscode/extensions/.obsolete"),
            r#"{"a.b-1.0.0":true,"a.b-2.0.0":false,"no.existe-1":true,"../../secreto":true}"#,
        )
        .unwrap();
        let v = old_extensions(&t.0);
        assert_eq!(v.len(), 1);
        let Action::Delete { items, .. } = &v[0].action else { panic!() };
        assert_eq!(items, &vec![t.0.join(r".vscode").join("extensions").join("a.b-1.0.0")]);
    }

    #[test]
    fn busqueda_real_solo_lectura() {
        let t = std::time::Instant::now();
        let v = scan(&Ctl::default());
        println!("Devoradores: {} en {:.1} s; discos a medias: {:?}", v.hogs.len(), t.elapsed().as_secs_f32(), v.partial);
        for h in &v.hogs {
            println!("  {:>10}  {}  [{}]  {}", fmt_size(h.size), h.title, h.button, h.path.display());
        }
    }

    /// Compacta de verdad una distribución de prueba: BARRENDERO_WSL_PRUEBA=<nombre>.
    #[test]
    #[ignore]
    fn compactar_distro_de_prueba() {
        let name = std::env::var("BARRENDERO_WSL_PRUEBA").expect("falta BARRENDERO_WSL_PRUEBA");
        assert!(name.starts_with("barrendero-prueba"), "solo distribuciones de prueba");
        let (_, vhd) = wsl_distros().into_iter().find(|d| d.0 == name).expect("no existe");
        let d = compact_wsl(&name, &vhd, &Ctl::default()).unwrap();
        println!("{}", d.msg);
        assert!(d.freed > 100 * MB);
    }
}
