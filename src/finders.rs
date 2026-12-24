// Buscadores: archivos duplicados, carpetas vacías y accesos directos rotos.
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;
use walkdir::WalkDir;
use xxhash_rust::xxh3::{xxh3_128, Xxh3};

use crate::jobs::Ctl;
use crate::util::*;

// ---------------- Duplicados ----------------

#[derive(Clone)]
pub struct DupFile {
    pub path: PathBuf,
    pub modified: SystemTime,
    pub selected: bool,
}

#[derive(Clone)]
pub struct DupGroup {
    pub size: u64,
    pub files: Vec<DupFile>,
}

fn skip_dir(p: &Path) -> bool {
    let s = p.to_string_lossy().to_lowercase();
    s.contains("\\$recycle.bin") || s.contains("\\system volume information") || s.starts_with(&windir().to_string_lossy().to_lowercase())
}

fn partial_hash(p: &Path) -> Option<u128> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    Some(xxh3_128(&buf[..n]))
}

fn full_hash(p: &Path, ctl: &Ctl) -> Option<u128> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut h = Xxh3::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if ctl.cancelled() {
            return None;
        }
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.digest128())
}

pub fn find_duplicates(folders: &[PathBuf], min_size: u64, by_content: bool, ctl: &Ctl) -> Vec<DupGroup> {
    // 1) Agrupar por tamaño (y nombre si no se compara el contenido).
    let mut by_key: HashMap<(u64, String), Vec<(PathBuf, SystemTime)>> = HashMap::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut count = 0u64;
    for root in folders {
        let it = WalkDir::new(root).follow_links(false).into_iter().filter_entry(|e| !skip_dir(e.path()));
        for e in it.filter_map(|e| e.ok()) {
            if ctl.cancelled() {
                return Vec::new();
            }
            if !e.file_type().is_file() {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.len() < min_size.max(1) {
                continue;
            }
            if !seen.insert(e.path().to_path_buf()) {
                continue;
            }
            let name = if by_content { String::new() } else { e.file_name().to_string_lossy().to_lowercase() };
            by_key
                .entry((m.len(), name))
                .or_default()
                .push((e.path().to_path_buf(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            count += 1;
            if count % 2000 == 0 {
                ctl.set(format!("Buscando archivos… {}", fmt_num(count)), 0.0);
            }
        }
    }
    let candidates: Vec<((u64, String), Vec<(PathBuf, SystemTime)>)> = by_key.into_iter().filter(|(_, v)| v.len() > 1).collect();
    let mut groups: Vec<DupGroup> = Vec::new();
    if !by_content {
        for ((size, _), files) in candidates {
            groups.push(DupGroup {
                size,
                files: files.into_iter().map(|(path, modified)| DupFile { path, modified, selected: false }).collect(),
            });
        }
    } else {
        // 2) Comparar el principio del archivo y 3) el contenido completo.
        let n = candidates.len().max(1);
        for (i, ((size, _), files)) in candidates.into_iter().enumerate() {
            if ctl.cancelled() {
                return Vec::new();
            }
            ctl.set(format!("Comparando contenido… grupo {} de {}", i + 1, n), i as f32 / n as f32);
            let mut by_partial: HashMap<u128, Vec<(PathBuf, SystemTime)>> = HashMap::new();
            for f in files {
                if let Some(h) = partial_hash(&f.0) {
                    by_partial.entry(h).or_default().push(f);
                }
            }
            for (_, fs) in by_partial.into_iter().filter(|(_, v)| v.len() > 1) {
                let mut by_full: HashMap<u128, Vec<(PathBuf, SystemTime)>> = HashMap::new();
                if size <= 64 * 1024 {
                    by_full.insert(0, fs);
                } else {
                    for f in fs {
                        if let Some(h) = full_hash(&f.0, ctl) {
                            by_full.entry(h).or_default().push(f);
                        }
                    }
                }
                for (_, same) in by_full.into_iter().filter(|(_, v)| v.len() > 1) {
                    groups.push(DupGroup {
                        size,
                        files: same.into_iter().map(|(path, modified)| DupFile { path, modified, selected: false }).collect(),
                    });
                }
            }
        }
    }
    for g in groups.iter_mut() {
        g.files.sort_by_key(|f| f.modified);
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.size * (g.files.len() as u64 - 1)));
    groups
}

// ---------------- Carpetas vacías ----------------

pub fn find_empty_dirs(root: &Path, ctl: &Ctl) -> Vec<PathBuf> {
    let mut nonempty: HashSet<PathBuf> = HashSet::new();
    let mut empties = Vec::new();
    let mut empty_set: HashSet<PathBuf> = HashSet::new();
    let mut n = 0u64;
    for e in WalkDir::new(root).follow_links(false).min_depth(1).contents_first(true).into_iter() {
        if ctl.cancelled() {
            return Vec::new();
        }
        let Ok(e) = e else {
            // Si no se puede leer algo, se considera que su carpeta tiene contenido.
            continue;
        };
        let p = e.path();
        let parent = p.parent().map(|x| x.to_path_buf());
        if e.file_type().is_dir() && !e.path_is_symlink() {
            if nonempty.remove(p) {
                if let Some(par) = parent {
                    nonempty.insert(par);
                }
            } else {
                // Comprobación final: que de verdad esté vacía (puede haber archivos ilegibles).
                let really_empty = std::fs::read_dir(p).map(|mut rd| rd.all(|x| {
                    x.map(|x| x.file_type().map(|t| t.is_dir()).unwrap_or(false) && empty_set.contains(&x.path())).unwrap_or(false)
                })).unwrap_or(false);
                if really_empty {
                    empties.push(p.to_path_buf());
                    empty_set.insert(p.to_path_buf());
                } else if let Some(par) = parent {
                    nonempty.insert(par);
                }
            }
        } else if let Some(par) = parent {
            nonempty.insert(par);
        }
        n += 1;
        if n % 3000 == 0 {
            ctl.text(format!("Revisando… {} elementos", fmt_num(n)));
        }
    }
    empties
}

// ---------------- Accesos directos rotos ----------------

#[derive(Deserialize, Clone)]
pub struct BrokenLink {
    #[serde(rename = "Link", default)]
    pub link: String,
    #[serde(rename = "Target", default)]
    pub target: String,
    #[serde(skip)]
    pub selected: bool,
}

pub fn find_broken_shortcuts() -> Result<Vec<BrokenLink>, String> {
    let mut v: Vec<BrokenLink> = powershell_json(
        "$sh = New-Object -ComObject WScript.Shell; \
         $dirs = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('CommonDesktopDirectory'), \
         [Environment]::GetFolderPath('StartMenu'), [Environment]::GetFolderPath('CommonStartMenu'), \
         (Join-Path $env:APPDATA 'Microsoft\\Internet Explorer\\Quick Launch')); \
         $r = foreach($d in $dirs){ if($d -and (Test-Path -LiteralPath $d)){ \
           Get-ChildItem -LiteralPath $d -Recurse -Filter *.lnk -ErrorAction SilentlyContinue | ForEach-Object { \
             $t = ''; try { $t = $sh.CreateShortcut($_.FullName).TargetPath } catch {}; \
             if($t -and ($t -match '^[A-Za-z]:\\\\') -and (Test-Path -LiteralPath $t.Substring(0,3)) -and -not (Test-Path -LiteralPath $t)){ \
               [pscustomobject]@{ Link=$_.FullName; Target=$t } } } } }; \
         ConvertTo-Json -InputObject @($r) -Compress",
    )?;
    for l in v.iter_mut() {
        l.selected = true;
    }
    Ok(v)
}
