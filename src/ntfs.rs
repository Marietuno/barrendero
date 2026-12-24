// Recuperación de archivos borrados en NTFS leyendo la tabla maestra de archivos (MFT).
// Solo LEE del volumen de origen; los archivos recuperados se escriben en otra unidad.
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::jobs::Ctl;
use crate::rawio::{friendly_err, AlignedBuf, RawDevice};
use crate::util::fmt_num;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// Clúster lógico de inicio (None = hueco disperso, se rellena con ceros).
    pub lcn: Option<u64>,
    pub len: u64,
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u64le(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}

/// Decodifica la lista de tramos (data runs) de un atributo no residente.
pub fn decode_runs(data: &[u8]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut i = 0;
    let mut lcn: i64 = 0;
    while i < data.len() {
        let h = data[i];
        if h == 0 {
            break;
        }
        let ls = (h & 0x0F) as usize;
        let os = (h >> 4) as usize;
        i += 1;
        if ls == 0 || ls > 8 || os > 8 || i + ls + os > data.len() {
            break;
        }
        let mut len: u64 = 0;
        for k in 0..ls {
            len |= (data[i + k] as u64) << (8 * k);
        }
        i += ls;
        if os == 0 {
            runs.push(Run { lcn: None, len });
        } else {
            let mut off: i64 = 0;
            for k in 0..os {
                off |= (data[i + k] as i64) << (8 * k);
            }
            if os < 8 && data[i + os - 1] & 0x80 != 0 {
                off |= -1i64 << (8 * os);
            }
            i += os;
            lcn += off;
            if lcn < 0 {
                break;
            }
            runs.push(Run { lcn: Some(lcn as u64), len });
        }
    }
    runs
}

/// Aplica la corrección de secuencia de actualización ("fixup") de un registro de la MFT.
pub fn apply_fixup(rec: &mut [u8]) -> bool {
    if rec.len() < 48 || &rec[0..4] != b"FILE" {
        return false;
    }
    let usa_off = u16le(rec, 4) as usize;
    let usa_cnt = u16le(rec, 6) as usize;
    if usa_cnt < 2 || usa_off + usa_cnt * 2 > rec.len() {
        return false;
    }
    let stride = rec.len() / (usa_cnt - 1);
    if stride < 256 {
        return false;
    }
    let usn = [rec[usa_off], rec[usa_off + 1]];
    for i in 1..usa_cnt {
        let end = i * stride;
        if end > rec.len() || rec[end - 2..end] != usn {
            return false;
        }
        rec[end - 2] = rec[usa_off + 2 * i];
        rec[end - 1] = rec[usa_off + 2 * i + 1];
    }
    true
}

#[derive(Clone, Debug)]
pub enum DataAttr {
    Resident(Vec<u8>),
    NonResident { runs: Vec<Run>, size: u64, flags: u16 },
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub in_use: bool,
    pub dir: bool,
    pub base: u64,
    pub name: Option<(u64, String)>,
    pub mtime: u64,
    pub data: Option<DataAttr>,
    pub attr_list: bool,
}

