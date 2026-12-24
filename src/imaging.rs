// Clonado de discos, imágenes (.img), restauración y test de superficie.
// Reglas de seguridad: nunca se escribe en el disco de Windows; el destino se pone "sin conexión"
// mientras se escribe; los sectores ilegibles del origen se rellenan con ceros y se cuentan.
use std::io::{Read, Write};
use std::path::Path;
use std::time::Instant;

use xxhash_rust::xxh3::xxh3_128;

use crate::disks::{self, Disk};
use crate::jobs::Ctl;
use crate::rawio::{friendly_err, AlignedBuf, RawDevice};
use crate::util::fmt_size;

const CHUNK: usize = 8 << 20;

#[derive(Default, Clone)]
pub struct CopyResult {
    pub bytes: u64,
    pub bad_sectors: u64,
    pub secs: f64,
    pub verified: Option<bool>,
    pub cancelled: bool,
}

impl CopyResult {
    pub fn summary(&self) -> String {
        let mut s = format!(
            "{} copiados en {:.0} min ({}/s)",
            fmt_size(self.bytes),
            self.secs / 60.0,
            fmt_size((self.bytes as f64 / self.secs.max(0.1)) as u64)
        );
        if self.bad_sectors > 0 {
            s.push_str(&format!(" · {} sectores ilegibles rellenados con ceros", self.bad_sectors));
        }
        match self.verified {
            Some(true) => s.push_str(" · verificación correcta"),
            Some(false) => s.push_str(" · ⚠ LA VERIFICACIÓN HA FALLADO"),
            None => {}
        }
        if self.cancelled {
            s.push_str(" · cancelado (copia incompleta)");
        }
        s
    }
}

fn progress(ctl: &Ctl, what: &str, done: u64, total: u64, t: &Instant) {
    let secs = t.elapsed().as_secs_f64().max(0.1);
    let speed = done as f64 / secs;
    let eta = if speed > 0.0 { (total.saturating_sub(done)) as f64 / speed } else { 0.0 };
    ctl.set(
        format!(
            "{}: {} de {} · {}/s · quedan {} min",
            what,
            fmt_size(done),
            fmt_size(total),
            fmt_size(speed as u64),
            (eta / 60.0).ceil() as u64
        ),
        done as f32 / total.max(1) as f32,
    );
}

/// Comprueba que un disco puede usarse como destino de escritura.
pub fn check_target(target: &Disk, needed: u64, all: &[Disk]) -> Result<(), String> {
    if target.is_windows_disk() {
        return Err("El destino es el disco de Windows: no se puede escribir en él.".into());
    }
    if target.size < needed {
        return Err(format!("El destino es más pequeño ({}) que lo que hay que copiar ({}).", fmt_size(target.size), fmt_size(needed)));
    }
    if all.len() <= 1 {
        return Err("Solo hay un disco".into());
    }
    Ok(())
}

fn with_target_offline<T>(target: u32, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    disks::set_offline(target, true)?;
    let r = f();
    let _ = disks::set_offline(target, false);
    r
}

/// Disco → archivo de imagen.
pub fn disk_to_image(src: &Disk, dest: &Path, ctl: &Ctl) -> Result<CopyResult, String> {
    let dev = RawDevice::physical(src.number, false).map_err(|e| friendly_err(&e))?;
    let total = if dev.len > 0 { dev.len } else { src.size };
    let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut buf = AlignedBuf::new(CHUNK);
    let t = Instant::now();
    let mut r = CopyResult::default();
    let mut off = 0u64;
    while off < total {
        if ctl.cancelled() {
            r.cancelled = true;
            break;
        }
        let n = (CHUNK as u64).min(total - off) as usize;
        r.bad_sectors += dev.read_salvage(&mut buf[..n], off, src.sector as usize);
        out.write_all(&buf[..n]).map_err(|e| format!("Error escribiendo la imagen: {}", e))?;
        off += n as u64;
        r.bytes = off;
        progress(ctl, "Creando imagen", off, total, &t);
    }
    let info = format!(
        "Imagen del disco: {}\r\nNúmero de serie: {}\r\nTamaño: {} bytes\r\nSector: {} bytes\r\nSectores ilegibles: {}\r\nCreada: {}\r\n",
        src.model,
        src.serial,
        total,
        src.sector,
        r.bad_sectors,
        crate::util::now_str()
    );
    let _ = std::fs::write(dest.with_extension("txt"), info);
    r.secs = t.elapsed().as_secs_f64();
    Ok(r)
}

