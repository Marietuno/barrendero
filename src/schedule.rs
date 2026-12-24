// Limpieza automática programada con el Programador de tareas de Windows.
use crate::util::*;

pub const TASK_NAME: &str = "Barrendero\\Limpieza automatica";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Logon,
}

pub const DAYS: [(&str, &str); 7] = [
    ("MON", "Lunes"),
    ("TUE", "Martes"),
    ("WED", "Miércoles"),
    ("THU", "Jueves"),
    ("FRI", "Viernes"),
    ("SAT", "Sábado"),
    ("SUN", "Domingo"),
];

pub fn exists() -> bool {
    run("schtasks", &["/Query", "/TN", TASK_NAME]).is_ok()
}

pub fn info() -> Option<String> {
    let out = run("schtasks", &["/Query", "/TN", TASK_NAME, "/FO", "LIST"]).ok()?;
    let lines: Vec<String> = out
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("Carpeta") && !l.starts_with("Folder") && !l.starts_with("===="))
        .collect();
    Some(lines.join("\n"))
}

pub fn create(freq: Freq, time: &str, day: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let tr = format!("\"{}\" --auto", exe.display());
    let mut args: Vec<String> = vec!["/Create".into(), "/F".into(), "/TN".into(), TASK_NAME.into(), "/TR".into(), tr];
    match freq {
        Freq::Daily => args.extend(["/SC".into(), "DAILY".into(), "/ST".into(), time.into()]),
        Freq::Weekly => args.extend(["/SC".into(), "WEEKLY".into(), "/D".into(), day.into(), "/ST".into(), time.into()]),
        Freq::Logon => args.extend(["/SC".into(), "ONLOGON".into(), "/DELAY".into(), "0005:00".into()]),
    }
    if is_admin() {
        args.extend(["/RL".into(), "HIGHEST".into()]);
    }
    let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    run("schtasks", &refs).map(|_| ())
}

pub fn delete() -> Result<(), String> {
    run("schtasks", &["/Delete", "/F", "/TN", TASK_NAME]).map(|_| ())
}
