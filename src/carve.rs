// Recuperación profunda: busca archivos por su "firma" en el volumen, sin depender del sistema de
// archivos (sirve para FAT32/exFAT, USB, tarjetas o unidades formateadas). Solo lee el origen.
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::jobs::Ctl;
use crate::rawio::{friendly_err, AlignedBuf, RawDevice};
use crate::util::{fmt_num, fmt_size};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Jpeg,
    Png,
    Pdf,
    Zip,
    Mp4,
    SevenZ,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Jpeg, Kind::Png, Kind::Pdf, Kind::Zip, Kind::Mp4, Kind::SevenZ];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Jpeg => "Fotos JPG",
            Kind::Png => "Imágenes PNG",
            Kind::Pdf => "PDF",
            Kind::Zip => "Office (docx, xlsx, pptx) y ZIP",
            Kind::Mp4 => "Vídeos MP4 / MOV",
            Kind::SevenZ => "Comprimidos 7z",
        }
    }
    fn max(self) -> u64 {
        match self {
            Kind::Jpeg => 64 << 20,
            Kind::Png => 128 << 20,
            Kind::Pdf => 256 << 20,
            Kind::Zip => 1 << 30,
            Kind::Mp4 => 8 << 30,
            Kind::SevenZ => 8 << 30,
        }
    }
}

/// Lector con una ventana en caché sobre el dispositivo.
struct Reader<'a> {
    dev: &'a RawDevice,
    off: u64,
    data: Vec<u8>,
}

impl<'a> Reader<'a> {
    const WIN: u64 = 1 << 20;
    fn new(dev: &'a RawDevice) -> Self {
        Self { dev, off: 0, data: Vec::new() }
    }
    /// Devuelve `len` bytes desde `off` (len ≤ 64 KB), o None si no se pueden leer.
    fn get(&mut self, off: u64, len: usize) -> Option<&[u8]> {
        let end = off + len as u64;
        if !(off >= self.off && end <= self.off + self.data.len() as u64) {
            if self.dev.len > 0 && end > self.dev.len {
                return None;
            }
            let start = off / 4096 * 4096;
            let want = (Self::WIN as usize).max((end - start) as usize);
            let want = if self.dev.len > 0 { want.min((self.dev.len - start) as usize) } else { want };
            self.data = self.dev.read_bytes(start, want).ok()?;
            self.off = start;
            if end > self.off + self.data.len() as u64 {
                return None;
            }
        }
        let s = (off - self.off) as usize;
        Some(&self.data[s..s + len])
    }
    fn byte(&mut self, off: u64) -> Option<u8> {
        self.get(off, 1).map(|b| b[0])
    }
    fn be16(&mut self, off: u64) -> Option<u64> {
        self.get(off, 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u64)
    }
    fn be32(&mut self, off: u64) -> Option<u64> {
        self.get(off, 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64)
    }
    /// Como `get`, pero cerca del final del dispositivo devuelve lo que quede.
    fn get_upto(&mut self, off: u64, len: usize) -> Option<&[u8]> {
        let len = if self.dev.len > 0 { (len as u64).min(self.dev.len.saturating_sub(off)) as usize } else { len };
        if len == 0 {
            return None;
        }
        self.get(off, len)
    }
    /// Busca `pat` desde `from` hasta `from + limit`. Devuelve la posición absoluta.
    fn find(&mut self, from: u64, limit: u64, pat: &[u8]) -> Option<u64> {
        const W: usize = 64_000;
        let mut pos = from;
        while pos < from + limit {
            let chunk = self.get_upto(pos, W)?;
            if chunk.len() < pat.len() {
                return None;
            }
            if let Some(i) = chunk.windows(pat.len()).position(|w| w == pat) {
                return Some(pos + i as u64);
            }
            if chunk.len() < W {
                return None;
            }
            pos += (chunk.len() - pat.len() + 1) as u64;
        }
        None
    }
    /// Datos de imagen JPEG: devuelve la posición del siguiente marcador real (FF xx que no
    /// sea relleno FF00 ni reinicio FFD0–FFD7).
    fn next_jpeg_marker(&mut self, mut pos: u64, limit: u64) -> Option<u64> {
        const W: usize = 64_000;
        while pos < limit {
            let chunk = self.get_upto(pos, W)?;
            let n = chunk.len();
            if n < 2 {
                return None;
            }
            for i in 0..n - 1 {
                if chunk[i] == 0xFF {
                    let nx = chunk[i + 1];
                    if nx != 0x00 && nx != 0xFF && !(0xD0..=0xD7).contains(&nx) {
                        return Some(pos + i as u64);
                    }
                }
            }
            if n < W {
                return None;
            }
            pos += (n - 1) as u64;
        }
        None
    }
}