/// Interpreta un registro de la MFT (ya corregido con apply_fixup).
pub fn parse_record(rec: &[u8]) -> Option<Record> {
    if rec.len() < 48 || &rec[0..4] != b"FILE" {
        return None;
    }
    let flags = u16le(rec, 0x16);
    let mut r = Record {
        in_use: flags & 1 != 0,
        dir: flags & 2 != 0,
        base: u64le(rec, 0x20) & 0x0000_FFFF_FFFF_FFFF,
        ..Default::default()
    };
    let mut best_ns = 255u8;
    let mut pos = u16le(rec, 0x14) as usize;
    let used = (u32le(rec, 0x18) as usize).min(rec.len());
    while pos + 16 <= used {
        let ty = u32le(rec, pos);
        if ty == 0xFFFF_FFFF {
            break;
        }
        let alen = u32le(rec, pos + 4) as usize;
        if alen < 16 || pos + alen > used {
            break;
        }
        let a = &rec[pos..pos + alen];
        let non_res = a[8] != 0;
        let name_len = a[9];
        let aflags = u16le(a, 0x0C);
        let resident_val = || -> Option<&[u8]> {
            if non_res || a.len() < 0x18 {
                return None;
            }
            let vl = u32le(a, 0x10) as usize;
            let vo = u16le(a, 0x14) as usize;
            a.get(vo..vo + vl)
        };
        match ty {
            0x10 => {
                if let Some(v) = resident_val() {
                    if v.len() >= 0x10 {
                        r.mtime = u64le(v, 0x08);
                    }
                }
            }
            0x20 => r.attr_list = true,
            0x30 => {
                if let Some(v) = resident_val() {
                    if v.len() >= 0x42 {
                        let n = v[0x40] as usize;
                        let ns = v[0x41];
                        // Preferimos el nombre largo (Win32) al corto de MS-DOS.
                        let rank = match ns {
                            1 | 3 => 0,
                            0 => 1,
                            _ => 2,
                        };
                        if rank < best_ns && v.len() >= 0x42 + n * 2 {
                            let u: Vec<u16> = (0..n).map(|k| u16le(v, 0x42 + k * 2)).collect();
                            r.name = Some((u64le(v, 0) & 0x0000_FFFF_FFFF_FFFF, String::from_utf16_lossy(&u)));
                            if r.mtime == 0 {
                                r.mtime = u64le(v, 0x10);
                            }
                            best_ns = rank;
                        }
                    }
                }
            }
            0x80 if name_len == 0 => {
                if non_res {
                    if a.len() >= 0x40 && u64le(a, 0x10) == 0 {
                        let ro = u16le(a, 0x20) as usize;
                        let size = u64le(a, 0x30);
                        let runs = a.get(ro..).map(decode_runs).unwrap_or_default();
                        r.data = Some(DataAttr::NonResident { runs, size, flags: aflags });
                    }
                } else if let Some(v) = resident_val() {
                    r.data = Some(DataAttr::Resident(v.to_vec()));
                }
            }
            _ => {}
        }
        pos += alen;
    }
    Some(r)
}

pub struct Ntfs {
    pub dev: RawDevice,
    #[allow(dead_code)]
    pub letter: char,
    pub cluster: u64,
    pub record_size: u64,
    pub mft_runs: Vec<Run>,
    pub mft_size: u64,
    pub total_clusters: u64,
}

impl Ntfs {
    pub fn open(letter: char) -> Result<Self, String> {
        let dev = RawDevice::volume(letter, false).map_err(|e| format!("No se pudo abrir {}: ({})", letter, friendly_err(&e)))?;
        let boot = dev.read_bytes(0, 512).map_err(|e| e.to_string())?;
        if &boot[3..11] != b"NTFS    " {
            return Err("La unidad no es NTFS: usa la búsqueda profunda".into());
        }
        let bps = u16le(&boot, 0x0B) as u64;
        let spc_raw = boot[0x0D];
        let spc = if spc_raw > 0x80 { 1u64 << (256 - spc_raw as u32) } else { spc_raw as u64 };
        let cluster = bps * spc;
        if cluster == 0 || bps == 0 {
            return Err("Sector de arranque NTFS no válido".into());
        }
        let total_sectors = u64le(&boot, 0x28);
        let mft_lcn = u64le(&boot, 0x30);
        let cpr = boot[0x40] as i8;
        let record_size = if cpr < 0 { 1u64 << (-(cpr as i32)) } else { cpr as u64 * cluster };
        let mut rec0 = dev.read_bytes(mft_lcn * cluster, record_size as usize).map_err(|e| e.to_string())?;
        if !apply_fixup(&mut rec0) {
            return Err("No se pudo leer la MFT".into());
        }
        let r = parse_record(&rec0).ok_or("Registro $MFT no válido")?;
        let (mft_runs, mft_size) = match r.data {
            Some(DataAttr::NonResident { runs, size, .. }) => (runs, size),
            _ => return Err("La MFT no tiene datos".into()),
        };
        Ok(Self { dev, letter, cluster, record_size, mft_runs, mft_size, total_clusters: total_sectors * bps / cluster })
    }

