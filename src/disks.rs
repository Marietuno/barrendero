// Discos físicos, particiones y salud (SMART), con las acciones de particiones de Windows.
use serde::Deserialize;

use crate::util::*;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Partition {
    #[serde(rename = "Number")]
    pub number: u32,
    #[serde(rename = "Letter")]
    pub letter: String,
    #[serde(rename = "Offset")]
    pub offset: u64,
    #[serde(rename = "Size")]
    pub size: u64,
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(rename = "IsBoot")]
    pub is_boot: bool,
    #[serde(rename = "IsSystem")]
    pub is_system: bool,
    #[serde(rename = "IsHidden")]
    pub is_hidden: bool,
    #[serde(rename = "Label")]
    pub label: String,
    #[serde(rename = "Fs")]
    pub fs: String,
    #[serde(rename = "Free")]
    pub free: u64,
}

impl Partition {
    pub fn letter_char(&self) -> Option<char> {
        self.letter.chars().find(|c| c.is_ascii_alphabetic()).map(|c| c.to_ascii_uppercase())
    }
    /// Partición de Windows, de arranque o de sistema: no se puede borrar ni formatear.
    pub fn protected(&self) -> bool {
        let win = windir().to_string_lossy().chars().next().unwrap_or('C').to_ascii_uppercase();
        self.is_boot
            || self.is_system
            || self.letter_char() == Some(win)
            || matches!(self.kind.as_str(), "System" | "Reserved" | "Recovery")
    }
    pub fn kind_es(&self) -> String {
        match self.kind.as_str() {
            "Basic" | "IFS" | "Primary" => "Datos".into(),
            "System" => "Sistema EFI".into(),
            "Reserved" => "Reservada (MSR)".into(),
            "Recovery" => "Recuperación".into(),
            "Logical" => "Lógica".into(),
            "Extended" => "Extendida".into(),
            other => other.into(),
        }
    }
    pub fn title(&self) -> String {
        let l = self.letter_char().map(|c| format!("{}:", c)).unwrap_or_default();
        let name = if !self.label.is_empty() { self.label.clone() } else { self.kind_es() };
        format!("{} {}", l, name).trim().to_string()
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Disk {
    #[serde(rename = "Number")]
    pub number: u32,
    #[serde(rename = "Model")]
    pub model: String,
    #[serde(rename = "Serial")]
    pub serial: String,
    #[serde(rename = "Size")]
    pub size: u64,
    #[serde(rename = "Sector")]
    pub sector: u32,
    #[serde(rename = "Style")]
    pub style: String,
    #[serde(rename = "Bus")]
    pub bus: String,
    #[serde(rename = "Media")]
    pub media: String,
    #[serde(rename = "Health")]
    pub health: String,
    #[serde(rename = "Op")]
    pub op_status: String,
    #[serde(rename = "IsBoot")]
    pub is_boot: bool,
    #[serde(rename = "IsSystem")]
    pub is_system: bool,
    #[serde(rename = "IsOffline")]
    pub is_offline: bool,
    #[serde(rename = "IsReadOnly")]
    pub is_read_only: bool,
    #[serde(rename = "FreeExtent")]
    pub free_extent: u64,
    #[serde(rename = "Temp")]
    pub temp: Option<u32>,
    #[serde(rename = "TempMax")]
    pub temp_max: Option<u32>,
    #[serde(rename = "Wear")]
    pub wear: Option<u32>,
    #[serde(rename = "ReadErr")]
    pub read_err: Option<u64>,
    #[serde(rename = "WriteErr")]
    pub write_err: Option<u64>,
    #[serde(rename = "Hours")]
    pub hours: Option<u64>,
    #[serde(rename = "Starts")]
    pub starts: Option<u64>,
    #[serde(rename = "Parts")]
    pub parts: Vec<Partition>,
}

impl Disk {
    pub fn title(&self) -> String {
        format!("Disco {} · {}", self.number, self.model.trim())
    }
    pub fn media_es(&self) -> &'static str {
        match self.media.as_str() {
            "SSD" => "SSD",
            "HDD" => "Disco duro (HDD)",
            "SCM" => "Memoria persistente",
            _ => {
                if self.bus == "USB" {
                    "USB"
                } else {
                    "Desconocido"
                }
            }
        }
    }
    pub fn health_es(&self) -> &'static str {
        match self.health.as_str() {
            "Healthy" => "Bueno",
            "Warning" => "Aviso",
            "Unhealthy" => "Malo",
            _ => "Desconocido",
        }
    }
    /// Disco donde está Windows: no se puede usar como destino ni clonar en caliente.
    pub fn is_windows_disk(&self) -> bool {
        self.is_boot || self.is_system || self.parts.iter().any(|p| p.protected() && p.letter_char().is_some())
    }
    pub fn letters(&self) -> Vec<char> {
        self.parts.iter().filter_map(|p| p.letter_char()).collect()
    }
}

