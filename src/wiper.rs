// Borrador de espacio libre: llena el espacio libre con datos y luego los borra,
// para que los archivos borrados antes no se puedan recuperar.
use std::io::Write;
use std::path::PathBuf;

use crate::jobs::Ctl;
use crate::util::*;

pub struct WipeResult {
    pub written: u64,
    pub passes_done: u32,
    pub cancelled: bool,
    pub error: Option<String>,
}

fn free_space(root: &str) -> u64 {
    crate::system::drives().into_iter().find(|d| d.root.eq_ignore_ascii_case(root)).map(|d| d.free).unwrap_or(0)
}

pub fn pass_name(pass: u32) -> &'static str {
    match pass % 3 {
        0 => "ceros",
        1 => "unos",
        _ => "datos aleatorios",
    }
}

fn fill(buf: &mut [u8], pass: u32, seed: &mut u64) {
    match pass % 3 {
        0 => buf.fill(0x00),
        1 => buf.fill(0xFF),
        _ => {
            for chunk in buf.chunks_mut(8) {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 7;
                *seed ^= *seed << 17;
                let b = seed.to_le_bytes();
                chunk.copy_from_slice(&b[..chunk.len()]);
            }
        }
    }
}

pub fn wipe_free_space(root: String, passes: u32, ctl: &Ctl) -> WipeResult {
    let dir = PathBuf::from(&root).join("BarrenderoBorradoSeguro.tmp");
    let mut res = WipeResult { written: 0, passes_done: 0, cancelled: false, error: None };
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15
        ^ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
    let mut buf = vec![0u8; 4 << 20];
    'passes: for pass in 0..passes {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            res.error = Some(format!("No se pudo crear la carpeta temporal: {}", e));
            break;
        }
        let start_free = free_space(&root).max(1);
        let mut written_pass = 0u64;
        let mut file_idx = 0;
        fill(&mut buf, pass, &mut seed);
        'files: loop {
            let path = dir.join(format!("relleno_{:05}.bin", file_idx));
            file_idx += 1;
            let mut f = match std::fs::File::create(&path) {
                Ok(f) => f,
                Err(_) => break 'files,
            };
            // Archivos de 1 GB como máximo.
            let mut in_file = 0u64;
            while in_file < (1u64 << 30) {
                if ctl.cancelled() {
                    res.cancelled = true;
                    drop(f);
                    break 'passes;
                }
                if pass % 3 == 2 {
                    fill(&mut buf, pass, &mut seed);
                }
                match f.write_all(&buf) {
                    Ok(()) => {
                        in_file += buf.len() as u64;
                        written_pass += buf.len() as u64;
                        res.written += buf.len() as u64;
                    }
                    Err(_) => {
                        // Disco lleno: termina esta pasada.
                        let _ = f.sync_all();
                        break 'files;
                    }
                }
                if written_pass % (256 << 20) < buf.len() as u64 {
                    let frac = (pass as f32 + (written_pass as f32 / start_free as f32).min(1.0)) / passes as f32;
                    ctl.set(
                        format!("Pasada {} de {} ({}): {} escritos", pass + 1, passes, pass_name(pass), fmt_size(written_pass)),
                        frac,
                    );
                }
            }
            let _ = f.sync_all();
        }
        res.passes_done = pass + 1;
        let _ = std::fs::remove_dir_all(&dir);
    }
    let _ = std::fs::remove_dir_all(&dir);
    ctl.set("Terminado", 1.0);
    res
}