    /// Lee los clústeres de un tramo (o parte) en un búfer.
    fn read_clusters(&self, lcn: u64, count: u64) -> std::io::Result<Vec<u8>> {
        self.dev.read_bytes(lcn * self.cluster, (count * self.cluster) as usize)
    }

    /// Recorre todos los registros de la MFT llamando a `f(número, registro)`.
    pub fn for_each_record(&self, ctl: &Ctl, mut f: impl FnMut(u64, &mut [u8])) -> Result<(), String> {
        let total = self.mft_size / self.record_size;
        let rs = self.record_size as usize;
        let per_read_clusters = ((4u64 << 20) / self.cluster).max(1);
        let mut idx = 0u64;
        let mut buf = AlignedBuf::new((per_read_clusters * self.cluster) as usize);
        for run in &self.mft_runs {
            let Some(lcn) = run.lcn else {
                idx += run.len * self.cluster / self.record_size;
                continue;
            };
            let mut done = 0u64;
            while done < run.len && idx < total {
                if ctl.cancelled() {
                    return Err("cancelado".into());
                }
                let n = per_read_clusters.min(run.len - done);
                let bytes = (n * self.cluster) as usize;
                if self.dev.read_exact_at(&mut buf[..bytes], (lcn + done) * self.cluster).is_err() {
                    idx += n * self.cluster / self.record_size;
                    done += n;
                    continue;
                }
                for k in 0..bytes / rs {
                    if idx >= total {
                        break;
                    }
                    f(idx, &mut buf[k * rs..(k + 1) * rs]);
                    idx += 1;
                }
                done += n;
                if idx % 50_000 < (bytes / rs) as u64 {
                    ctl.set(
                        format!("Leyendo la tabla de archivos: {} de {} registros", fmt_num(idx), fmt_num(total)),
                        idx as f32 / total.max(1) as f32,
                    );
                }
            }
        }
        Ok(())
    }

    /// Mapa de clústeres ocupados ($Bitmap, registro 6).
    pub fn bitmap(&self) -> Result<Vec<u8>, String> {
        let off = self.record_number_offset(6).ok_or("No se encontró $Bitmap")?;
        let mut rec = self.dev.read_bytes(off, self.record_size as usize).map_err(|e| e.to_string())?;
        if !apply_fixup(&mut rec) {
            return Err("$Bitmap dañado".into());
        }
        let r = parse_record(&rec).ok_or("$Bitmap no válido")?;
        let Some(DataAttr::NonResident { runs, size, .. }) = r.data else {
            return Err("$Bitmap sin datos".into());
        };
        let mut out = Vec::with_capacity(size as usize);
        for run in runs {
            match run.lcn {
                Some(l) => out.extend(self.read_clusters(l, run.len).map_err(|e| e.to_string())?),
                None => out.extend(std::iter::repeat(0u8).take((run.len * self.cluster) as usize)),
            }
            if out.len() as u64 >= size {
                break;
            }
        }
        out.truncate(size as usize);
        Ok(out)
    }

