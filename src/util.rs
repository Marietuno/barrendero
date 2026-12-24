// Utilidades generales: formatos, rutas, comandos, procesos y shell de Windows.
use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn wide<S: AsRef<OsStr>>(s: S) -> Vec<u16> {
    s.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

// ---------- Formatos ----------

pub fn fmt_size(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if b < 1024 {
        return format!("{} B", b);
    }
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if v >= 100.0 { format!("{:.0}", v) } else { format!("{:.1}", v) };
    format!("{} {}", s.replace('.', ","), UNITS[i])
}

pub fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn now_str() -> String {
    chrono::Local::now().format("%d/%m/%Y %H:%M").to_string()
}

pub fn now_file_str() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

pub fn fmt_time(t: std::time::SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Local> = t.into();
    dt.format("%d/%m/%Y %H:%M").to_string()
}

// ---------- Rutas conocidas ----------

pub fn env_path(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

pub fn local_appdata() -> PathBuf {
    env_path("LOCALAPPDATA")
}

pub fn appdata() -> PathBuf {
    env_path("APPDATA")
}

pub fn user_profile() -> PathBuf {
    env_path("USERPROFILE")
}

pub fn program_data() -> PathBuf {
    let p = env_path("ProgramData");
    if p.as_os_str().is_empty() {
        PathBuf::from(r"C:\ProgramData")
    } else {
        p
    }
}

pub fn windir() -> PathBuf {
    let p = env_path("SystemRoot");
    if p.as_os_str().is_empty() {
        PathBuf::from(r"C:\Windows")
    } else {
        p
    }
}

/// Unidad donde está instalado Windows, sin barra final («C:» casi siempre, pero no en todos los equipos).
pub fn system_drive() -> String {
    windir().to_string_lossy().chars().take(2).collect()
}

/// Carpeta personal según Windows: puede estar movida a otro disco o dentro de OneDrive.
/// `reg` es su nombre en el registro («Desktop», «Personal» para Documentos…) y `default`, su nombre normal.
pub fn known_folder(reg: &str, default: &str) -> PathBuf {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .and_then(|k| k.get_value::<String, _>(reg))
        .map(|s| PathBuf::from(expand_env(&s)))
        .ok()
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| user_profile().join(default))
}

/// Carpeta donde el programa guarda su configuración, copias del registro, etc.
pub fn data_dir() -> PathBuf {
    let d = appdata().join("Barrendero");
    // Antes se llamaba «Limpiador»: se traslada su configuración y sus copias la primera vez.
    let old = appdata().join("Limpiador");
    if !d.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &d);
    }
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn subdirs(p: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                v.push(e.path());
            }
        }
    }
    v
}

/// Carpetas que nunca deben limpiarse enteras (protección contra errores en carpetas personalizadas).
pub fn is_protected_root(p: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_ascii_lowercase();
    let s = norm(p);
    if s.len() <= 3 {
        return true;
    }
    let prot = [
        windir(),
        user_profile(),
        env_path("ProgramFiles"),
        env_path("ProgramFiles(x86)"),
        program_data(),
        appdata(),
        local_appdata(),
        PathBuf::from(format!(r"{}\Users", system_drive())),
        known_folder("Desktop", "Desktop"),
        known_folder("Personal", "Documents"),
        known_folder("My Pictures", "Pictures"),
        user_profile().join("Documents"),
        user_profile().join("Desktop"),
        user_profile().join("Pictures"),
    ];
    prot.iter().any(|x| !x.as_os_str().is_empty() && norm(x) == s)
        || s.ends_with("\\system32")
        || s.ends_with("\\syswow64")
}