/// Detecta qué tipo de archivo empieza en estos bytes.
pub fn detect(b: &[u8]) -> Option<Kind> {
    if b.len() < 16 {
        return None;
    }
    if b[0] == 0xFF && b[1] == 0xD8 && b[2] == 0xFF && matches!(b[3], 0xE0 | 0xE1 | 0xDB | 0xEE | 0xE2) {
        return Some(Kind::Jpeg);
    }
    if b[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some(Kind::Png);
    }
    if &b[..5] == b"%PDF-" {
        return Some(Kind::Pdf);
    }
    if b[..4] == [b'P', b'K', 3, 4] {
        return Some(Kind::Zip);
    }
    if &b[4..8] == b"ftyp" && b[0] == 0 && b[1] == 0 && b[3] >= 8 {
        return Some(Kind::Mp4);
    }
    if b[..6] == [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C] {
        return Some(Kind::SevenZ);
    }
    None
}

/// Calcula el tamaño del archivo que empieza en `start` y su extensión.
fn measure(r: &mut Reader, start: u64, kind: Kind) -> Option<(u64, &'static str)> {
    let max = kind.max();
    match kind {
        Kind::Jpeg => {
            let mut pos = start + 2;
            for _ in 0..10_000 {
                if pos - start > max || r.byte(pos)? != 0xFF {
                    return None;
                }
                let m = r.byte(pos + 1)?;
                match m {
                    0xD8 | 0x01 | 0xD0..=0xD7 | 0xFF => pos += if m == 0xFF { 1 } else { 2 },
                    0xD9 => return Some((pos + 2 - start, "jpg")),
                    _ => {
                        let len = r.be16(pos + 2)?;
                        if len < 2 {
                            return None;
                        }
                        pos += 2 + len;
                        if m == 0xDA {
                            // Datos de imagen: saltar hasta el siguiente marcador real.
                            pos = r.next_jpeg_marker(pos, start + max)?;
                        }
                    }
                }
            }
            None
        }
        Kind::Png => {
            let mut pos = start + 8;
            for _ in 0..100_000 {
                let len = r.be32(pos)?;
                let ty = r.get(pos + 4, 4)?.to_vec();
                if !ty.iter().all(|c| c.is_ascii_alphabetic()) || len > max {
                    return None;
                }
                pos += 12 + len;
                if &ty == b"IEND" {
                    return Some((pos - start, "png"));
                }
                if pos - start > max {
                    return None;
                }
            }
            None
        }
        Kind::Pdf => {
            let e = r.find(start, max, b"%%EOF")?;
            Some((e + 5 - start + 1, "pdf"))
        }
        Kind::Zip => {
            let name_len = r.get(start + 26, 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)?;
            let first = r.get(start + 30, name_len.min(200))?.to_vec();
            let e = r.find(start, max, &[b'P', b'K', 5, 6])?;
            let c = r.get(e + 20, 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as u64)?;
            let size = e + 22 + c - start;
            let head = r.get(start, (size.min(60_000)) as usize)?.to_vec();
            let has = |s: &[u8]| head.windows(s.len()).any(|w| w == s);
            let ext = if has(b"word/") {
                "docx"
            } else if has(b"xl/") {
                "xlsx"
            } else if has(b"ppt/") {
                "pptx"
            } else if first.starts_with(b"mimetype") {
                "odt"
            } else {
                "zip"
            };
            Some((size, ext))
        }
        Kind::Mp4 => {
            let brand = r.get(start + 8, 4)?.to_vec();
            let mut pos = start;
            let mut seen_media = false;
            for _ in 0..10_000 {
                let Some(sz) = r.be32(pos) else { break };
                let Some(ty) = r.get(pos + 4, 4).map(|t| t.to_vec()) else { break };
                if !ty.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ') {
                    break;
                }
                let size = if sz == 1 {
                    let b = r.get(pos + 8, 8)?;
                    let mut a = [0u8; 8];
                    a.copy_from_slice(b);
                    u64::from_be_bytes(a)
                } else {
                    sz
                };
                if size < 8 {
                    break;
                }
                if &ty == b"moov" || &ty == b"mdat" {
                    seen_media = true;
                }
                pos += size;
                if pos - start > max {
                    return None;
                }
            }
            if !seen_media || pos == start {
                return None;
            }
            Some((pos - start, if &brand == b"qt  " { "mov" } else { "mp4" }))
        }
        Kind::SevenZ => {
            let b = r.get(start + 12, 16)?.to_vec();
            let off = u64::from_le_bytes(b[0..8].try_into().ok()?);
            let sz = u64::from_le_bytes(b[8..16].try_into().ok()?);
            let total = 32u64.checked_add(off)?.checked_add(sz)?;
            (total <= max && sz > 0).then_some((total, "7z"))
        }
    }
}