pub fn list() -> Result<Vec<Disk>, String> {
    powershell_json(
        r#"$pds = @(Get-PhysicalDisk -ErrorAction SilentlyContinue)
$r = Get-Disk | Sort-Object Number | ForEach-Object {
  $disk = $_
  $pd = $pds | Where-Object { $_.DeviceId -eq [string]$disk.Number } | Select-Object -First 1
  $rc = $null
  if ($pd) { try { $rc = $pd | Get-StorageReliabilityCounter -ErrorAction Stop } catch {} }
  $parts = @(Get-Partition -DiskNumber $disk.Number -ErrorAction SilentlyContinue | ForEach-Object {
    $v = $null; try { $v = $_ | Get-Volume -ErrorAction Stop } catch {}
    [pscustomobject]@{ Number=[int]$_.PartitionNumber; Letter=([string]$_.DriveLetter).Trim([char]0);
      Offset=[uint64]$_.Offset; Size=[uint64]$_.Size; Type=[string]$_.Type; IsBoot=[bool]$_.IsBoot;
      IsSystem=[bool]$_.IsSystem; IsHidden=[bool]$_.IsHidden; Label=[string]$v.FileSystemLabel;
      Fs=[string]$v.FileSystem; Free=[uint64]$v.SizeRemaining } })
  [pscustomobject]@{ Number=[int]$disk.Number; Model=[string]$disk.FriendlyName; Serial=([string]$disk.SerialNumber).Trim();
    Size=[uint64]$disk.Size; Sector=[int]$disk.LogicalSectorSize; Style=[string]$disk.PartitionStyle; Bus=[string]$disk.BusType;
    Media=[string]$pd.MediaType; Health=[string]$disk.HealthStatus; Op=[string]($disk.OperationalStatus -join ',');
    IsBoot=[bool]$disk.IsBoot; IsSystem=[bool]$disk.IsSystem; IsOffline=[bool]$disk.IsOffline; IsReadOnly=[bool]$disk.IsReadOnly;
    FreeExtent=[uint64]$disk.LargestFreeExtent;
    Temp=$(if ($rc -and $rc.Temperature) { [int]$rc.Temperature } else { $null });
    TempMax=$(if ($rc -and $rc.TemperatureMax) { [int]$rc.TemperatureMax } else { $null });
    Wear=$(if ($rc -and $rc.Wear -ne $null) { [int]$rc.Wear } else { $null });
    ReadErr=$(if ($rc -and $rc.ReadErrorsTotal -ne $null) { [uint64]$rc.ReadErrorsTotal } else { $null });
    WriteErr=$(if ($rc -and $rc.WriteErrorsTotal -ne $null) { [uint64]$rc.WriteErrorsTotal } else { $null });
    Hours=$(if ($rc -and $rc.PowerOnHours) { [uint64]$rc.PowerOnHours } else { $null });
    Starts=$(if ($rc -and $rc.StartStopCycleCount) { [uint64]$rc.StartStopCycleCount } else { $null });
    Parts=$parts }
}
ConvertTo-Json -InputObject @($r) -Depth 5 -Compress"#,
    )
}

fn need_admin() -> Result<(), String> {
    if is_admin() {
        Ok(())
    } else {
        Err("Hace falta abrir Barrendero como administrador".into())
    }
}

fn ps(script: String) -> Result<(), String> {
    need_admin()?;
    powershell(&format!("{} | Out-Null", script)).map(|_| ())
}

