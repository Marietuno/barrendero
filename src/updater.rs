// Actualizador de programas usando winget (incluido en Windows): sin anuncios ni cuentas.
use crate::util::*;

#[derive(Clone, Debug)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub current: String,
    pub available: String,
    pub selected: bool,
}

fn winget(args: &[&str]) -> Result<(bool, String), String> {
    let out = hidden("winget")
        .args(args)
        .output()
        .map_err(|e| format!("No se pudo ejecutar winget (¿está instalado el «Instalador de aplicación» de la Tienda?): {}", e))?;
    let mut text = decode_oem(&out.stdout);
    text.push_str(&decode_oem(&out.stderr));
    Ok((out.status.success(), text))
}

/// Interpreta la tabla de texto de «winget upgrade» usando las posiciones de las columnas de la cabecera.
pub fn parse_table(text: &str) -> Vec<Upgrade> {
    // winget dibuja una animación con '\r': nos quedamos con lo último de cada línea.
    let lines: Vec<Vec<char>> = text.lines().map(|l| l.rsplit('\r').next().unwrap_or("").chars().collect()).collect();
    let mut out = Vec::new();
    let Some(sep) = lines.iter().position(|l| l.len() > 10 && l.iter().all(|&c| c == '-' || c == '─')) else {
        return out;
    };
    if sep == 0 {
        return out;
    }
    let header = &lines[sep - 1];
    let mut starts: Vec<usize> = Vec::new();
    for (i, &c) in header.iter().enumerate() {
        if c != ' ' && (i == 0 || header[i - 1] == ' ') {
            starts.push(i);
        }
    }
    if starts.len() < 4 {
        return out;
    }
    let field = |l: &Vec<char>, k: usize| -> String {
        let a = starts[k].min(l.len());
        let b = if k + 1 < starts.len() { starts[k + 1].min(l.len()) } else { l.len() };
        l[a..b].iter().collect::<String>().trim().to_string()
    };
    for l in &lines[sep + 1..] {
        if l.iter().all(|c| c.is_whitespace()) {
            break; // fin de la tabla (lo que sigue son avisos)
        }
        if l.len() < starts[3] {
            continue;
        }
        let id = field(l, 1);
        if id.is_empty() || id.contains(' ') {
            continue;
        }
        out.push(Upgrade { name: field(l, 0), id, current: field(l, 2), available: field(l, 3), selected: true });
    }
    out
}

pub fn list() -> Result<Vec<Upgrade>, String> {
    let (_, text) = winget(&["upgrade", "--include-unknown", "--accept-source-agreements", "--disable-interactivity"])?;
    Ok(parse_table(&text))
}

/// Tiempo máximo por programa: algunos instaladores se quedan esperando para siempre.
pub const MAX_MINUTES: u64 = 15;

/// Cierra winget y todo lo que haya lanzado (instaladores incluidos).
fn kill_tree(pid: u32) {
    let _ = run("taskkill", &["/F", "/T", "/PID", &pid.to_string()]);
}

/// Actualiza un programa. Se puede cancelar y tiene un tiempo máximo, para que un instalador
/// colgado no bloquee el resto de la cola.
pub fn upgrade(id: &str, label: &str, ctl: &crate::jobs::Ctl) -> Result<(), String> {
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    // La salida va a un archivo: con tuberías, si nadie las lee, winget puede quedarse bloqueado.
    let log = std::env::temp_dir().join(format!("limpiador_winget_{}.txt", std::process::id()));
    let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let file2 = file.try_clone().map_err(|e| e.to_string())?;
    let mut child = hidden("winget")
        .args([
            "upgrade",
            "--id",
            id,
            "--exact",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(file2))
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar winget: {}", e))?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        let secs = start.elapsed().as_secs();
        if ctl.cancelled() {
            kill_tree(child.id());
            let _ = child.wait();
            return Err("cancelado".into());
        }
        if secs >= MAX_MINUTES * 60 {
            kill_tree(child.id());
            let _ = child.wait();
            break None;
        }
        ctl.text(format!("{} — lleva {} min {:02} s", label, secs / 60, secs % 60));
        std::thread::sleep(Duration::from_millis(500));
    };
    let text = std::fs::read(&log).map(|b| decode_oem(&b)).unwrap_or_default();
    let _ = std::fs::remove_file(&log);
    let Some(status) = status else {
        return Err(format!(
            "el instalador se quedó colgado más de {} minutos y se ha cerrado (actualízalo a mano desde su web o su programa)",
            MAX_MINUTES
        ));
    };
    if status.success() {
        Ok(())
    } else {
        let last = text
            .lines()
            .map(|l| l.rsplit('\r').next().unwrap_or("").trim().to_string())
            .filter(|l| l.len() > 3 && !l.chars().all(|c| "-\\|/ █▒".contains(c)))
            .last()
            .unwrap_or_else(|| "error desconocido".into());
        Err(last)
    }
}
