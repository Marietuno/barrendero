// Espacio "oculto" de Windows: hibernación, archivo de paginación, puntos de restauración y Windows.old.
use std::path::{Path, PathBuf};

use serde::Deserialize;
use winreg::enums::*;
use winreg::RegKey;

use crate::util::*;

#[derive(Clone, Default)]
pub struct HiddenSpace {
    pub hiberfil: u64,
    pub hibernate_on: bool,
    pub hiber_reduced: bool,
    pub pagefile: u64,
    pub swapfile: u64,
    pub shadow_used: Option<u64>,
    pub shadow_max: Option<u64>,
    pub shadow_err: Option<String>,
    pub old_windows: Vec<(PathBuf, u64)>,
}

fn file_size(p: &str) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn dir_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum()
}

#[derive(Deserialize)]
struct Shadow {
    #[serde(rename = "Used", default)]
    used: u64,
    #[serde(rename = "Max", default)]
    max: u64,
}

pub fn scan() -> HiddenSpace {
    let mut h = HiddenSpace {
        hiberfil: file_size(&format!(r"{}\hiberfil.sys", system_drive())),
        pagefile: file_size(&format!(r"{}\pagefile.sys", system_drive())),
        swapfile: file_size(&format!(r"{}\swapfile.sys", system_drive())),
        ..Default::default()
    };
    if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Control\Power") {
        h.hibernate_on = k.get_value::<u32, _>("HibernateEnabled").unwrap_or(0) == 1;
        h.hiber_reduced = k.get_value::<u32, _>("HiberFileType").unwrap_or(2) == 1;
    }
    match powershell_json::<Vec<Shadow>>(
        "$r = Get-CimInstance Win32_ShadowStorage | ForEach-Object { [pscustomobject]@{ Used=[uint64]$_.UsedSpace; Max=[uint64]$_.MaxSpace } }; \
         ConvertTo-Json -InputObject @($r) -Compress",
    ) {
        Ok(v) => {
            h.shadow_used = Some(v.iter().map(|s| s.used).sum());
            h.shadow_max = Some(v.iter().map(|s| s.max).sum());
        }
        Err(e) => h.shadow_err = Some(if is_admin() { e } else { "necesita administrador".into() }),
    }
    for d in ["Windows.old", "$Windows.~BT", "$Windows.~WS"] {
        let p = PathBuf::from(format!(r"{}\{}", system_drive(), d));
        if p.is_dir() {
            let s = dir_size(&p);
            h.old_windows.push((p, s));
        }
    }
    h
}

fn need_admin() -> Result<(), String> {
    if is_admin() {
        Ok(())
    } else {
        Err("Hace falta abrir Barrendero como administrador".into())
    }
}

/// mode: "off", "reduced" o "full".
pub fn set_hibernation(mode: &str) -> Result<(), String> {
    need_admin()?;
    match mode {
        "off" => run("powercfg", &["/hibernate", "off"]).map(|_| ()),
        "reduced" => {
            run("powercfg", &["/hibernate", "on"])?;
            run("powercfg", &["/hibernate", "/type", "reduced"]).map(|_| ())
        }
        _ => {
            run("powercfg", &["/hibernate", "on"])?;
            run("powercfg", &["/hibernate", "/type", "full"]).map(|_| ())
        }
    }
}

/// Limita el espacio que pueden usar los puntos de restauración en C: (porcentaje del disco).
pub fn limit_restore_space(percent: u32) -> Result<(), String> {
    need_admin()?;
    run(
        "vssadmin",
        &["resize", "shadowstorage", &format!("/for={}", system_drive()), &format!("/on={}", system_drive()), &format!("/maxsize={}%", percent)],
    )
    .map(|_| ())
}