pub fn set_letter(disk: u32, part: u32, letter: char) -> Result<(), String> {
    ps(format!("Set-Partition -DiskNumber {} -PartitionNumber {} -NewDriveLetter {}", disk, part, letter))
}

pub fn set_label(letter: char, label: &str) -> Result<(), String> {
    ps(format!("Set-Volume -DriveLetter {} -NewFileSystemLabel {}", letter, ps_quote(label)))
}

pub fn format(disk: u32, part: u32, fs: &str, label: &str, full: bool) -> Result<(), String> {
    ps(format!(
        "Get-Partition -DiskNumber {} -PartitionNumber {} | Format-Volume -FileSystem {} -NewFileSystemLabel {} -Confirm:$false{}",
        disk,
        part,
        fs,
        ps_quote(label),
        if full { " -Full" } else { "" }
    ))
}

/// (mínimo, máximo) en bytes que admite la partición.
pub fn supported_size(disk: u32, part: u32) -> Result<(u64, u64), String> {
    #[derive(Deserialize)]
    struct S {
        #[serde(rename = "Min")]
        min: u64,
        #[serde(rename = "Max")]
        max: u64,
    }
    let v: Vec<S> = powershell_json(&format!(
        "$s = Get-PartitionSupportedSize -DiskNumber {} -PartitionNumber {}; \
         ConvertTo-Json -InputObject @([pscustomobject]@{{ Min=[uint64]$s.SizeMin; Max=[uint64]$s.SizeMax }}) -Compress",
        disk, part
    ))?;
    v.first().map(|s| (s.min, s.max)).ok_or_else(|| "sin datos".into())
}

pub fn resize(disk: u32, part: u32, size: u64) -> Result<(), String> {
    ps(format!("Resize-Partition -DiskNumber {} -PartitionNumber {} -Size {}", disk, part, size))
}

pub fn delete(disk: u32, part: u32) -> Result<(), String> {
    ps(format!("Remove-Partition -DiskNumber {} -PartitionNumber {} -Confirm:$false", disk, part))
}

/// Crea una partición en el espacio libre (size = None → todo) y la formatea.
pub fn create(disk: u32, size: Option<u64>, fs: &str, label: &str) -> Result<(), String> {
    let sz = match size {
        Some(s) => format!("-Size {}", s),
        None => "-UseMaximumSize".into(),
    };
    ps(format!(
        "New-Partition -DiskNumber {} {} -AssignDriveLetter | Format-Volume -FileSystem {} -NewFileSystemLabel {} -Confirm:$false",
        disk,
        sz,
        fs,
        ps_quote(label)
    ))
}

pub fn initialize(disk: u32, gpt: bool) -> Result<(), String> {
    ps(format!("Initialize-Disk -Number {} -PartitionStyle {}", disk, if gpt { "GPT" } else { "MBR" }))
}

pub fn set_offline(disk: u32, offline: bool) -> Result<(), String> {
    if offline {
        ps(format!("Set-Disk -Number {} -IsOffline $true", disk))
    } else {
        ps(format!("Set-Disk -Number {} -IsOffline $false; Set-Disk -Number {} -IsReadOnly $false", disk, disk))
    }
}

/// Comprueba el sistema de archivos (sin reparar). Devuelve el resultado en texto.
pub fn check_volume(letter: char) -> Result<String, String> {
    need_admin()?;
    let out = powershell(&format!("(Repair-Volume -DriveLetter {} -Scan) | Out-String", letter))?;
    Ok(match out.trim() {
        "NoErrorsFound" => "No se han encontrado errores.".into(),
        "ScanNeeded" | "SpotFixNeeded" => "Se han encontrado errores: pulsa «Reparar».".into(),
        "FullRepairNeeded" => "Hay errores que necesitan reparar el disco al reiniciar (chkdsk /f).".into(),
        other => other.to_string(),
    })
}

pub fn repair_volume(letter: char) -> Result<String, String> {
    need_admin()?;
    powershell(&format!("(Repair-Volume -DriveLetter {} -SpotFix) | Out-String", letter)).map(|s| s.trim().to_string())
}

/// Letras libres de D a Z.
pub fn free_letters() -> Vec<char> {
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (b'D'..=b'Z').filter(|c| mask & (1 << (c - b'A')) == 0).map(|c| c as char).collect()
}
