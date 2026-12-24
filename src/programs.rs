// Programas instalados: lista, desinstalación y borrado de entradas huérfanas.
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

use serde::Deserialize;
use winreg::enums::*;
use winreg::RegKey;

use crate::util::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Win32 { hkcu: bool, key: String },
    Store { full_name: String },
}

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub publisher: String,
    pub version: String,
    pub size: u64,
    pub date: String,
    pub date_sort: String,
    pub uninstall: String,
    pub location: String,
    pub orphan: bool,
    /// La carpeta de instalación existe (se calcula una vez, no en cada fotograma).
    pub has_location: bool,
    pub kind: Kind,
}

impl Program {
    pub fn is_store(&self) -> bool {
        matches!(self.kind, Kind::Store { .. })
    }
}

pub fn list_win32() -> Vec<Program> {
    let mut v: Vec<Program> = Vec::new();
    let sources = [
        (true, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
        (false, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (false, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hkcu, base) in sources {
        let root = RegKey::predef(if hkcu { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE });
        let Ok(k) = root.open_subkey_with_flags(base, KEY_READ) else { continue };
        for sub in k.enum_keys().flatten() {
            let Ok(sk) = k.open_subkey(&sub) else { continue };
            let get = |n: &str| sk.get_value::<String, _>(n).unwrap_or_default();
            let name = get("DisplayName");
            if name.trim().is_empty() {
                continue;
            }
            let sys: u32 = sk.get_value("SystemComponent").unwrap_or(0);
            if sys == 1 || !get("ParentKeyName").is_empty() {
                continue;
            }
            let rel = get("ReleaseType");
            if rel == "Update" || rel == "Hotfix" || rel == "Security Update" {
                continue;
            }
            let uninstall = get("UninstallString");
            if uninstall.trim().is_empty() {
                continue;
            }
            let version = get("DisplayVersion");
            if v.iter().any(|p| p.name == name && p.version == version) {
                continue;
            }
            let size_kb: u32 = sk.get_value("EstimatedSize").unwrap_or(0);
            let raw_date = get("InstallDate");
            let date = if raw_date.len() == 8 && raw_date.chars().all(|c| c.is_ascii_digit()) {
                format!("{}/{}/{}", &raw_date[6..8], &raw_date[4..6], &raw_date[0..4])
            } else {
                String::new()
            };
            let location = get("InstallLocation");
            let orphan = uninstall_entry_orphan(&uninstall, &location, &get("DisplayIcon"));
            v.push(Program {
                name: name.trim().to_string(),
                publisher: get("Publisher").trim().to_string(),
                version,
                size: size_kb as u64 * 1024,
                date,
                date_sort: raw_date,
                uninstall,
                has_location: !location.trim().is_empty() && std::path::Path::new(location.trim()).is_dir(),
                location,
                orphan,
                kind: Kind::Win32 { hkcu, key: format!("{}\\{}", base, sub) },
            });
        }
    }
    v
}

#[derive(Deserialize)]
struct StoreApp {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Full", default)]
    full: String,
    #[serde(rename = "Publisher", default)]
    publisher: String,
    #[serde(rename = "Version", default)]
    version: String,
}

pub fn list_store() -> Result<Vec<Program>, String> {
    let apps: Vec<StoreApp> = powershell_json(
        "$r = Get-AppxPackage -PackageTypeFilter Main | Where-Object { -not $_.IsFramework -and -not $_.NonRemovable -and $_.SignatureKind -eq 'Store' } | \
         ForEach-Object { [pscustomobject]@{ Name=[string]$_.Name; Full=[string]$_.PackageFullName; \
         Publisher=([string]$_.Publisher -replace '^CN=([^,]+).*$','$1'); Version=[string]$_.Version } }; \
         ConvertTo-Json -InputObject @($r) -Compress",
    )?;
    Ok(apps
        .into_iter()
        .map(|a| Program {
            name: a.name,
            publisher: a.publisher,
            version: a.version,
            size: 0,
            date: String::new(),
            date_sort: String::new(),
            uninstall: String::new(),
            location: String::new(),
            has_location: false,
            orphan: false,
            kind: Kind::Store { full_name: a.full },
        })
        .collect())
}

/// Lanza el desinstalador (no espera a que termine).
pub fn uninstall(p: &Program) -> Result<(), String> {
    match &p.kind {
        Kind::Win32 { .. } => {
            std::process::Command::new("cmd.exe")
                .raw_arg(format!("/S /C \"{}\"", p.uninstall))
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        Kind::Store { full_name } => {
            powershell(&format!("Remove-AppxPackage -Package {}", ps_quote(full_name))).map(|_| ())
        }
    }
}

/// Borra la entrada de la lista de programas (para entradas huérfanas).
pub fn remove_entry(p: &Program) -> Result<(), String> {
    let Kind::Win32 { hkcu, key } = &p.kind else {
        return Err("Solo para programas de escritorio".into());
    };
    let root = RegKey::predef(if *hkcu { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE });
    let (parent, leaf) = key.rsplit_once('\\').ok_or("Clave no válida")?;
    root.open_subkey_with_flags(parent, KEY_ALL_ACCESS)
        .and_then(|k| k.delete_subkey_all(leaf))
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                "Hace falta abrir Barrendero como administrador".to_string()
            } else {
                e.to_string()
            }
        })
}

/// Guarda la lista de programas en un archivo de texto en el Escritorio.
pub fn export(list: &[Program]) -> Result<PathBuf, String> {
    let mut s = String::from("Nombre\tEditor\tVersión\tTamaño\tFecha\r\n");
    for p in list {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\r\n",
            p.name,
            p.publisher,
            p.version,
            if p.size > 0 { fmt_size(p.size) } else { String::new() },
            p.date
        ));
    }
    let path = known_folder("Desktop", "Desktop").join(format!("Programas instalados {}.txt", now_file_str()));
    std::fs::write(&path, s).map_err(|e| e.to_string())?;
    Ok(path)
}