    /// Posición en el volumen del registro número `n` de la MFT.
    fn record_number_offset(&self, n: u64) -> Option<u64> {
        let mut byte = n * self.record_size;
        for run in &self.mft_runs {
            let run_bytes = run.len * self.cluster;
            if byte < run_bytes {
                return run.lcn.map(|l| l * self.cluster + byte);
            }
            byte -= run_bytes;
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Ningún clúster se ha reutilizado.
    Good,
    /// Parte de los clústeres ya los usa otro archivo (porcentaje recuperable).
    Partial(u8),
    /// Todos los clústeres los usa ya otro archivo.
    Overwritten,
    /// Comprimido, cifrado o demasiado fragmentado: no se puede recuperar con este método.
    Unsupported,
    /// Su espacio lo volvió a usar otro archivo que también se borró después: probablemente sobrescrito.
    Reused,
}

impl State {
    pub fn text(&self) -> String {
        match self {
            State::Good => "Bueno".into(),
            State::Partial(p) => format!("Parcial ({}%)", p),
            State::Overwritten => "Sobrescrito".into(),
            State::Unsupported => "No compatible".into(),
            State::Reused => "Dudoso (espacio reutilizado)".into(),
        }
    }
    pub fn recoverable(&self) -> bool {
        matches!(self, State::Good | State::Partial(_) | State::Reused)
    }
}

#[derive(Clone, Debug)]
pub enum Content {
    Resident(Vec<u8>),
    Runs(Vec<Run>),
    None,
}

#[derive(Clone, Debug)]
pub struct Deleted {
    #[allow(dead_code)]
    pub record: u64,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub content: Content,
    pub state: State,
    pub selected: bool,
    /// Resultado de comprobar el contenido frente a la extensión (None = sin comprobar o no aplicable).
    pub check: Option<bool>,
}

pub struct ScanResult {
    pub letter: char,
    pub files: Vec<Deleted>,
    pub records: u64,
}

fn bit(bm: &[u8], c: u64) -> bool {
    bm.get((c / 8) as usize).map(|b| b & (1 << (c % 8)) != 0).unwrap_or(true)
}

/// Busca archivos borrados en una unidad NTFS.
pub fn scan(letter: char, ctl: &Ctl) -> Result<ScanResult, String> {
    let fs = Ntfs::open(letter)?;
    ctl.set("Leyendo el mapa de espacio libre…", 0.0);
    let bm = fs.bitmap()?;
    let mut dirs: HashMap<u64, (u64, String)> = HashMap::new();
    let mut found: Vec<(u64, Record)> = Vec::new();
    let mut records = 0u64;
    fs.for_each_record(ctl, |n, rec| {
        records += 1;
        if !apply_fixup(rec) {
            return;
        }
        let Some(r) = parse_record(rec) else { return };
        if r.base != 0 {
            return; // registro de extensión de otro archivo
        }
        if r.dir {
            if let Some((p, name)) = &r.name {
                dirs.insert(n, (*p, name.clone()));
            }
        } else if !r.in_use && r.name.is_some() && n >= 24 {
            found.push((n, r));
        }
    })?;
    ctl.set("Calculando qué se puede recuperar…", 0.95);
    let path_of = |mut parent: u64| -> String {
        let mut parts: Vec<String> = Vec::new();
        for _ in 0..64 {
            if parent == 5 {
                break;
            }
            match dirs.get(&parent) {
                Some((pp, name)) => {
                    parts.push(name.clone());
                    if *pp == parent {
                        break;
                    }
                    parent = *pp;
                }
                None => {
                    parts.push("…".into());
                    break;
                }
            }
        }
        parts.reverse();
        format!("{}:\\{}", letter, parts.join("\\"))
    };
    let mut files = Vec::with_capacity(found.len());
    for (n, r) in found {
        let (parent, name) = r.name.clone().unwrap_or_default();
        let (content, size, state) = match r.data {
            Some(DataAttr::Resident(v)) => {
                let s = v.len() as u64;
                (Content::Resident(v), s, State::Good)
            }
            Some(DataAttr::NonResident { runs, size, flags }) => {
                if flags & 0x0001 != 0 || flags & 0x4000 != 0 || runs.is_empty() {
                    (Content::None, size, State::Unsupported)
                } else {
                    let needed = size.div_ceil(fs.cluster);
                    let (mut free, mut total, mut covered) = (0u64, 0u64, 0u64);
                    for run in &runs {
                        let take = run.len.min(needed.saturating_sub(covered));
                        if let Some(l) = run.lcn {
                            for c in l..l + take {
                                total += 1;
                                if c < fs.total_clusters && !bit(&bm, c) {
                                    free += 1;
                                }
                            }
                        }
                        covered += take;
                    }
                    let state = if covered < needed {
                        State::Unsupported // faltan tramos (archivo muy fragmentado)
                    } else if total == 0 || free == total {
                        State::Good
                    } else if free == 0 {
                        State::Overwritten
                    } else {
                        State::Partial(((free * 100) / total) as u8)
                    };
                    (Content::Runs(runs), size, state)
                }
            }
            None => (Content::None, 0, if r.attr_list { State::Unsupported } else { State::Good }),
        };
        // Los archivos pequeños tienen el contenido dentro de la MFT: se puede comprobar ya.
        let check = match &content {
            Content::Resident(v) => content_check(&name, v),
            _ => None,
        };
        files.push(Deleted { record: n, path: path_of(parent), name, size, mtime: r.mtime, content, state, selected: false, check });
    }
    mark_reused(&mut files);
    files.sort_by(|a, b| b.mtime.cmp(&a.mtime));
    Ok(ScanResult { letter, files, records })
}

/// Si dos archivos borrados ocupaban el mismo espacio, el más antiguo fue sobrescrito por el más reciente.
fn mark_reused(files: &mut [Deleted]) {
    let mut spans: Vec<(u64, u64, usize)> = Vec::new();
    for (i, f) in files.iter().enumerate() {
        if !matches!(f.state, State::Good | State::Partial(_)) {
            continue;
        }
        if let Content::Runs(runs) = &f.content {
            for r in runs {
                if let Some(l) = r.lcn {
                    spans.push((l, l + r.len, i));
                }
            }
        }
    }
    spans.sort_unstable();
    let mut reused = vec![false; files.len()];
    // Recorrido por orden de inicio: se compara cada tramo con el que llega más lejos hasta ahora.
    let mut far: Option<(u64, usize)> = None;
    for &(start, end, i) in &spans {
        if let Some((fend, j)) = far {
            if start < fend && i != j {
                let older = if files[i].mtime < files[j].mtime { i } else { j };
                reused[older] = true;
            }
            if end > fend {
                far = Some((end, i));
            }
        } else {
            far = Some((end, i));
        }
    }
    for (i, r) in reused.into_iter().enumerate() {
        if r {
            files[i].state = State::Reused;
        }
    }
}

pub struct Recovered {
    /// Todo el contenido salió a ceros (típico de un SSD con TRIM: los datos ya no existen).
    pub zeros: bool,
    /// ¿El contenido corresponde a la extensión? (None = tipo no comprobable)
    pub check: Option<bool>,
}

/// Recupera un archivo en `dest`.
pub fn recover(fs: &Ntfs, d: &Deleted, dest: &Path, ctl: &Ctl) -> Result<Recovered, String> {
    let mut f = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut all_zero = true;
    let mut head: Vec<u8> = Vec::new();
    match &d.content {
        Content::Resident(v) => {
            all_zero = v.iter().all(|&b| b == 0);
            head = v[..v.len().min(1024)].to_vec();
            f.write_all(v).map_err(|e| e.to_string())?;
        }
        Content::Runs(runs) => {
            let mut left = d.size;
            let chunk = ((4u64 << 20) / fs.cluster).max(1);
            for run in runs {
                if left == 0 {
                    break;
                }
                let mut done = 0u64;
                while done < run.len && left > 0 {
                    if ctl.cancelled() {
                        return Err("cancelado".into());
                    }
                    let n = chunk.min(run.len - done);
                    let bytes = (n * fs.cluster).min(left) as usize;
                    let data = match run.lcn {
                        Some(l) => fs.read_clusters(l + done, n).map_err(|e| e.to_string())?,
                        None => vec![0u8; bytes],
                    };
                    let part = &data[..bytes.min(data.len())];
                    if all_zero && part.iter().any(|&b| b != 0) {
                        all_zero = false;
                    }
                    if head.is_empty() {
                        head = part[..part.len().min(1024)].to_vec();
                    }
                    f.write_all(part).map_err(|e| e.to_string())?;
                    left -= part.len() as u64;
                    done += n;
                }
            }
        }
        Content::None => {
            if d.size > 0 {
                return Err("formato no compatible (comprimido, cifrado o muy fragmentado)".into());
            }
        }
    }
    let zeros = all_zero && d.size > 0;
    Ok(Recovered { zeros, check: if zeros { Some(false) } else { content_check(&d.name, &head) } })
}

/// ¿El contenido empieza como corresponde a su extensión?
/// Some(true) = coincide, Some(false) = no coincide (no es lo que dice ser), None = tipo no comprobable.
pub fn content_check(name: &str, head: &[u8]) -> Option<bool> {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    let starts = |m: &[u8]| head.len() >= m.len() && &head[..m.len()] == m;
    let ok = match ext.as_str() {
        "zip" | "docx" | "xlsx" | "pptx" | "jar" | "apk" | "odt" | "ods" | "odp" | "epub" | "xpi" => {
            starts(b"PK\x03\x04") || starts(b"PK\x05\x06") || starts(b"PK\x07\x08")
        }
        "rar" => starts(b"Rar!\x1A\x07"),
        "7z" => starts(&[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C]),
        "gz" | "tgz" => starts(&[0x1F, 0x8B]),
        "pdf" => head.len() >= 5 && head[..head.len().min(1024)].windows(5).any(|w| w == b"%PDF-"),
        "jpg" | "jpeg" => starts(&[0xFF, 0xD8, 0xFF]),
        "png" => starts(&[0x89, b'P', b'N', b'G']),
        "gif" => starts(b"GIF8"),
        "bmp" => starts(b"BM"),
        "webp" => starts(b"RIFF") && head.len() >= 12 && &head[8..12] == b"WEBP",
        "avi" | "wav" => starts(b"RIFF"),
        "mp4" | "mov" | "m4a" | "m4v" | "3gp" | "heic" => head.len() >= 8 && &head[4..8] == b"ftyp",
        "mkv" | "webm" => starts(&[0x1A, 0x45, 0xDF, 0xA3]),
        "mp3" => starts(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && head[1] & 0xE0 == 0xE0),
        "flac" => starts(b"fLaC"),
        "ogg" | "opus" => starts(b"OggS"),
        "exe" | "dll" | "sys" => starts(b"MZ"),
        "doc" | "xls" | "ppt" | "msg" => starts(&[0xD0, 0xCF, 0x11, 0xE0]),
        "iso" => return None,
        _ => return None,
    };
    if head.is_empty() {
        return Some(false);
    }
    Some(ok)
}

/// Nombre libre en la carpeta de destino (añade " (2)", " (3)"…).
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let clean: String = name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { '_' } else { c }).collect();
    let mut p = dir.join(&clean);
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{}", e)),
        _ => (clean.clone(), String::new()),
    };
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{} ({}){}", stem, i, ext));
        i += 1;
    }
    p
}

