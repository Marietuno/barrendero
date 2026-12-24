// Programas de inicio (registro y carpeta Inicio), tareas programadas y servicios.
// Activar/desactivar usa el mismo sistema que el Administrador de tareas (StartupApproved).
use std::path::PathBuf;

use serde::Deserialize;
use winreg::enums::*;
use winreg::types::FromRegValue;
use winreg::{RegKey, RegValue};

use crate::util::*;

#[derive(Clone, Debug)]
pub enum Source {
    Reg { hkcu: bool, key: String, approved: String },
    Folder { path: PathBuf, hkcu: bool },
}

#[derive(Clone, Debug)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    pub location: String,
    pub enabled: bool,
    pub missing: bool,
    pub source: Source,
}

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn root(hkcu: bool) -> RegKey {
    RegKey::predef(if hkcu { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE })
}

fn approved_enabled(hkcu: bool, approved: &str, name: &str) -> bool {
    root(hkcu)
        .open_subkey(approved)
        .and_then(|k| k.get_raw_value(name))
        .map(|v| v.bytes.first().map(|b| b & 1 == 0).unwrap_or(true))
        .unwrap_or(true)
}

pub fn list() -> Vec<StartupEntry> {
    let mut v = Vec::new();
    let regs = [
        (true, r"Software\Microsoft\Windows\CurrentVersion\Run", format!(r"{}\Run", APPROVED), "Registro (usuario)"),
        (false, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", format!(r"{}\Run", APPROVED), "Registro (todos los usuarios)"),
        (false, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", format!(r"{}\Run32", APPROVED), "Registro 32 bits (todos)"),
    ];
    for (hkcu, key, approved, loc) in regs {
        if let Ok(k) = root(hkcu).open_subkey_with_flags(key, KEY_READ) {
            for (name, val) in k.enum_values().flatten() {
                let cmd = String::from_reg_value(&val).unwrap_or_default();
                let missing = command_exe(&cmd).map(|e| path_missing(&e)).unwrap_or(false);
                v.push(StartupEntry {
                    enabled: approved_enabled(hkcu, &approved, &name),
                    name,
                    command: cmd,
                    location: loc.into(),
                    missing,
                    source: Source::Reg { hkcu, key: key.into(), approved: approved.clone() },
                });
            }
        }
    }
    let folders = [
        (true, appdata().join(r"Microsoft\Windows\Start Menu\Programs\Startup"), "Carpeta Inicio (usuario)"),
        (false, program_data().join(r"Microsoft\Windows\Start Menu\Programs\StartUp"), "Carpeta Inicio (todos)"),
    ];
    for (hkcu, dir, loc) in folders {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                v.push(StartupEntry {
                    enabled: approved_enabled(hkcu, &format!(r"{}\StartupFolder", APPROVED), &name),
                    name,
                    command: e.path().display().to_string(),
                    location: loc.into(),
                    missing: false,
                    source: Source::Folder { path: e.path(), hkcu },
                });
            }
        }
    }
    v
}

fn filetime_now() -> [u8; 8] {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    ((secs + 11_644_473_600) * 10_000_000).to_le_bytes()
}

pub fn set_enabled(e: &StartupEntry, enabled: bool) -> Result<(), String> {
    let (hkcu, approved) = match &e.source {
        Source::Reg { hkcu, approved, .. } => (*hkcu, approved.clone()),
        Source::Folder { hkcu, .. } => (*hkcu, format!(r"{}\StartupFolder", APPROVED)),
    };
    let (k, _) = root(hkcu).create_subkey(&approved).map_err(|e| perm_msg(e, hkcu))?;
    let mut bytes = vec![if enabled { 2u8 } else { 3u8 }, 0, 0, 0];
    if enabled {
        bytes.extend_from_slice(&[0u8; 8]);
    } else {
        bytes.extend_from_slice(&filetime_now());
    }
    k.set_raw_value(&e.name, &RegValue { bytes, vtype: REG_BINARY }).map_err(|err| perm_msg(err, hkcu))
}

pub fn delete(e: &StartupEntry) -> Result<(), String> {
    match &e.source {
        Source::Reg { hkcu, key, approved } => {
            root(*hkcu)
                .open_subkey_with_flags(key, KEY_SET_VALUE)
                .and_then(|k| k.delete_value(&e.name))
                .map_err(|err| perm_msg(err, *hkcu))?;
            if let Ok(k) = root(*hkcu).open_subkey_with_flags(approved, KEY_SET_VALUE) {
                let _ = k.delete_value(&e.name);
            }
        }
        Source::Folder { path, hkcu } => {
            trash::delete(path).map_err(|err| err.to_string())?;
            if let Ok(k) = root(*hkcu).open_subkey_with_flags(format!(r"{}\StartupFolder", APPROVED), KEY_SET_VALUE) {
                let _ = k.delete_value(&e.name);
            }
        }
    }
    Ok(())
}