/// Expande variables %VAR% de una cadena.
pub fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var_os(name) {
                    Some(v) if !name.is_empty() => out.push_str(&v.to_string_lossy()),
                    _ => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn looks_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

pub fn replace_ci(s: &str, from: &str, to: &str) -> String {
    let l = s.to_ascii_lowercase();
    match l.find(&from.to_ascii_lowercase()) {
        Some(i) => format!("{}{}{}", &s[..i], to, &s[i + from.len()..]),
        None => s.to_string(),
    }
}

fn exists_loose(s: &str) -> bool {
    match std::fs::metadata(s) {
        Ok(_) => true,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// true solo si estamos seguros de que la ruta absoluta no existe.
/// Si la unidad no está conectada o hay dudas (32/64 bits), devuelve false.
pub fn path_missing(p: &str) -> bool {
    let s = expand_env(p.trim().trim_matches('"'));
    if !looks_abs(&s) {
        return false;
    }
    let s = replace_ci(&s, "\\sysnative\\", "\\System32\\");
    if !Path::new(&s[..3]).exists() {
        return false;
    }
    if exists_loose(&s) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.contains("\\program files (x86)\\") {
        if exists_loose(&replace_ci(&s, "\\program files (x86)\\", "\\Program Files\\")) {
            return false;
        }
    } else if lower.contains("\\program files\\")
        && exists_loose(&replace_ci(&s, "\\program files\\", "\\Program Files (x86)\\"))
    {
        return false;
    }
    if lower.contains("\\system32\\") && exists_loose(&replace_ci(&s, "\\system32\\", "\\SysWOW64\\")) {
        return false;
    }
    true
}

/// ¿Está de verdad desinstalado un programa? Solo si su desinstalador, su icono y su carpeta faltan.
/// Los instaladores en "Package Cache" (Visual C++, .NET…) pueden faltar aunque el programa siga instalado.
pub fn uninstall_entry_orphan(uninstall: &str, location: &str, icon: &str) -> bool {
    let Some(exe) = command_exe(uninstall) else { return false };
    if exe.to_ascii_lowercase().contains("\\package cache\\") || !path_missing(&exe) {
        return false;
    }
    if !location.trim().is_empty() && !path_missing(location) {
        return false;
    }
    if let Some(ic) = command_exe(icon) {
        if !path_missing(&ic) {
            return false;
        }
    }
    true
}

/// Extrae la ruta del ejecutable de una línea de comandos. None si no se puede saber con seguridad.
pub fn command_exe(cmd: &str) -> Option<String> {
    const EXTS: [&str; 12] = [
        ".exe", ".dll", ".bat", ".cmd", ".com", ".lnk", ".ps1", ".vbs", ".msc", ".cpl", ".scr", ".ocx",
    ];
    let s = expand_env(cmd.trim());
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let path = if let Some(rest) = s.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let l = s.to_ascii_lowercase();
        let mut best: Option<usize> = None;
        for ext in EXTS {
            let mut from = 0;
            while let Some(pos) = l[from..].find(ext) {
                let e = from + pos + ext.len();
                let next = l[e..].chars().next();
                if next.map_or(true, |c| c == ' ' || c == ',' || c == '/' || c == '"') {
                    best = Some(best.map_or(e, |b| b.min(e)));
                    break;
                }
                from = e;
            }
        }
        match best {
            Some(e) => s[..e].to_string(),
            None => {
                if s.contains(' ') {
                    return None;
                }
                s.to_string()
            }
        }
    };
    let path = path.trim().to_string();
    if !looks_abs(&path) {
        return None;
    }
    let name = Path::new(&path).file_name()?.to_string_lossy().to_ascii_lowercase();
    const LAUNCHERS: [&str; 11] = [
        "rundll32.exe", "msiexec.exe", "cmd.exe", "wscript.exe", "cscript.exe", "powershell.exe",
        "explorer.exe", "regsvr32.exe", "mshta.exe", "conhost.exe", "pwsh.exe",
    ];
    if LAUNCHERS.contains(&name.as_str()) {
        return None;
    }
    Some(path)
}

// ---------- Comandos ----------

pub fn hidden(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null());
    c
}

pub fn decode_oem(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 {
            return String::from_utf8_lossy(bytes).into_owned();
        }
        let mut buf = vec![0u16; n as usize];
        MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, buf.as_mut_ptr(), n);
        String::from_utf16_lossy(&buf)
    }
}