/// Convierte una fecha FILETIME de NTFS a texto.
pub fn filetime_str(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let secs = (ft / 10_000_000) as i64 - 11_644_473_600;
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contenido_y_reutilizado() {
        assert_eq!(content_check("a.zip", b"https://archive.org/x.zip"), Some(false));
        assert_eq!(content_check("a.zip", b"PK\x03\x04resto"), Some(true));
        assert_eq!(content_check("a.txt", b"hola"), None);
        let mk = |name: &str, lcn: u64, mtime: u64| Deleted {
            record: 0,
            name: name.into(),
            path: String::new(),
            size: 4096,
            mtime,
            content: Content::Runs(vec![Run { lcn: Some(lcn), len: 4 }]),
            state: State::Good,
            selected: false,
            check: None,
        };
        let mut v = vec![mk("viejo", 100, 1), mk("nuevo", 102, 2), mk("aparte", 500, 1)];
        mark_reused(&mut v);
        assert_eq!(v[0].state, State::Reused);
        assert_eq!(v[1].state, State::Good);
        assert_eq!(v[2].state, State::Good);
    }

    #[test]
    fn tramos() {
        // 0x21: 1 byte de longitud (0x18), 2 de desplazamiento (0x5634) ; luego uno negativo.
        let runs = decode_runs(&[0x21, 0x18, 0x34, 0x56, 0x11, 0x10, 0xF0, 0x01, 0x08, 0x00]);
        assert_eq!(runs[0], Run { lcn: Some(0x5634), len: 0x18 });
        assert_eq!(runs[1], Run { lcn: Some(0x5634 - 0x10), len: 0x10 });
        assert_eq!(runs[2], Run { lcn: None, len: 8 });
    }

    #[test]
    fn registro_sintetico() {
        // Registro de 1024 bytes con $FILE_NAME y $DATA residente.
        let mut r = vec![0u8; 1024];
        r[0..4].copy_from_slice(b"FILE");
        r[4..6].copy_from_slice(&0x30u16.to_le_bytes()); // offset USA
        r[6..8].copy_from_slice(&3u16.to_le_bytes()); // USN + 2 sectores
        r[0x14..0x16].copy_from_slice(&0x38u16.to_le_bytes());
        r[0x16..0x18].copy_from_slice(&0u16.to_le_bytes()); // borrado
        r[0x30..0x32].copy_from_slice(&[0xAB, 0xCD]); // USN
        r[0x32..0x34].copy_from_slice(&[0x11, 0x22]);
        r[0x34..0x36].copy_from_slice(&[0x33, 0x44]);
        let mut pos = 0x38;
        // $FILE_NAME
        let name: Vec<u16> = "hola.txt".encode_utf16().collect();
        let vlen = 0x42 + name.len() * 2;
        let alen = (0x18 + vlen + 7) / 8 * 8;
        r[pos..pos + 4].copy_from_slice(&0x30u32.to_le_bytes());
        r[pos + 4..pos + 8].copy_from_slice(&(alen as u32).to_le_bytes());
        r[pos + 0x10..pos + 0x14].copy_from_slice(&(vlen as u32).to_le_bytes());
        r[pos + 0x14..pos + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
        let v = pos + 0x18;
        r[v..v + 8].copy_from_slice(&5u64.to_le_bytes());
        r[v + 0x40] = name.len() as u8;
        r[v + 0x41] = 1;
        for (k, c) in name.iter().enumerate() {
            r[v + 0x42 + k * 2..v + 0x44 + k * 2].copy_from_slice(&c.to_le_bytes());
        }
        pos += alen;
        // $DATA residente "abc"
        r[pos..pos + 4].copy_from_slice(&0x80u32.to_le_bytes());
        r[pos + 4..pos + 8].copy_from_slice(&0x20u32.to_le_bytes());
        r[pos + 0x10..pos + 0x14].copy_from_slice(&3u32.to_le_bytes());
        r[pos + 0x14..pos + 0x16].copy_from_slice(&0x18u16.to_le_bytes());
        r[pos + 0x18..pos + 0x1B].copy_from_slice(b"abc");
        pos += 0x20;
        r[pos..pos + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        r[0x18..0x1C].copy_from_slice(&((pos + 8) as u32).to_le_bytes());
        // Los finales de sector llevan el USN (lo que hay en disco antes del fixup).
        r[0x1FE..0x200].copy_from_slice(&[0xAB, 0xCD]);
        r[0x3FE..0x400].copy_from_slice(&[0xAB, 0xCD]);
        assert!(apply_fixup(&mut r));
        assert_eq!(&r[0x1FE..0x200], &[0x11, 0x22]);
        let rec = parse_record(&r).unwrap();
        assert!(!rec.in_use);
        assert_eq!(rec.name, Some((5, "hola.txt".into())));
        match rec.data {
            Some(DataAttr::Resident(v)) => assert_eq!(v, b"abc"),
            _ => panic!("sin datos"),
        }
    }
}