fn perm_msg(e: std::io::Error, hkcu: bool) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied && !hkcu {
        "Hace falta abrir Barrendero como administrador".into()
    } else {
        e.to_string()
    }
}

// ---------------- Tareas programadas ----------------

#[derive(Deserialize, Clone, Debug)]
pub struct TaskEntry {
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Path", default)]
    pub path: String,
    #[serde(rename = "State", default)]
    pub state: String,
    #[serde(rename = "Exec", default)]
    pub exec: String,
}

impl TaskEntry {
    pub fn enabled(&self) -> bool {
        !self.state.eq_ignore_ascii_case("Disabled")
    }
    pub fn state_es(&self) -> &'static str {
        match self.state.as_str() {
            "Ready" => "Lista",
            "Running" => "En ejecución",
            "Disabled" => "Desactivada",
            "Queued" => "En cola",
            _ => "Desconocido",
        }
    }
}

pub fn list_tasks() -> Result<Vec<TaskEntry>, String> {
    powershell_json(
        "$r = Get-ScheduledTask | Where-Object { $_.TaskPath -notlike '\\Microsoft\\*' } | ForEach-Object { \
         [pscustomobject]@{ Name=[string]$_.TaskName; Path=[string]$_.TaskPath; State=[string]$_.State; \
         Exec=((@($_.Actions) | ForEach-Object { (([string]$_.Execute) + ' ' + ([string]$_.Arguments)).Trim() }) -join ' | ') } }; \
         ConvertTo-Json -InputObject @($r) -Compress",
    )
}

pub fn set_task_enabled(t: &TaskEntry, enabled: bool) -> Result<(), String> {
    let verb = if enabled { "Enable-ScheduledTask" } else { "Disable-ScheduledTask" };
    powershell(&format!("{} -TaskPath {} -TaskName {} | Out-Null", verb, ps_quote(&t.path), ps_quote(&t.name))).map(|_| ())
}

pub fn delete_task(t: &TaskEntry) -> Result<(), String> {
    powershell(&format!(
        "Unregister-ScheduledTask -TaskPath {} -TaskName {} -Confirm:$false",
        ps_quote(&t.path),
        ps_quote(&t.name)
    ))
    .map(|_| ())
}

// ---------------- Servicios ----------------

#[derive(Deserialize, Clone, Debug)]
pub struct ServiceEntry {
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Display", default)]
    pub display: String,
    #[serde(rename = "State", default)]
    pub state: String,
    #[serde(rename = "Start", default)]
    pub start: String,
    #[serde(rename = "Path", default)]
    pub path: String,
}

impl ServiceEntry {
    pub fn running(&self) -> bool {
        self.state.eq_ignore_ascii_case("Running")
    }
    pub fn start_es(&self) -> &'static str {
        match self.start.as_str() {
            "Auto" => "Automático",
            "Manual" => "Manual",
            "Disabled" => "Deshabilitado",
            "Boot" | "System" => "Sistema",
            _ => "?",
        }
    }
}

/// Servicios de terceros (no de Windows).
pub fn list_services() -> Result<Vec<ServiceEntry>, String> {
    powershell_json(
        "$r = Get-CimInstance Win32_Service | Where-Object { $_.PathName -and $_.PathName -notmatch '\\\\Windows\\\\(System32|SysWOW64|servicing|WinSxS|Microsoft\\.NET)\\\\' \
         -and $_.PathName -notmatch 'Windows Defender' } | Sort-Object DisplayName | ForEach-Object { \
         [pscustomobject]@{ Name=[string]$_.Name; Display=[string]$_.DisplayName; State=[string]$_.State; Start=[string]$_.StartMode; Path=[string]$_.PathName } }; \
         ConvertTo-Json -InputObject @($r) -Compress",
    )
}

pub fn set_service_start(s: &ServiceEntry, mode: &str) -> Result<(), String> {
    powershell(&format!("Set-Service -Name {} -StartupType {}", ps_quote(&s.name), mode)).map(|_| ())
}

pub fn service_run(s: &ServiceEntry, start: bool) -> Result<(), String> {
    let verb = if start { "Start-Service" } else { "Stop-Service -Force" };
    powershell(&format!("{} -Name {}", verb, ps_quote(&s.name))).map(|_| ())
}
