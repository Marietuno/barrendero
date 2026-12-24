// Información y acciones del sistema: unidades, memoria, papelera, DNS, puntos de restauración...
use serde::Deserialize;
use winreg::enums::*;
use winreg::RegKey;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SET_QUOTA};
use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO};

use crate::util::*;

#[derive(Clone)]
pub struct Drive {
    pub root: String,
    pub label: String,
    pub fs: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

impl Drive {
    pub fn title(&self) -> String {
        let label = if self.label.is_empty() {
            if self.removable { "Extraíble".to_string() } else { "Disco local".to_string() }
        } else {
            self.label.clone()
        };
        format!("{} ({})", label, self.root.trim_end_matches('\\'))
    }
}

pub fn drives() -> Vec<Drive> {
    let mut v = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w = wide(&root);
        let t = unsafe { GetDriveTypeW(w.as_ptr()) };
        if t != 3 && t != 2 {
            continue; // solo discos fijos y extraíbles
        }
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) };
        if ok == 0 || total == 0 {
            continue;
        }
        let mut name = [0u16; 261];
        let mut fsname = [0u16; 261];
        let (mut serial, mut maxlen, mut flags) = (0u32, 0u32, 0u32);
        unsafe {
            GetVolumeInformationW(
                w.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
                &mut serial,
                &mut maxlen,
                &mut flags,
                fsname.as_mut_ptr(),
                fsname.len() as u32,
            );
        }
        let s = |b: &[u16]| {
            let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
            String::from_utf16_lossy(&b[..n])
        };
        v.push(Drive { root, label: s(&name), fs: s(&fsname), total, free: avail, removable: t == 2 });
    }
    v
}

pub struct Mem {
    pub total: u64,
    pub avail: u64,
    pub load: u32,
}

pub fn memory() -> Mem {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        Mem { total: m.ullTotalPhys, avail: m.ullAvailPhys, load: m.dwMemoryLoad }
    }
}

pub fn uptime() -> String {
    let secs = unsafe { GetTickCount64() } / 1000;
    let (d, h, m) = (secs / 86400, (secs % 86400) / 3600, (secs % 3600) / 60);
    if d > 0 {
        format!("{} d {} h {} min", d, h, m)
    } else {
        format!("{} h {} min", h, m)
    }
}

fn hklm(path: &str) -> Option<RegKey> {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ).ok()
}

pub fn os_name() -> String {
    let Some(k) = hklm(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") else {
        return "Windows".into();
    };
    let mut name: String = k.get_value("ProductName").unwrap_or_else(|_| "Windows".into());
    let build: String = k.get_value("CurrentBuild").unwrap_or_default();
    let disp: String = k.get_value("DisplayVersion").unwrap_or_default();
    let ubr: u32 = k.get_value("UBR").unwrap_or(0);
    if build.parse::<u32>().unwrap_or(0) >= 22000 {
        name = name.replace("Windows 10", "Windows 11");
    }
    format!("{} {} (compilación {}.{})", name, disp, build, ubr)
}

pub fn cpu_name() -> String {
    let n: String = hklm(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|k| k.get_value("ProcessorNameString").ok())
        .unwrap_or_else(|| "Procesador desconocido".into());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    format!("{} ({} hilos)", n.trim(), threads)
}

pub fn gpu_names() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if let Some(k) = hklm(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}") {
        for sub in k.enum_keys().flatten() {
            if let Ok(sk) = k.open_subkey(&sub) {
                if let Ok(d) = sk.get_value::<String, _>("DriverDesc") {
                    if !d.contains("Basic Display") && !d.contains("Basic Render") && !v.contains(&d) {
                        v.push(d);
                    }
                }
            }
        }
    }
    v
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// Recorta la memoria de trabajo de todos los procesos posibles. Devuelve (procesos, bytes liberados).
pub fn free_ram() -> (usize, u64) {
    let before = memory().avail;
    let mut count = 0;
    for (pid, _) in running_processes() {
        if pid == 0 {
            continue;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, 0, pid);
            if !h.is_null() {
                if K32EmptyWorkingSet(h) != 0 {
                    count += 1;
                }
                CloseHandle(h);
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(600));
    let after = memory().avail;
    (count, after.saturating_sub(before))
}

/// (tamaño, elementos) de la papelera de todas las unidades.
pub fn recycle_bin_info() -> (u64, u64) {
    unsafe {
        let mut info: SHQUERYRBINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        if SHQueryRecycleBinW(std::ptr::null(), &mut info) == 0 {
            (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64)
        } else {
            (0, 0)
        }
    }
}

pub fn empty_recycle_bin() -> bool {
    const SHERB_ALL: u32 = 0x1 | 0x2 | 0x4; // sin confirmación, sin progreso, sin sonido
    let r = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_ALL) };
    r == 0 || recycle_bin_info().1 == 0
}

pub fn clear_clipboard() -> bool {
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let ok = EmptyClipboard() != 0;
        CloseClipboard();
        ok
    }
}

pub fn flush_dns() -> Result<(), String> {
    run("ipconfig", &["/flushdns"]).map(|_| ())
}

// ---------- Puntos de restauración ----------

#[derive(Deserialize, Clone)]
pub struct RestorePoint {
    #[serde(rename = "Seq")]
    pub seq: u32,
    #[serde(rename = "Desc")]
    pub desc: String,
    #[serde(rename = "Date")]
    pub date: String,
    #[serde(rename = "Type")]
    pub kind: i32,
}

impl RestorePoint {
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            0 => "Instalación de programa",
            1 => "Desinstalación de programa",
            10 => "Instalación de controlador",
            12 => "Cambio de configuración",
            13 => "Operación cancelada",
            _ => "Sistema",
        }
    }
}

pub fn restore_points() -> Result<Vec<RestorePoint>, String> {
    powershell_json(
        "$r = Get-ComputerRestorePoint | ForEach-Object { [pscustomobject]@{ Seq=[int]$_.SequenceNumber; \
         Desc=[string]$_.Description; Date=$_.ConvertToDateTime($_.CreationTime).ToString('dd/MM/yyyy HH:mm'); \
         Type=[int]$_.RestorePointType } }; ConvertTo-Json -InputObject @($r) -Compress",
    )
}

pub fn create_restore_point(desc: &str) -> Result<(), String> {
    powershell(&format!(
        "Checkpoint-Computer -Description {} -RestorePointType 'MODIFY_SETTINGS'",
        ps_quote(desc)
    ))
    .map(|_| ())
}

pub fn delete_restore_point(seq: u32) -> Result<(), String> {
    unsafe {
        let lib = LoadLibraryW(wide("srclient.dll").as_ptr());
        if lib.is_null() {
            return Err("No se pudo cargar srclient.dll".into());
        }
        let Some(f) = GetProcAddress(lib, b"SRRemoveRestorePoint\0".as_ptr()) else {
            return Err("No se encontró SRRemoveRestorePoint".into());
        };
        let f: unsafe extern "system" fn(u32) -> u32 = std::mem::transmute(f);
        match f(seq) {
            0 => Ok(()),
            e => Err(format!("Windows devolvió el error {}", e)),
        }
    }
}
