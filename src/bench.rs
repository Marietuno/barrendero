// Test de velocidad de una unidad (lectura/escritura secuencial y aleatoria 4K), como CrystalDiskMark.
use std::fs::OpenOptions;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::time::{Duration, Instant};

use crate::jobs::Ctl;
use crate::rawio::AlignedBuf;
use crate::util::fmt_size;

const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
const FILE_FLAG_WRITE_THROUGH: u32 = 0x8000_0000;

#[derive(Clone, Copy, Default, Debug)]
pub struct BenchResult {
    pub seq_read: f64,
    pub seq_write: f64,
    pub rnd_read: f64,
    pub rnd_write: f64,
    pub rnd_read_iops: f64,
}

impl BenchResult {
    pub fn mbs(v: f64) -> String {
        format!("{:.0} MB/s", v / 1_000_000.0)
    }
}

/// Prueba la unidad `letter` con un archivo temporal de `size` bytes (se borra al acabar).
pub fn run(letter: char, size: u64, ctl: &Ctl) -> Result<BenchResult, String> {
    // En la unidad de Windows no se puede escribir en la raíz sin ser administrador: usar %TEMP%.
    let tmp = std::env::temp_dir();
    let path = if tmp.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase()) == Some(letter.to_ascii_uppercase()) {
        tmp.join("limpiador_test_velocidad.tmp").to_string_lossy().to_string()
    } else {
        format!("{}:\\limpiador_test_velocidad.tmp", letter)
    };
    let free = crate::system::drives()
        .into_iter()
        .find(|d| d.root.starts_with(letter))
        .map(|d| d.free)
        .unwrap_or(0);
    if free < size + (512 << 20) {
        return Err(format!("No hay espacio libre suficiente en {}: (hace falta {})", letter, fmt_size(size + (512 << 20))));
    }
    let res = (|| -> std::io::Result<BenchResult> {
        let f = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH)
            .open(&path)?;
        let mut r = BenchResult::default();
        let block = 8usize << 20;
        let mut buf = AlignedBuf::new(block);
        // Datos no comprimibles (los SSD comprimen ceros y darían cifras falsas).
        let mut seed = 0x1234_5678_9abc_def0u64;
        for c in buf.chunks_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            c.copy_from_slice(&seed.to_le_bytes()[..c.len()]);
        }
        // 1) Escritura secuencial
        ctl.set("Escritura secuencial…", 0.05);
        let t = Instant::now();
        let mut off = 0u64;
        while off < size {
            f.seek_write(&buf[..block], off)?;
            off += block as u64;
        }
        r.seq_write = size as f64 / t.elapsed().as_secs_f64();
        // 2) Lectura secuencial
        ctl.set("Lectura secuencial…", 0.3);
        let t = Instant::now();
        let mut off = 0u64;
        while off < size {
            f.seek_read(&mut buf[..block], off)?;
            off += block as u64;
        }
        r.seq_read = size as f64 / t.elapsed().as_secs_f64();
        // 3) Lectura aleatoria 4K durante 5 s
        ctl.set("Lectura aleatoria 4K…", 0.55);
        let blocks = size / 4096;
        let (mut n, t) = (0u64, Instant::now());
        while t.elapsed() < Duration::from_secs(5) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            f.seek_read(&mut buf[..4096], (seed % blocks) * 4096)?;
            n += 1;
        }
        let secs = t.elapsed().as_secs_f64();
        r.rnd_read_iops = n as f64 / secs;
        r.rnd_read = n as f64 * 4096.0 / secs;
        // 4) Escritura aleatoria 4K durante 5 s
        ctl.set("Escritura aleatoria 4K…", 0.8);
        let (mut n, t) = (0u64, Instant::now());
        while t.elapsed() < Duration::from_secs(5) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            f.seek_write(&buf[..4096], (seed % blocks) * 4096)?;
            n += 1;
        }
        r.rnd_write = n as f64 * 4096.0 / t.elapsed().as_secs_f64();
        Ok(r)
    })();
    let _ = std::fs::remove_file(&path);
    ctl.set("Terminado", 1.0);
    res.map_err(|e| e.to_string())
}

/// Velocidad secuencial de lectura que cabría esperar según el tipo de disco y conexión (MB/s).
pub fn expected_read(media: &str, bus: &str) -> f64 {
    match (media, bus) {
        (_, "NVMe") => 1500.0,
        ("SSD", "USB") => 300.0,
        ("SSD", _) => 400.0,
        (_, "USB") => 80.0,
        ("HDD", _) => 100.0,
        _ => 80.0,
    }
}
