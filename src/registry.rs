// Limpiador del registro: busca referencias a archivos/programas que ya no existen.
// Antes de reparar siempre se exporta una copia .reg que se puede restaurar.
use std::collections::BTreeSet;
use std::path::PathBuf;

use winreg::enums::*;
use winreg::types::FromRegValue;
use winreg::RegKey;

use crate::jobs::Ctl;
use crate::util::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum RegCat {
    SharedDll,
    MuiCache,
    Compat,
    AppPaths,
    Uninstall,
    Startup,
    Applications,
    FileExt,
    Fonts,
    InstallerFolders,
    HelpFiles,
}

impl RegCat {
    pub const ALL: [RegCat; 11] = [
        RegCat::SharedDll,
        RegCat::MuiCache,
        RegCat::Compat,
        RegCat::AppPaths,
        RegCat::Uninstall,
        RegCat::Startup,
        RegCat::Applications,
        RegCat::FileExt,
        RegCat::Fonts,
        RegCat::InstallerFolders,
        RegCat::HelpFiles,
    ];
    pub fn key(self) -> &'static str {
        match self {
            RegCat::SharedDll => "shareddll",
            RegCat::MuiCache => "muicache",
            RegCat::Compat => "compat",
            RegCat::AppPaths => "apppaths",
            RegCat::Uninstall => "uninstall",
            RegCat::Startup => "startup",
            RegCat::Applications => "applications",
            RegCat::FileExt => "fileext",
            RegCat::Fonts => "fonts",
            RegCat::InstallerFolders => "installer",
            RegCat::HelpFiles => "help",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            RegCat::SharedDll => "DLL compartidas que faltan",
            RegCat::MuiCache => "Caché MUI de programas",
            RegCat::Compat => "Asistente de compatibilidad",
            RegCat::AppPaths => "Rutas de aplicaciones",
            RegCat::Uninstall => "Desinstaladores que no existen",
            RegCat::Startup => "Inicio con programas borrados",
            RegCat::Applications => "Aplicaciones registradas",
            RegCat::FileExt => "Extensiones de archivo sin uso",
            RegCat::Fonts => "Fuentes",
            RegCat::InstallerFolders => "Carpetas del instalador",
            RegCat::HelpFiles => "Archivos de ayuda",
        }
    }
    pub fn desc(self) -> &'static str {
        match self {
            RegCat::SharedDll => "Contadores de DLL compartidas cuyo archivo ya no existe.",
            RegCat::MuiCache => "Nombres guardados de programas que ya no están en el disco.",
            RegCat::Compat => "Ajustes de compatibilidad de programas que ya no existen.",
            RegCat::AppPaths => "Accesos por nombre (Ejecutar) a programas borrados.",
            RegCat::Uninstall => "Entradas de 'Agregar o quitar programas' cuyo desinstalador y carpeta ya no existen.",
            RegCat::Startup => "Entradas de inicio automático que apuntan a programas borrados.",
            RegCat::Applications => "Programas registrados para 'Abrir con' que ya no existen.",
            RegCat::FileExt => "Extensiones que apuntan a un tipo de archivo inexistente.",
            RegCat::Fonts => "Fuentes registradas cuyo archivo ya no existe.",
            RegCat::InstallerFolders => "Carpetas recordadas por Windows Installer que ya no existen.",
            RegCat::HelpFiles => "Archivos de ayuda registrados que ya no existen.",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hive {
    Hkcu,
    Hklm,
}

impl Hive {
    pub fn short(self) -> &'static str {
        match self {
            Hive::Hkcu => "HKCU",
            Hive::Hklm => "HKLM",
        }
    }
    fn root(self) -> RegKey {
        match self {
            Hive::Hkcu => RegKey::predef(HKEY_CURRENT_USER),
            Hive::Hklm => RegKey::predef(HKEY_LOCAL_MACHINE),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RegIssue {
    pub cat: RegCat,
    pub hive: Hive,
    pub key: String,
    /// None = se borra la clave entera; Some = solo ese valor.
    pub value: Option<String>,
    pub detail: String,
    pub selected: bool,
}

impl RegIssue {
    pub fn location(&self) -> String {
        match &self.value {
            Some(v) => format!("{}\\{}  →  {}", self.hive.short(), self.key, if v.is_empty() { "(predeterminado)" } else { v }),
            None => format!("{}\\{}", self.hive.short(), self.key),
        }
    }
}

fn open(h: Hive, path: &str) -> Option<RegKey> {
    h.root().open_subkey_with_flags(path, KEY_READ).ok()
}

fn sval(k: &RegKey, name: &str) -> Option<String> {
    k.get_value::<String, _>(name).ok()
}

const WOW: [&str; 2] = ["SOFTWARE", "SOFTWARE\\WOW6432Node"];

pub fn scan(cats: &[RegCat], ctl: &Ctl) -> Vec<RegIssue> {
    let mut out = Vec::new();
    let n = cats.len().max(1);
    for (i, &c) in cats.iter().enumerate() {
        if ctl.cancelled() {
            break;
        }
        ctl.set(format!("Buscando: {}", c.name()), i as f32 / n as f32);
        let mut push = |hive: Hive, key: String, value: Option<String>, detail: String| {
            // Las entradas de programas se dejan sin marcar para revisarlas una a una.
            out.push(RegIssue { cat: c, hive, key, value, detail, selected: c != RegCat::Uninstall });
        };
        match c {
            RegCat::SharedDll => {
                for sw in WOW {
                    let kp = format!("{}\\Microsoft\\Windows\\CurrentVersion\\SharedDLLs", sw);
                    if let Some(k) = open(Hive::Hklm, &kp) {
                        for (name, _) in k.enum_values().flatten() {
                            if path_missing(&name) {
                                push(Hive::Hklm, kp.clone(), Some(name.clone()), format!("No existe: {}", name));
                            }
                        }
                    }
                }
            }
            RegCat::MuiCache => {
                let kp = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
                if let Some(k) = open(Hive::Hkcu, kp) {
                    for (name, _) in k.enum_values().flatten() {
                        if name.starts_with('@') {
                            continue;
                        }
                        let path = name
                            .strip_suffix(".FriendlyAppName")
                            .or_else(|| name.strip_suffix(".ApplicationCompany"))
                            .unwrap_or(&name);
                        if path_missing(path) {
                            push(Hive::Hkcu, kp.into(), Some(name.clone()), format!("No existe: {}", path));
                        }
                    }
                }
            }
            RegCat::Compat => {
                let store = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store";
                let layers = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";
                for (h, kp) in [(Hive::Hkcu, store), (Hive::Hkcu, layers), (Hive::Hklm, layers)] {
                    if let Some(k) = open(h, kp) {
                        for (name, _) in k.enum_values().flatten() {
                            if path_missing(&name) {
                                push(h, kp.into(), Some(name.clone()), format!("No existe: {}", name));
                            }
                        }
                    }
                }
            }
            RegCat::AppPaths => {
                for (h, sw) in [(Hive::Hkcu, "Software"), (Hive::Hklm, WOW[0]), (Hive::Hklm, WOW[1])] {
                    let base = format!("{}\\Microsoft\\Windows\\CurrentVersion\\App Paths", sw);
                    if let Some(k) = open(h, &base) {
                        for sub in k.enum_keys().flatten() {
                            let Ok(sk) = k.open_subkey(&sub) else { continue };
                            if let Some(exe) = sval(&sk, "").and_then(|v| command_exe(&v)) {
                                if path_missing(&exe) {
                                    push(h, format!("{}\\{}", base, sub), None, format!("{} → no existe: {}", sub, exe));
                                }
                            }
                        }
                    }
                }
            }
            RegCat::Uninstall => {
                for (h, sw) in [(Hive::Hkcu, "Software"), (Hive::Hklm, WOW[0]), (Hive::Hklm, WOW[1])] {
                    let base = format!("{}\\Microsoft\\Windows\\CurrentVersion\\Uninstall", sw);
                    if let Some(k) = open(h, &base) {
                        for sub in k.enum_keys().flatten() {
                            let Ok(sk) = k.open_subkey(&sub) else { continue };
                            let Some(un) = sval(&sk, "UninstallString") else { continue };
                            let loc = sval(&sk, "InstallLocation").unwrap_or_default();
                            let icon = sval(&sk, "DisplayIcon").unwrap_or_default();
                            if !uninstall_entry_orphan(&un, &loc, &icon) {
                                continue;
                            }
                            let exe = command_exe(&un).unwrap_or_default();
                            let name = sval(&sk, "DisplayName").unwrap_or_else(|| sub.clone());
                            push(h, format!("{}\\{}", base, sub), None, format!("{} → desinstalador no encontrado: {}", name, exe));
                        }
                    }
                }
            }
            RegCat::Startup => {
                for (h, sw) in [(Hive::Hkcu, "Software"), (Hive::Hklm, WOW[0]), (Hive::Hklm, WOW[1])] {
                    for run in ["Run", "RunOnce"] {
                        let kp = format!("{}\\Microsoft\\Windows\\CurrentVersion\\{}", sw, run);
                        if let Some(k) = open(h, &kp) {
                            for (name, val) in k.enum_values().flatten() {
                                let Ok(cmd) = String::from_reg_value(&val) else { continue };
                                if let Some(exe) = command_exe(&cmd) {
                                    if path_missing(&exe) {
                                        push(h, kp.clone(), Some(name.clone()), format!("{} → no existe: {}", name, exe));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            RegCat::Applications => {
                for (h, base) in [(Hive::Hkcu, r"Software\Classes\Applications"), (Hive::Hklm, r"SOFTWARE\Classes\Applications")] {
                    if let Some(k) = open(h, base) {
                        for sub in k.enum_keys().flatten() {
                            let Ok(sk) = k.open_subkey(format!("{}\\shell\\open\\command", sub)) else { continue };
                            if let Some(exe) = sval(&sk, "").and_then(|v| command_exe(&v)) {
                                if path_missing(&exe) {
                                    push(h, format!("{}\\{}", base, sub), None, format!("{} → no existe: {}", sub, exe));
                                }
                            }
                        }
                    }
                }
            }
            RegCat::FileExt => {
                let base = r"Software\Classes";
                if let Some(k) = open(Hive::Hkcu, base) {
                    for sub in k.enum_keys().flatten() {
                        if !sub.starts_with('.') {
                            continue;
                        }
                        let Ok(sk) = k.open_subkey(&sub) else { continue };
                        let Some(progid) = sval(&sk, "") else { continue };
                        if progid.trim().is_empty() {
                            continue;
                        }
                        let nsub = sk.enum_keys().count();
                        let nval = sk.enum_values().count();
                        if nsub > 0 || nval > 1 {
                            continue; // tiene más información: no tocar
                        }
                        let exists = open(Hive::Hkcu, &format!(r"Software\Classes\{}", progid)).is_some()
                            || open(Hive::Hklm, &format!(r"SOFTWARE\Classes\{}", progid)).is_some();
                        if !exists {
                            push(Hive::Hkcu, format!("{}\\{}", base, sub), None, format!("{} → tipo inexistente: {}", sub, progid));
                        }
                    }
                }
            }
            RegCat::Fonts => {
                let fonts_dir = windir().join("Fonts");
                let user_fonts = local_appdata().join(r"Microsoft\Windows\Fonts");
                let kp = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
                for h in [Hive::Hklm, Hive::Hkcu] {
                    if let Some(k) = open(h, kp) {
                        for (name, val) in k.enum_values().flatten() {
                            let Ok(file) = String::from_reg_value(&val) else { continue };
                            let file = file.trim().to_string();
                            if file.is_empty() {
                                continue;
                            }
                            let missing = if looks_abs(&file) {
                                path_missing(&file)
                            } else {
                                path_missing(&fonts_dir.join(&file).to_string_lossy())
                                    && path_missing(&user_fonts.join(&file).to_string_lossy())
                            };
                            if missing {
                                push(h, kp.into(), Some(name.clone()), format!("{} → no existe: {}", name, file));
                            }
                        }
                    }
                }
            }
            RegCat::InstallerFolders => {
                let kp = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders";
                if let Some(k) = open(Hive::Hklm, kp) {
                    for (name, _) in k.enum_values().flatten() {
                        if path_missing(&name) {
                            push(Hive::Hklm, kp.into(), Some(name.clone()), format!("No existe: {}", name));
                        }
                    }
                }
            }
            RegCat::HelpFiles => {
                for kp in [r"SOFTWARE\Microsoft\Windows\HTML Help", r"SOFTWARE\Microsoft\Windows\Help"] {
                    if let Some(k) = open(Hive::Hklm, kp) {
                        for (name, val) in k.enum_values().flatten() {
                            let Ok(dir) = String::from_reg_value(&val) else { continue };
                            let full = PathBuf::from(expand_env(dir.trim())).join(&name);
                            if path_missing(&full.to_string_lossy()) {
                                push(Hive::Hklm, kp.into(), Some(name.clone()), format!("No existe: {}", full.display()));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

// ---------------- Copias de seguridad ----------------

pub fn backup_dir() -> PathBuf {
    let d = data_dir().join("Copias del registro");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Exporta las claves indicadas a un único archivo .reg. Devuelve su ruta.
fn export_backup(keys: &BTreeSet<(String, String)>) -> Result<PathBuf, String> {
    let tmp = std::env::temp_dir().join(format!("limpiador_reg_{}.reg", std::process::id()));
    let mut combined = String::from("Windows Registry Editor Version 5.00\r\n");
    let mut any = false;
    for (hive, key) in keys {
        let full = format!("{}\\{}", hive, key);
        let _ = std::fs::remove_file(&tmp);
        if run("reg", &["export", &full, &tmp.to_string_lossy(), "/y"]).is_err() {
            continue;
        }
        let Ok(bytes) = std::fs::read(&tmp) else { continue };
        let u16s: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let text = String::from_utf16_lossy(&u16s);
        let text = text.trim_start_matches('\u{feff}');
        let body = text.split_once('\n').map(|(_, rest)| rest).unwrap_or("");
        combined.push_str(body);
        if !combined.ends_with("\r\n") {
            combined.push_str("\r\n");
        }
        any = true;
    }
    let _ = std::fs::remove_file(&tmp);
    if !any {
        return Err("No se pudo exportar ninguna clave del registro".into());
    }
    let path = backup_dir().join(format!("copia_{}.reg", now_file_str()));
    let mut out: Vec<u8> = vec![0xFF, 0xFE];
    for c in combined.encode_utf16() {
        out.extend_from_slice(&c.to_le_bytes());
    }
    std::fs::write(&path, out).map_err(|e| e.to_string())?;
    Ok(path)
}

pub struct FixResult {
    pub fixed: usize,
    pub failed: usize,
    pub backup: Option<PathBuf>,
    pub backup_error: Option<String>,
}

pub fn fix(issues: &[RegIssue], ctl: &Ctl) -> FixResult {
    ctl.set("Creando copia de seguridad del registro…", 0.0);
    let keys: BTreeSet<(String, String)> = issues.iter().map(|i| (i.hive.short().to_string(), i.key.clone())).collect();
    let (backup, backup_error) = match export_backup(&keys) {
        Ok(p) => (Some(p), None),
        Err(e) => (None, Some(e)),
    };
    if backup.is_none() {
        // Sin copia no se toca nada.
        return FixResult { fixed: 0, failed: issues.len(), backup, backup_error };
    }
    let (mut fixed, mut failed) = (0, 0);
    let n = issues.len().max(1);
    for (i, is) in issues.iter().enumerate() {
        ctl.set(format!("Reparando {}/{}", i + 1, n), i as f32 / n as f32);
        let ok = match &is.value {
            Some(v) => is
                .hive
                .root()
                .open_subkey_with_flags(&is.key, KEY_SET_VALUE)
                .and_then(|k| k.delete_value(v))
                .is_ok(),
            None => match is.key.rsplit_once('\\') {
                Some((parent, leaf)) => is
                    .hive
                    .root()
                    .open_subkey_with_flags(parent, KEY_ALL_ACCESS)
                    .and_then(|k| k.delete_subkey_all(leaf))
                    .is_ok(),
                None => false,
            },
        };
        if ok {
            fixed += 1;
        } else {
            failed += 1;
        }
    }
    FixResult { fixed, failed, backup, backup_error }
}

pub fn list_backups() -> Vec<(PathBuf, String, u64)> {
    let mut v: Vec<(PathBuf, String, u64)> = std::fs::read_dir(backup_dir())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().map(|x| x.eq_ignore_ascii_case("reg")).unwrap_or(false))
                .map(|e| {
                    let m = e.metadata().ok();
                    let date = m.as_ref().and_then(|m| m.modified().ok()).map(fmt_time).unwrap_or_default();
                    (e.path(), date, m.map(|m| m.len()).unwrap_or(0))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v
}

pub fn restore_backup(p: &std::path::Path) -> Result<(), String> {
    run("reg", &["import", &p.to_string_lossy()]).map(|_| ())
}