pub struct CarveResult {
    pub found: u64,
    pub bytes: u64,
    pub per_kind: Vec<(Kind, u64)>,
    pub cancelled: bool,
}

/// Recorre el volumen buscando archivos. `free_only`: en NTFS, mirar solo el espacio libre.
pub fn carve(letter: char, kinds: &[Kind], dest: &Path, free_only: bool, ctl: &Ctl) -> Result<CarveResult, String> {
    let dev = RawDevice::volume(letter, false).map_err(|e| format!("No se pudo abrir {}: ({})", letter, friendly_err(&e)))?;
    if dev.len == 0 {
        return Err("No se pudo saber el tamaño de la unidad".into());
    }
    // Mapa de espacio libre si es NTFS (para no "recuperar" archivos que siguen existiendo).
    let (bitmap, cluster) = if free_only {
        match crate::ntfs::Ntfs::open(letter).and_then(|n| Ok((n.bitmap()?, n.cluster))) {
            Ok((b, c)) => (Some(b), c),
            Err(_) => (None, 4096),
        }
    } else {
        (None, 4096)
    };
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut res = CarveResult { found: 0, bytes: 0, per_kind: kinds.iter().map(|k| (*k, 0)).collect(), cancelled: false };
    let chunk: u64 = 8 << 20;
    let mut buf = AlignedBuf::new(chunk as usize);
    let mut reader = Reader::new(&dev);
    let mut pos: u64 = 0;
    let start_t = std::time::Instant::now();
    while pos < dev.len {
        if ctl.cancelled() {
            res.cancelled = true;
            break;
        }
        let n = chunk.min(dev.len - pos) as usize;
        if dev.read_exact_at(&mut buf[..n], pos).is_err() {
            pos += n as u64; // zona ilegible: seguir adelante
            continue;
        }
        let mut next = pos + n as u64;
        let mut s = 0usize;
        while s + 16 <= n {
            let abs = pos + s as u64;
            if let Some(bm) = &bitmap {
                let c = abs / cluster;
                if bm.get((c / 8) as usize).map(|b| b & (1 << (c % 8)) != 0).unwrap_or(false) {
                    // Clúster ocupado: saltar al siguiente clúster.
                    s = (((c + 1) * cluster) - pos) as usize;
                    continue;
                }
            }
            if let Some(k) = detect(&buf[s..s + 16]) {
                if kinds.contains(&k) {
                    if let Some((len, ext)) = measure(&mut reader, abs, k) {
                        if len >= 256 && abs + len <= dev.len {
                            res.found += 1;
                            let name = format!("recuperado_{:06}.{}", res.found, ext);
                            if extract(&dev, abs, len, &dest.join(&name), ctl).is_ok() {
                                res.bytes += len;
                                if let Some(e) = res.per_kind.iter_mut().find(|e| e.0 == k) {
                                    e.1 += 1;
                                }
                            }
                            let after = crate::rawio::round_up(abs + len, 512);
                            if after >= pos + n as u64 {
                                next = after;
                                break;
                            }
                            s = (after - pos) as usize;
                            continue;
                        }
                    }
                }
            }
            s += 512;
        }
        pos = next;
        let secs = start_t.elapsed().as_secs_f64().max(0.1);
        ctl.set(
            format!(
                "Revisado {} de {} · {} archivos encontrados · {}/s",
                fmt_size(pos.min(dev.len)),
                fmt_size(dev.len),
                fmt_num(res.found),
                fmt_size((pos as f64 / secs) as u64)
            ),
            pos as f32 / dev.len as f32,
        );
    }
    Ok(res)
}