/// Ejecuta un programa sin ventana y devuelve su salida.
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = hidden(program)
        .args(args)
        .output()
        .map_err(|e| format!("No se pudo ejecutar {}: {}", program, e))?;
    let so = decode_oem(&out.stdout);
    let se = decode_oem(&out.stderr);
    if out.status.success() {
        Ok(so)
    } else if se.trim().is_empty() {
        Err(so.trim().to_string())
    } else {
        Err(se.trim().to_string())
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if ch.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Comillas simples para PowerShell.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Ejecuta un script de PowerShell (sin ventana) y devuelve su salida en UTF-8.
pub fn powershell(script: &str) -> Result<String, String> {
    let full = format!(
        "$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[System.Text.Encoding]::UTF8; \
         $ErrorActionPreference='Stop'; try {{ {} }} catch {{ Write-Output ('__ERROR__' + $_.Exception.Message); exit 1 }}",
        script
    );
    let utf16: Vec<u8> = full.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let out = hidden("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &base64(&utf16)])
        .output()
        .map_err(|e| format!("No se pudo ejecutar PowerShell: {}", e))?;
    let so = String::from_utf8_lossy(&out.stdout).to_string();
    if let Some(i) = so.find("__ERROR__") {
        return Err(so[i + 9..].trim().to_string());
    }
    if out.status.success() {
        Ok(so)
    } else {
        let se = String::from_utf8_lossy(&out.stderr).to_string();
        Err(if se.trim().is_empty() { so } else { se })
    }
}

/// Ejecuta PowerShell y parsea su salida JSON.
pub fn powershell_json<T: serde::de::DeserializeOwned>(script: &str) -> Result<T, String> {
    let out = powershell(script)?;
    let t = out.trim().trim_start_matches('\u{feff}');
    let t = if t.is_empty() { "[]" } else { t };
    serde_json::from_str(t).map_err(|e| format!("Respuesta inesperada de PowerShell: {}", e))
}

// ---------- Administrador y shell ----------

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn shell_execute(verb: &str, file: &str, params: &str) -> bool {
    let v = wide(verb);
    let f = wide(file);
    let p = wide(params);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            v.as_ptr(),
            f.as_ptr(),
            if params.is_empty() { std::ptr::null() } else { p.as_ptr() },
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    (r as isize) > 32
}

/// Vuelve a abrir este programa como administrador.
pub fn relaunch_as_admin(args: &str) -> bool {
    match std::env::current_exe() {
        Ok(exe) => shell_execute("runas", &exe.to_string_lossy(), args),
        Err(_) => false,
    }
}

/// Abre una consola de administrador que ejecuta el comando y se queda abierta.
pub fn admin_console(cmd: &str) -> bool {
    shell_execute("runas", "cmd.exe", &format!("/k {}", cmd))
}

pub fn open_path(p: &Path) {
    shell_execute("open", &p.to_string_lossy(), "");
}

/// Abre el Explorador con el archivo seleccionado (o la carpeta si es una carpeta).
pub fn show_in_explorer(p: &Path) {
    if p.is_dir() {
        open_path(p);
    } else {
        let _ = Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
    }
}

/// Reinicia el Explorador sin esperar a que termine (esperar a "start explorer" colgaba la ventana).
pub fn restart_explorer() {
    let _ = run("taskkill", &["/F", "/IM", "explorer.exe"]);
    std::thread::sleep(Duration::from_millis(600));
    let _ = Command::new(windir().join("explorer.exe"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// ---------- Procesos ----------

/// Lista (pid, nombre en minúsculas) de los procesos en ejecución.
pub fn running_processes() -> Vec<(u32, String)> {
    let mut v = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase()));
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    v
}

pub fn running_names() -> HashSet<String> {
    running_processes().into_iter().map(|(_, n)| n).collect()
}

/// Cierra programas: primero amablemente y, si siguen abiertos, a la fuerza.
pub fn close_programs(names: &[String]) {
    for n in names {
        let _ = run("taskkill", &["/IM", n]);
    }
    std::thread::sleep(Duration::from_millis(2500));
    let running = running_names();
    for n in names {
        if running.contains(&n.to_lowercase()) {
            let _ = run("taskkill", &["/F", "/T", "/IM", n]);
        }
    }
    std::thread::sleep(Duration::from_millis(800));
}
