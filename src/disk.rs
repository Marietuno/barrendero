// Analizador de disco: tamaño por carpetas, archivos más grandes y tipos de archivo.
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;


use crate::jobs::Ctl;
use crate::util::fmt_num;

pub const CATEGORIES: [&str; 8] = ["Vídeo", "Imágenes", "Música", "Documentos", "Comprimidos", "Programas", "Juegos y datos", "Otros"];

pub fn category(p: &Path) -> usize {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match e.as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" | "ts" | "m2ts" | "3gp" => 0,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "raw" | "cr2" | "nef" | "svg" | "ico" | "psd" => 1,
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" => 2,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "txt" | "rtf" | "csv" | "md" | "epub" => 3,
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" | "zst" => 4,
        "exe" | "dll" | "msi" | "sys" | "bat" | "cmd" | "ps1" | "msix" | "appx" => 5,
        "pak" | "bin" | "dat" | "vpk" | "bundle" | "assets" | "ucas" | "utoc" | "arc" | "bsa" | "forge" | "big" | "wad" | "rpf" => 6,
        _ => 7,
    }
}

#[derive(Default, Clone, Copy)]
pub struct DirNode {
    pub size: u64,
    pub files: u64,
}

#[derive(Default)]
pub struct DiskReport {
    pub root: PathBuf,
    pub dirs: HashMap<PathBuf, DirNode>,
    pub children: HashMap<PathBuf, Vec<PathBuf>>,
    /// Archivos sueltos de cada carpeta que son grandes (para mostrarlos junto a las subcarpetas).
    pub largest: Vec<(PathBuf, u64)>,
    pub cats: [(u64, u64); 8],
    pub total: u64,
    pub files: u64,
    pub cancelled: bool,
}

struct Partial {
    dirs: HashMap<PathBuf, DirNode>,
    heap: BinaryHeap<Reverse<(u64, PathBuf)>>,
    cats: [(u64, u64); 8],
}

const TOP: usize = 300;

/// Cola de carpetas pendientes compartida por todos los hilos (cualquier hilo puede
/// coger cualquier subcarpeta, así ninguno se queda solo con la carpeta más grande).
struct WorkQueue {
    dirs: Mutex<Vec<PathBuf>>,
    busy: AtomicU64,
}

fn add_file(part: &mut Partial, dir: &Path, path: PathBuf, len: u64) {
    let n = part.dirs.entry(dir.to_path_buf()).or_default();
    n.size += len;
    n.files += 1;
    let c = category(&path);
    part.cats[c].0 += len;
    part.cats[c].1 += 1;
    if part.heap.len() < TOP {
        part.heap.push(Reverse((len, path)));
    } else if part.heap.peek().map(|Reverse((s, _))| len > *s).unwrap_or(false) {
        part.heap.pop();
        part.heap.push(Reverse((len, path)));
    }
}

fn worker(q: &WorkQueue, counter: &AtomicU64, ctl: &Ctl) -> (Partial, bool) {
    let mut part = Partial { dirs: HashMap::new(), heap: BinaryHeap::new(), cats: Default::default() };
    loop {
        if ctl.cancelled() {
            return (part, false);
        }
        // Coger una carpeta y marcarse como ocupado en la misma operación.
        let next = {
            let mut g = q.dirs.lock().unwrap();
            let d = g.pop();
            if d.is_some() {
                q.busy.fetch_add(1, Ordering::SeqCst);
            }
            d
        };
        let Some(dir) = next else {
            if q.busy.load(Ordering::SeqCst) == 0 && q.dirs.lock().map(|g| g.is_empty()).unwrap_or(true) {
                return (part, true);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            continue;
        };
        part.dirs.entry(dir.clone()).or_default();
        let mut found = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    found.push(e.path());
                } else {
                    // En Windows los metadatos vienen con el listado: no cuesta una llamada extra.
                    let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                    add_file(&mut part, &dir, e.path(), len);
                    let c = counter.fetch_add(1, Ordering::Relaxed) + 1;
                    if c % 5000 == 0 {
                        ctl.text(format!("Analizando… {} archivos", fmt_num(c)));
                    }
                }
            }
        }
        if !found.is_empty() {
            q.dirs.lock().unwrap().extend(found);
        }
        q.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn analyze(root: PathBuf, ctl: &Ctl) -> DiskReport {
    ctl.text("Analizando…");
    let counter = AtomicU64::new(0);
    let q = WorkQueue { dirs: Mutex::new(vec![root.clone()]), busy: AtomicU64::new(0) };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(2, 12);
    let mut parts: Vec<Partial> = Vec::new();
    let mut cancelled = false;
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads).map(|_| s.spawn(|| worker(&q, &counter, ctl))).collect();
        for h in handles {
            if let Ok((p, ok)) = h.join() {
                parts.push(p);
                cancelled |= !ok;
            }
        }
    });
    let base = Partial { dirs: HashMap::new(), heap: BinaryHeap::new(), cats: Default::default() };
    ctl.text("Calculando tamaños…");
    let mut rep = DiskReport { root: root.clone(), cancelled, ..Default::default() };
    let mut heap = base.heap;
    rep.dirs = base.dirs;
    rep.cats = base.cats;
    for p in parts {
        for (k, v) in p.dirs {
            let e = rep.dirs.entry(k).or_default();
            e.size += v.size;
            e.files += v.files;
        }
        for i in 0..8 {
            rep.cats[i].0 += p.cats[i].0;
            rep.cats[i].1 += p.cats[i].1;
        }
        for Reverse(x) in p.heap {
            heap.push(Reverse(x));
            if heap.len() > TOP {
                heap.pop();
            }
        }
    }
    // Suma los tamaños de abajo hacia arriba.
    let mut keys: Vec<PathBuf> = rep.dirs.keys().cloned().collect();
    keys.sort_by_key(|k| Reverse(k.components().count()));
    for k in &keys {
        if *k == root {
            continue;
        }
        let Some(parent) = k.parent() else { continue };
        let node = rep.dirs[k];
        let pn = rep.dirs.entry(parent.to_path_buf()).or_default();
        pn.size += node.size;
        pn.files += node.files;
        rep.children.entry(parent.to_path_buf()).or_default().push(k.clone());
    }
    let sizes: HashMap<PathBuf, u64> = rep.dirs.iter().map(|(k, v)| (k.clone(), v.size)).collect();
    for v in rep.children.values_mut() {
        v.sort_by_key(|p| Reverse(sizes.get(p).copied().unwrap_or(0)));
    }
    let root_node = rep.dirs.get(&root).copied().unwrap_or_default();
    rep.total = root_node.size;
    rep.files = root_node.files;
    let mut largest: Vec<(PathBuf, u64)> = heap.into_iter().map(|Reverse((s, p))| (p, s)).collect();
    largest.sort_by_key(|x| Reverse(x.1));
    rep.largest = largest;
    rep
}
