// Cookies a conservar: borra las cookies de los navegadores salvo las de las webs elegidas.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

fn table(firefox: bool) -> (&'static str, &'static str) {
    if firefox {
        ("moz_cookies", "host")
    } else {
        ("cookies", "host_key")
    }
}

fn norm(d: &str) -> String {
    let d = d.trim().to_lowercase();
    let d = d.trim_start_matches("https://").trim_start_matches("http://");
    let d = d.split('/').next().unwrap_or("");
    d.trim_start_matches('.').trim_start_matches("www.").to_string()
}

/// ¿Se conserva una cookie de este servidor? (vale el dominio y sus subdominios)
pub fn kept(host: &str, keep: &[String]) -> bool {
    let h = host.trim_start_matches('.').to_lowercase();
    keep.iter().map(|k| norm(k)).filter(|k| !k.is_empty()).any(|k| h == k || h.ends_with(&format!(".{}", k)))
}

/// Dominio "principal" (google.com para mail.google.com; bbva.es; algo.co.uk).
pub fn base_domain(host: &str) -> String {
    let h = host.trim_start_matches('.').to_lowercase();
    let parts: Vec<&str> = h.split('.').collect();
    if parts.len() <= 2 {
        return h;
    }
    let n = parts.len();
    let second = parts[n - 2];
    let take = if parts[n - 1].len() == 2 && ["co", "com", "org", "net", "gob", "edu", "ac"].contains(&second) { 3 } else { 2 };
    parts[n.saturating_sub(take)..].join(".")
}

/// Copia temporal para poder leer aunque el navegador esté abierto.
fn temp_copy(db: &Path) -> Result<PathBuf, String> {
    let dst = std::env::temp_dir().join(format!(
        "limpiador_cookies_{}_{}.sqlite",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    std::fs::copy(db, &dst).map_err(|e| e.to_string())?;
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    if wal.is_file() {
        let _ = std::fs::copy(&wal, format!("{}-wal", dst.display()));
    }
    Ok(dst)
}

fn remove_copy(p: &Path) {
    let _ = std::fs::remove_file(p);
    let _ = std::fs::remove_file(format!("{}-wal", p.display()));
    let _ = std::fs::remove_file(format!("{}-shm", p.display()));
}

/// Servidores con cookies y cuántas tiene cada uno.
pub fn hosts(db: &Path, firefox: bool) -> Result<Vec<(String, u64)>, String> {
    let copy = temp_copy(db)?;
    let res = (|| -> rusqlite::Result<Vec<(String, u64)>> {
        let conn = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let (t, c) = table(firefox);
        let mut st = conn.prepare(&format!("SELECT {c}, COUNT(*) FROM {t} GROUP BY {c}"))?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))?;
        rows.collect()
    })();
    remove_copy(&copy);
    res.map_err(|e| e.to_string())
}

/// Borra todas las cookies menos las conservadas. Devuelve cuántas se borraron.
pub fn delete_except(db: &Path, firefox: bool, keep: &[String]) -> Result<u64, String> {
    let run = || -> rusqlite::Result<u64> {
        let mut conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        let (t, c) = table(firefox);
        let all: Vec<String> = {
            let mut st = conn.prepare(&format!("SELECT DISTINCT {c} FROM {t}"))?;
            let rows = st.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()?
        };
        let tx = conn.transaction()?;
        let mut n = 0u64;
        for h in all.iter().filter(|h| !kept(h, keep)) {
            n += tx.execute(&format!("DELETE FROM {t} WHERE {c} = ?1"), [h])? as u64;
        }
        tx.commit()?;
        let _ = conn.execute_batch("VACUUM");
        Ok(n)
    };
    run().map_err(|e| e.to_string())
}

/// Dominios con cookies en todos los navegadores (para elegir cuáles conservar).
pub fn all_domains(dbs: &[(PathBuf, bool)]) -> Vec<(String, u64)> {
    let mut m: BTreeMap<String, u64> = BTreeMap::new();
    for (db, ff) in dbs {
        if let Ok(hs) = hosts(db, *ff) {
            for (h, n) in hs {
                *m.entry(base_domain(&h)).or_default() += n;
            }
        }
    }
    let mut v: Vec<(String, u64)> = m.into_iter().filter(|(d, _)| !d.is_empty()).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}
