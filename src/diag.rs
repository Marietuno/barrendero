// Diagnóstico de un disco: salud, y por qué puede ir lento (con su arreglo cuando lo hay).
use serde::Deserialize;

use crate::bench::BenchResult;
use crate::disks::Disk;
use crate::util::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Info,
    Warn,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    Optimize(char),
    CheckRepair(char),
    EnableTrim,
    PowerBalanced,
    FreeSpace,
}

impl Fix {
    pub fn label(&self) -> &'static str {
        match self {
            Fix::Optimize(_) => "Optimizar ahora",
            Fix::CheckRepair(_) => "Buscar y marcar sectores dañados",
            Fix::EnableTrim => "Activar TRIM",
            Fix::PowerBalanced => "Usar plan Equilibrado",
            Fix::FreeSpace => "Ir a Limpieza",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub level: Level,
    pub title: String,
    pub detail: String,
    pub fix: Option<Fix>,
}

fn f(level: Level, title: impl Into<String>, detail: impl Into<String>, fix: Option<Fix>) -> Finding {
    Finding { level, title: title.into(), detail: detail.into(), fix }
}

#[derive(Deserialize)]
struct Frag {
    #[serde(rename = "Pct", default)]
    pct: u32,
    #[serde(rename = "Rec", default)]
    rec: bool,
}

fn fragmentation(letter: char) -> Option<(u32, bool)> {
    let v: Vec<Frag> = powershell_json(&format!(
        "$v = Get-CimInstance Win32_Volume -Filter \"DriveLetter='{}:'\"; $a = $v | Invoke-CimMethod -MethodName DefragAnalysis; \
         ConvertTo-Json -InputObject @([pscustomobject]@{{ Pct=[int]$a.DefragAnalysis.FilePercentFragmentation; Rec=[bool]$a.DefragRecommended }}) -Compress",
        letter
    ))
    .ok()?;
    v.first().map(|x| (x.pct, x.rec))
}

fn trim_disabled() -> Option<bool> {
    let out = run("fsutil", &["behavior", "query", "DisableDeleteNotify"]).ok()?;
    let line = out.lines().find(|l| l.contains("NTFS"))?;
    let digit = line.chars().find(|c| c.is_ascii_digit())?;
    Some(digit == '1')
}

fn power_saver() -> bool {
    run("powercfg", &["/getactivescheme"])
        .map(|s| s.to_lowercase().contains("a1841308-3d38-4253-90c8-1a9ab7a5d6b8"))
        .unwrap_or(false)
}

/// Revisa el disco y sus volúmenes. `bench` (opcional) añade el análisis de velocidad.
pub fn diagnose(d: &Disk, bench: Option<(char, BenchResult)>) -> Vec<Finding> {
    let mut v = Vec::new();
    let ssd = d.media == "SSD" || d.bus == "NVMe";
    // --- Salud ---
    match d.health.as_str() {
        "Healthy" => v.push(f(Level::Ok, "Salud del disco: buena", "El propio disco (SMART) no informa de problemas.", None)),
        "Warning" => v.push(f(Level::Warn, "El disco avisa de problemas", "SMART indica degradación. Haz una copia de seguridad de lo importante cuanto antes.", None)),
        "Unhealthy" => v.push(f(Level::Bad, "El disco está fallando", "SMART indica que el disco puede dejar de funcionar. Copia tus datos YA a otro disco.", None)),
        _ => v.push(f(Level::Info, "Salud desconocida", "Este disco (o su adaptador USB) no informa del estado SMART.", None)),
    }
    let errs = d.read_err.unwrap_or(0) + d.write_err.unwrap_or(0);
    {
        if errs > 0 {
            v.push(f(
                Level::Warn,
                format!("{} errores de lectura/escritura registrados", errs),
                "El disco ha tenido errores. Pasa el test de superficie y, si aparecen sectores dañados, márcalos con «Buscar y marcar sectores dañados».",
                d.letters().first().map(|l| Fix::CheckRepair(*l)),
            ));
        }
    }
    if let Some(t) = d.temp {
        let limit = if ssd { 70 } else { 55 };
        if t >= limit {
            v.push(f(
                Level::Warn,
                format!("Temperatura alta: {} °C", t),
                "Con tanto calor el disco baja su velocidad para protegerse. Revisa la ventilación (o el disipador del SSD).",
                None,
            ));
        } else {
            v.push(f(Level::Ok, format!("Temperatura correcta: {} °C", t), "", None));
        }
    }
    if let Some(w) = d.wear {
        if w >= 80 {
            v.push(f(Level::Warn, format!("Desgaste del SSD: {}%", w), "Se acerca al final de su vida útil prevista. Plantéate cambiarlo y haz copias.", None));
        } else if ssd {
            v.push(f(Level::Ok, format!("Desgaste del SSD: {}%", w), "", None));
        }
    }
    // --- Volúmenes ---
    for p in d.parts.iter().filter(|p| p.letter_char().is_some() && p.size > 0) {
        let l = p.letter_char().unwrap();
        let used = 1.0 - p.free as f64 / p.size as f64;
        if used > 0.9 {
            v.push(f(
                Level::Warn,
                format!("{}: casi lleno ({:.0}% usado, {} libres)", l, used * 100.0, fmt_size(p.free)),
                if ssd {
                    "Un SSD casi lleno escribe mucho más lento. Deja al menos un 10-15% libre."
                } else {
                    "Con poco espacio los archivos se fragmentan más y Windows va más lento."
                },
                Some(Fix::FreeSpace),
            ));
        }
        if !ssd && p.fs == "NTFS" && is_admin() {
            if let Some((pct, rec)) = fragmentation(l) {
                if rec || pct >= 10 {
                    v.push(f(
                        Level::Warn,
                        format!("{}: fragmentado al {}%", l, pct),
                        "En un disco duro, los archivos troceados obligan al cabezal a saltar y todo va más lento. Desfragmentar lo soluciona.",
                        Some(Fix::Optimize(l)),
                    ));
                } else {
                    v.push(f(Level::Ok, format!("{}: fragmentación baja ({}%)", l, pct), "", None));
                }
            }
        }
    }
    if ssd {
        match trim_disabled() {
            Some(true) => v.push(f(
                Level::Warn,
                "TRIM está desactivado",
                "Sin TRIM el SSD se vuelve más lento con el tiempo al escribir.",
                Some(Fix::EnableTrim),
            )),
            Some(false) => v.push(f(Level::Ok, "TRIM activado", "", None)),
            None => {}
        }
    }
    if power_saver() {
        v.push(f(
            Level::Warn,
            "Plan de energía «Ahorro de energía»",
            "Este plan limita el rendimiento de discos y procesador.",
            Some(Fix::PowerBalanced),
        ));
    }
    if d.bus == "USB" {
        v.push(f(
            Level::Info,
            "Disco conectado por USB",
            "Si va lento, comprueba que está en un puerto USB 3 (azul o marcado SS) y que el cable es USB 3. En USB 2 no pasa de unos 35-40 MB/s.",
            None,
        ));
    }
    // --- Velocidad medida ---
    if let Some((l, b)) = bench {
        let expected = crate::bench::expected_read(&d.media, &d.bus) * 1_000_000.0;
        let ratio = b.seq_read / expected;
        if ratio < 0.5 {
            v.push(f(
                Level::Warn,
                format!("{}: lectura lenta ({} — se esperaba más de {})", l, BenchResult::mbs(b.seq_read), BenchResult::mbs(expected)),
                "Revisa los avisos de arriba (calor, espacio, fragmentación, conexión). Si todo está bien y sigue lento, puede ser el propio disco: pasa el test de superficie.",
                None,
            ));
        } else {
            v.push(f(Level::Ok, format!("{}: velocidad normal (lectura {})", l, BenchResult::mbs(b.seq_read)), "", None));
        }
    }
    v.sort_by(|a, b| b.level.cmp(&a.level));
    v
}

pub fn apply(fix: &Fix) -> Result<String, String> {
    match fix {
        Fix::Optimize(l) => {
            if admin_console(&format!("defrag {}: /O /U /V", l)) {
                Ok("Optimizando en una ventana aparte (puede tardar).".into())
            } else {
                Err("No se concedieron permisos de administrador".into())
            }
        }
        Fix::CheckRepair(l) => {
            if admin_console(&format!("chkdsk {}: /r", l)) {
                Ok("Revisando sectores en una ventana aparte. Si es la unidad de Windows, te pedirá hacerlo al reiniciar (responde S).".into())
            } else {
                Err("No se concedieron permisos de administrador".into())
            }
        }
        Fix::EnableTrim => run("fsutil", &["behavior", "set", "DisableDeleteNotify", "0"]).map(|_| "TRIM activado.".into()),
        Fix::PowerBalanced => {
            run("powercfg", &["/setactive", "381b4222-f694-41f0-9685-ff5bb260df2e"]).map(|_| "Plan Equilibrado activado.".into())
        }
        Fix::FreeSpace => Ok(String::new()),
    }
}