/// Copia genérica hacia un disco de destino (ya sin conexión), con verificación opcional.
fn write_to_disk(
    target: &Disk,
    total: u64,
    verify: bool,
    ctl: &Ctl,
    mut read_src: impl FnMut(&mut [u8], u64) -> Result<u64, String>,
) -> Result<CopyResult, String> {
    let dst = RawDevice::physical(target.number, true).map_err(|e| friendly_err(&e))?;
    let mut buf = AlignedBuf::new(CHUNK);
    let mut hashes: Vec<u128> = Vec::new();
    let t = Instant::now();
    let mut r = CopyResult::default();
    let mut off = 0u64;
    while off < total {
        if ctl.cancelled() {
            r.cancelled = true;
            break;
        }
        let n = (CHUNK as u64).min(total - off) as usize;
        r.bad_sectors += read_src(&mut buf[..n], off)?;
        dst.write_all_at(&buf[..n], off).map_err(|e| format!("Error escribiendo en el destino: {}", friendly_err(&e)))?;
        if verify {
            hashes.push(xxh3_128(&buf[..n]));
        }
        off += n as u64;
        r.bytes = off;
        progress(ctl, "Copiando", off, total, &t);
    }
    if verify && !r.cancelled {
        let t2 = Instant::now();
        let mut ok = true;
        let mut off = 0u64;
        for h in &hashes {
            if ctl.cancelled() {
                break;
            }
            let n = (CHUNK as u64).min(total - off) as usize;
            if dst.read_exact_at(&mut buf[..n], off).is_err() || xxh3_128(&buf[..n]) != *h {
                ok = false;
                break;
            }
            off += n as u64;
            progress(ctl, "Verificando", off, total, &t2);
        }
        r.verified = Some(ok);
    }
    r.secs = t.elapsed().as_secs_f64();
    Ok(r)
}

/// Disco → disco (clonado sector a sector).
pub fn clone_disk(src: &Disk, target: &Disk, all: &[Disk], verify: bool, ctl: &Ctl) -> Result<CopyResult, String> {
    if src.number == target.number {
        return Err("Origen y destino son el mismo disco".into());
    }
    if src.is_windows_disk() {
        return Err("El disco de Windows no se puede clonar mientras Windows está en marcha: usa «Copia del sistema».".into());
    }
    check_target(target, src.size, all)?;
    let srcdev = RawDevice::physical(src.number, false).map_err(|e| friendly_err(&e))?;
    let total = if srcdev.len > 0 { srcdev.len } else { src.size };
    let sector = src.sector as usize;
    with_target_offline(target.number, || {
        write_to_disk(target, total, verify, ctl, |buf, off| Ok(srcdev.read_salvage(buf, off, sector)))
    })
}

/// Archivo de imagen → disco.
pub fn image_to_disk(image: &Path, target: &Disk, all: &[Disk], verify: bool, ctl: &Ctl) -> Result<CopyResult, String> {
    let total = std::fs::metadata(image).map_err(|e| e.to_string())?.len();
    if total == 0 || total % 512 != 0 {
        return Err("El archivo no parece una imagen de disco (tamaño no válido)".into());
    }
    check_target(target, total, all)?;
    if let Some(l) = image.to_string_lossy().chars().next() {
        if target.letters().contains(&l.to_ascii_uppercase()) {
            return Err("La imagen está guardada en el propio disco de destino".into());
        }
    }
    let mut f = std::fs::File::open(image).map_err(|e| e.to_string())?;
    with_target_offline(target.number, || {
        write_to_disk(target, total, verify, ctl, |buf, _| {
            f.read_exact(buf).map_err(|e| format!("Error leyendo la imagen: {}", e))?;
            Ok(0)
        })
    })
}

#[derive(Default, Clone)]
pub struct SurfaceResult {
    pub bytes: u64,
    pub bad_sectors: Vec<u64>,
    pub slow_blocks: u64,
    pub avg_speed: f64,
    pub min_speed: f64,
    pub cancelled: bool,
}

/// Lee todo el disco buscando sectores ilegibles y zonas lentas (solo lectura).
pub fn surface_test(d: &Disk, ctl: &Ctl) -> Result<SurfaceResult, String> {
    let dev = RawDevice::physical(d.number, false).map_err(|e| friendly_err(&e))?;
    let total = if dev.len > 0 { dev.len } else { d.size };
    let sector = (d.sector as usize).max(512);
    let mut buf = AlignedBuf::new(CHUNK);
    let t = Instant::now();
    let mut r = SurfaceResult { min_speed: f64::MAX, ..Default::default() };
    let mut off = 0u64;
    while off < total {
        if ctl.cancelled() {
            r.cancelled = true;
            break;
        }
        let n = (CHUNK as u64).min(total - off) as usize;
        let t0 = Instant::now();
        if dev.read_exact_at(&mut buf[..n], off).is_err() {
            let mut s = 0;
            while s < n {
                let e = (s + sector).min(n);
                if dev.read_exact_at(&mut buf[s..e], off + s as u64).is_err() {
                    r.bad_sectors.push((off + s as u64) / sector as u64);
                }
                s = e;
            }
        } else {
            let secs = t0.elapsed().as_secs_f64().max(1e-6);
            let speed = n as f64 / secs;
            if n == CHUNK {
                r.min_speed = r.min_speed.min(speed);
                // Un bloque que tarda más de 1 s en leerse es señal de sectores débiles.
                if secs > 1.0 {
                    r.slow_blocks += 1;
                }
            }
        }
        off += n as u64;
        r.bytes = off;
        progress(ctl, &format!("Test de superficie ({} sectores dañados)", r.bad_sectors.len()), off, total, &t);
    }
    r.avg_speed = r.bytes as f64 / t.elapsed().as_secs_f64().max(0.1);
    if r.min_speed == f64::MAX {
        r.min_speed = 0.0;
    }
    Ok(r)
}