fn extract(dev: &RawDevice, start: u64, len: u64, out: &PathBuf, ctl: &Ctl) -> std::io::Result<()> {
    let mut f = std::fs::File::create(out)?;
    let mut done = 0u64;
    while done < len {
        if ctl.cancelled() {
            break;
        }
        let n = (4u64 << 20).min(len - done) as usize;
        let data = dev.read_bytes(start + done, n)?;
        f.write_all(&data)?;
        done += n as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escribe un JPEG y un PNG dentro de un archivo y comprueba que se miden bien.
    #[test]
    fn medir_jpeg_y_png() {
        // JPEG mínimo: SOI, APP0, SOS con datos que incluyen FF00 y un reinicio FFD0, y EOI.
        let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        jpg.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        jpg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x08, 1, 1, 0, 0, 0x3F, 0]);
        jpg.extend_from_slice(&[0x12, 0xFF, 0x00, 0x34, 0xFF, 0xD0, 0x56, 0x78]);
        jpg.extend_from_slice(&[0xFF, 0xD9]);
        // PNG mínimo: firma, IHDR y IEND.
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        png.extend_from_slice(&[0, 0, 0, 0]);
        png.extend_from_slice(&0u32.to_be_bytes());
        png.extend_from_slice(b"IEND");
        png.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
        let mut img = vec![0u8; 3 << 20];
        img[4096..4096 + jpg.len()].copy_from_slice(&jpg);
        img[65536..65536 + png.len()].copy_from_slice(&png);
        let path = std::env::temp_dir().join(format!("barrendero_carve_{}.bin", std::process::id()));
        std::fs::write(&path, &img).unwrap();
        {
            let dev = RawDevice::open(&path.to_string_lossy(), false).unwrap();
            let mut r = Reader::new(&dev);
            assert_eq!(detect(&img[4096..4112]), Some(Kind::Jpeg));
            assert_eq!(measure(&mut r, 4096, Kind::Jpeg), Some((jpg.len() as u64, "jpg")));
            assert_eq!(detect(&img[65536..65552]), Some(Kind::Png));
            assert_eq!(measure(&mut r, 65536, Kind::Png), Some((png.len() as u64, "png")));
            let out = std::env::temp_dir().join(format!("barrendero_carve_{}.jpg", std::process::id()));
            extract(&dev, 4096, jpg.len() as u64, &out, &Ctl::default()).unwrap();
            assert_eq!(std::fs::read(&out).unwrap(), jpg);
            let _ = std::fs::remove_file(out);
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn firmas() {
        let mut jpg = [0u8; 16];
        jpg[..4].copy_from_slice(&[0xFF, 0xD8, 0xFF, 0xE1]);
        assert_eq!(detect(&jpg), Some(Kind::Jpeg));
        let mut mp4 = [0u8; 16];
        mp4[..12].copy_from_slice(&[0, 0, 0, 0x20, b'f', b't', b'y', b'p', b'i', b's', b'o', b'm']);
        assert_eq!(detect(&mp4), Some(Kind::Mp4));
        assert_eq!(detect(&[0u8; 16]), None);
    }
}
