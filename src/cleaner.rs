// Motor de limpieza: definición de elementos (Windows, navegadores, aplicaciones), análisis y borrado.
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use walkdir::WalkDir;
use winreg::enums::*;
use winreg::RegKey;

use crate::config::Config;
use crate::jobs::Ctl;
use crate::system;
use crate::util::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Windows,
    Navegadores,
    Aplicaciones,
    Personalizado,
}

impl Section {
    pub const ALL: [Section; 4] = [Section::Windows, Section::Navegadores, Section::Aplicaciones, Section::Personalizado];
    pub fn name(self) -> &'static str {
        match self {
            Section::Windows => "Windows",
            Section::Navegadores => "Navegadores",
            Section::Aplicaciones => "Aplicaciones",
            Section::Personalizado => "Carpetas personalizadas",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Filter {
    All,
    Ext(Vec<String>),
    Prefix(Vec<String>),
}

impl Filter {
    fn matches(&self, p: &Path) -> bool {
        match self {
            Filter::All => true,
            Filter::Ext(v) => p
                .extension()
                .map(|e| {
                    let e = e.to_string_lossy().to_lowercase();
                    v.iter().any(|x| *x == e)
                })
                .unwrap_or(false),
            Filter::Prefix(v) => p
                .file_name()
                .map(|n| {
                    let n = n.to_string_lossy().to_lowercase();
                    v.iter().any(|x| n.starts_with(x.as_str()))
                })
                .unwrap_or(false),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Target {
    Dir { path: PathBuf, recursive: bool, filter: Filter, temp_age: bool, remove_dirs: bool },
    File(PathBuf),
    /// Base de datos de cookies (se borra entera o solo las cookies no conservadas).
    Cookies { db: PathBuf, firefox: bool },
    RecycleBin,
    Dns,
    Clipboard,
    EventLogs,
}

#[derive(Clone, Debug)]
pub struct CleanItem {
    pub id: String,
    pub section: Section,
    pub group: String,
    pub name: String,
    pub desc: String,
    pub default_on: bool,
    pub admin: bool,
    pub warning: Option<String>,
    pub processes: Vec<String>,
    pub targets: Vec<Target>,
    pub pre: Vec<Vec<String>>,
    pub post: Vec<Vec<String>>,
    /// Necesita liberar CBS.log (lo tiene abierto el servicio TrustedInstaller).
    pub cbs_log: bool,
}

const CBS_REBOOT_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending";

/// Windows tiene una actualización a medias esperando un reinicio.
pub fn servicing_reboot_pending() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(CBS_REBOOT_KEY).is_ok()
}

impl CleanItem {
    fn new(id: &str, section: Section, group: &str, name: &str, desc: &str) -> Self {
        Self {
            id: id.into(),
            section,
            group: group.into(),
            name: name.into(),
            desc: desc.into(),
            default_on: false,
            admin: false,
            warning: None,
            processes: Vec::new(),
            targets: Vec::new(),
            pre: Vec::new(),
            post: Vec::new(),
            cbs_log: false,
        }
    }
    fn on(mut self) -> Self {
        self.default_on = true;
        self
    }
    fn admin(mut self) -> Self {
        self.admin = true;
        self
    }
    fn warn(mut self, w: &str) -> Self {
        self.warning = Some(w.into());
        self
    }
    fn procs(mut self, p: &[&str]) -> Self {
        self.processes.extend(p.iter().map(|s| s.to_string()));
        self
    }
    fn dir(mut self, p: impl Into<PathBuf>) -> Self {
        self.targets.push(Target::Dir {
            path: p.into(),
            recursive: true,
            filter: Filter::All,
            temp_age: false,
            remove_dirs: true,
        });
        self
    }
    fn temp(mut self, p: impl Into<PathBuf>) -> Self {
        self.targets.push(Target::Dir {
            path: p.into(),
            recursive: true,
            filter: Filter::All,
            temp_age: true,
            remove_dirs: true,
        });
        self
    }
    fn dir_ext(mut self, p: impl Into<PathBuf>, exts: &[&str], recursive: bool) -> Self {
        self.targets.push(Target::Dir {
            path: p.into(),
            recursive,
            filter: Filter::Ext(exts.iter().map(|s| s.to_string()).collect()),
            temp_age: false,
            remove_dirs: false,
        });
        self
    }
    fn dir_prefix(mut self, p: impl Into<PathBuf>, prefixes: &[&str]) -> Self {
        self.targets.push(Target::Dir {
            path: p.into(),
            recursive: false,
            filter: Filter::Prefix(prefixes.iter().map(|s| s.to_string()).collect()),
            temp_age: false,
            remove_dirs: false,
        });
        self
    }
    fn file(mut self, p: impl Into<PathBuf>) -> Self {
        self.targets.push(Target::File(p.into()));
        self
    }
    fn special(mut self, t: Target) -> Self {
        self.targets.push(t);
        self
    }
    fn pre(mut self, cmd: &[&str]) -> Self {
        self.pre.push(cmd.iter().map(|s| s.to_string()).collect());
        self
    }
    fn post(mut self, cmd: &[&str]) -> Self {
        self.post.push(cmd.iter().map(|s| s.to_string()).collect());
        self
    }
    fn exists_any(&self) -> bool {
        self.targets.iter().any(|t| match t {
            Target::Dir { path, .. } => path.is_dir(),
            Target::File(p) => p.is_file(),
            Target::Cookies { db, .. } => db.is_file(),
            _ => true,
        })
    }
    pub fn label(&self) -> String {
        format!("{} · {}", self.group, self.name)
    }
}

fn push_if(v: &mut Vec<CleanItem>, it: CleanItem) {
    if it.exists_any() {
        v.push(it);
    }
}

/// Carpetas de perfil de un navegador basado en Chromium.
fn chromium_profiles(root: &Path) -> Vec<PathBuf> {
    let is_profile = |p: &Path| p.join("Preferences").is_file() || p.join("Cache").is_dir();
    let mut v = Vec::new();
    if is_profile(root) {
        v.push(root.to_path_buf());
    }
    for d in subdirs(root) {
        if is_profile(&d) {
            v.push(d);
        }
    }
    v
}

const CHROMIUM_CACHE: [&str; 9] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "Media Cache",
    r"Service Worker\CacheStorage",
    r"Service Worker\ScriptCache",
];

fn add_chromium(v: &mut Vec<CleanItem>, id: &str, name: &str, roots: &[PathBuf], process: &str) {
    let roots: Vec<&PathBuf> = roots.iter().filter(|r| r.is_dir()).collect();
    if roots.is_empty() {
        return;
    }
    let s = Section::Navegadores;
    let mut profiles = Vec::new();
    for r in &roots {
        profiles.extend(chromium_profiles(r));
    }
    if profiles.is_empty() {
        return;
    }
    let mut cache = CleanItem::new(&format!("{id}.cache"), s, name, "Caché de Internet", "Imágenes, scripts y archivos de webs guardados temporalmente. Se vuelven a descargar cuando hacen falta.")
        .on()
        .procs(&[process]);
    for p in &profiles {
        for d in CHROMIUM_CACHE {
            cache = cache.dir(p.join(d));
        }
    }
    for r in &roots {
        for d in ["GrShaderCache", "ShaderCache", "GraphiteDawnCache"] {
            cache = cache.dir(r.join(d));
        }
    }
    v.push(cache);

    let mut hist = CleanItem::new(&format!("{id}.history"), s, name, "Historial", "Páginas visitadas, lista de descargas y sugerencias de la barra de direcciones.")
        .procs(&[process])
        .warn("Se borrará el historial de navegación y de descargas de este navegador.");
    let mut cookies = CleanItem::new(&format!("{id}.cookies"), s, name, "Cookies", "Cookies de las webs (sesiones iniciadas, preferencias y rastreadores).")
        .procs(&[process])
        .warn("Se cerrará la sesión en todas las webs en las que hayas entrado con este navegador.");
    let mut sess = CleanItem::new(&format!("{id}.session"), s, name, "Sesión (pestañas guardadas)", "Pestañas y ventanas guardadas de la última sesión.")
        .procs(&[process])
        .warn("Se perderán las pestañas guardadas para restaurar la sesión anterior.");
    for p in &profiles {
        for f in ["History", "History-journal", "Visited Links", "Top Sites", "Top Sites-journal", "Shortcuts", "Shortcuts-journal"] {
            hist = hist.file(p.join(f));
        }
        for f in [r"Network\Cookies", "Cookies"] {
            cookies = cookies.special(Target::Cookies { db: p.join(f), firefox: false });
        }
        sess = sess.dir(p.join("Sessions"));
        for f in ["Current Session", "Current Tabs", "Last Session", "Last Tabs"] {
            sess = sess.file(p.join(f));
        }
    }
    push_if(v, hist);
    push_if(v, cookies);
    push_if(v, sess);
}

fn steam_path() -> Option<PathBuf> {
    let p: String = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?
        .get_value("SteamPath")
        .ok()?;
    let p = PathBuf::from(p.replace('/', "\\"));
    p.is_dir().then_some(p)
}

fn steam_libraries(steam: &Path) -> Vec<PathBuf> {
    let mut libs = vec![steam.to_path_buf()];
    if let Ok(s) = fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf")) {
        for line in s.lines() {
            let t = line.trim();
            if t.starts_with("\"path\"") {
                let parts: Vec<&str> = t.split('"').collect();
                if parts.len() >= 4 {
                    let p = PathBuf::from(parts[3].replace("\\\\", "\\"));
                    if !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
                        libs.push(p);
                    }
                }
            }
        }
    }
    libs
}

/// Construye la lista de elementos limpiables que existen en este equipo.
pub fn build_items(cfg: &Config) -> Vec<CleanItem> {
    let mut v = Vec::new();
    let la = local_appdata();
    let ra = appdata();
    let pd = program_data();
    let win = windir();
    let up = user_profile();

    // ---------------- Windows ----------------
    let w = Section::Windows;
    let g = "Windows";
    let explorer = la.join(r"Microsoft\Windows\Explorer");
    v.push(CleanItem::new("win.temp_user", w, g, "Archivos temporales del usuario", "Carpeta %TEMP% de tu usuario: restos de instalaciones y programas.").on().temp(std::env::temp_dir()));
    v.push(CleanItem::new("win.temp_sys", w, g, "Archivos temporales de Windows", "Carpeta C:\\Windows\\Temp.").on().admin().temp(win.join("Temp")));
    v.push(CleanItem::new("win.recycle", w, g, "Papelera de reciclaje", "Vacía la papelera de todas las unidades.").on().special(Target::RecycleBin));
    v.push(CleanItem::new("win.thumbs", w, g, "Caché de miniaturas", "Vistas previas de imágenes y vídeos del Explorador. Windows las vuelve a generar.").on().dir_prefix(&explorer, &["thumbcache_"]));
    v.push(CleanItem::new("win.iconcache", w, g, "Caché de iconos", "Base de datos de iconos del Explorador. Útil si ves iconos incorrectos.")
        .warn("Los iconos pueden tardar un poco en volver a aparecer.")
        .dir_prefix(&explorer, &["iconcache_"])
        .file(la.join("IconCache.db")));
    v.push(CleanItem::new("win.inetcache", w, g, "Caché de Internet de Windows", "Archivos temporales de Internet usados por Windows y aplicaciones antiguas.").on().dir(la.join(r"Microsoft\Windows\INetCache")));
    v.push(CleanItem::new("win.dumps", w, g, "Volcados de memoria", "Archivos .dmp que se generan cuando un programa o Windows se cuelga.").on().admin()
        .file(win.join("MEMORY.DMP"))
        .dir(win.join("Minidump"))
        .dir_ext(win.join("LiveKernelReports"), &["dmp"], true)
        .dir(la.join("CrashDumps")));
    v.push(CleanItem::new("win.wer", w, g, "Informes de errores de Windows", "Informes de fallos ya enviados o pendientes de enviar a Microsoft.").on()
        .dir(pd.join(r"Microsoft\Windows\WER\ReportArchive"))
        .dir(pd.join(r"Microsoft\Windows\WER\ReportQueue"))
        .dir(pd.join(r"Microsoft\Windows\WER\Temp"))
        .dir(la.join(r"Microsoft\Windows\WER")));
    let mut logs = CleanItem::new("win.logs", w, g, "Archivos de registro (logs) de Windows", "Archivos .log y .etl de C:\\Windows\\Logs. Para borrar CBS.log se detiene un momento el Instalador de módulos de Windows (nunca si hay una actualización pendiente de reinicio).").on().admin();
    logs.cbs_log = true;
    v.push(logs
        .dir_ext(win.join("Logs"), &["log", "etl", "old", "bak"], true)
        .dir_ext(win.join(r"Logs\CBS"), &["cab"], false));
    v.push(CleanItem::new("win.do", w, g, "Optimización de distribución", "Caché de actualizaciones compartidas entre equipos de Windows Update.").on().admin()
        .dir(win.join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache")));
    v.push(CleanItem::new("win.wu", w, g, "Descargas de Windows Update", "Actualizaciones ya descargadas. Se detiene el servicio de Windows Update mientras se limpia.").admin()
        .warn("Si hay una actualización a medio instalar, Windows tendrá que volver a descargarla.")
        .dir(win.join(r"SoftwareDistribution\Download"))
        .pre(&["net", "stop", "wuauserv", "/y"])
        .post(&["net", "start", "wuauserv"]));
    v.push(CleanItem::new("win.prefetch", w, g, "Datos de Prefetch", "Datos que usa Windows para abrir programas más rápido.").admin()
        .warn("Windows los regenera, pero los programas pueden tardar algo más en abrir las primeras veces.")
        .dir_ext(win.join("Prefetch"), &["pf"], false));
    v.push(CleanItem::new("win.recent", w, g, "Documentos recientes", "Lista de archivos abiertos recientemente y listas de accesos rápidos de la barra de tareas.")
        .warn("También se borran los elementos anclados en las listas de la barra de tareas.")
        .dir_ext(ra.join(r"Microsoft\Windows\Recent"), &["lnk"], false)
        .dir(ra.join(r"Microsoft\Windows\Recent\AutomaticDestinations"))
        .dir(ra.join(r"Microsoft\Windows\Recent\CustomDestinations")));
    v.push(CleanItem::new("win.clipboard", w, g, "Portapapeles", "Vacía lo que tengas copiado ahora mismo.").special(Target::Clipboard));
    v.push(CleanItem::new("win.dns", w, g, "Caché DNS", "Vacía la caché de nombres de Internet. Ayuda si alguna web no carga bien.").on().special(Target::Dns));
    v.push(CleanItem::new("win.eventlogs", w, g, "Registros de eventos", "Vacía los registros Aplicación, Sistema e Instalación del Visor de eventos.").admin()
        .warn("Perderás el historial de eventos que sirve para diagnosticar problemas.")
        .special(Target::EventLogs));
    let lowlow = up.join(r"AppData\LocalLow");
    let mut shaders = CleanItem::new("win.shaders", w, g, "Caché de sombreadores (DirectX/GPU)", "Sombreadores compilados de DirectX, NVIDIA, AMD e Intel.")
        .warn("Los juegos volverán a compilar sus sombreadores: las primeras partidas pueden ir a tirones.")
        .dir(la.join("D3DSCache"))
        .dir(la.join(r"NVIDIA\DXCache"))
        .dir(la.join(r"NVIDIA\GLCache"))
        .dir(ra.join(r"NVIDIA\ComputeCache"))
        .dir(lowlow.join(r"NVIDIA\PerDriverVersion\DXCache"))
        .dir(lowlow.join(r"NVIDIA\PerDriverVersion\GLCache"))
        .dir(la.join(r"NVIDIA Corporation\NV_Cache"))
        .dir(pd.join(r"NVIDIA Corporation\NV_Cache"))
        .dir(la.join(r"AMD\DxCache"))
        .dir(la.join(r"AMD\DxcCache"))
        .dir(la.join(r"AMD\GLCache"))
        .dir(la.join(r"AMD\VkCache"))
        .dir(la.join(r"Intel\ShaderCache"))
        .dir(lowlow.join(r"AMD\DxCache"))
        .dir(lowlow.join(r"NVIDIA\DXCache"));
    for p in subdirs(&la.join("Packages")) {
        for c in [r"AC\AMD\DxCache", r"AC\NVIDIA\DXCache", r"AC\D3DSCache"] {
            let d = p.join(c);
            if d.is_dir() {
                shaders = shaders.dir(d);
            }
        }
    }
    push_if(&mut v, shaders);
    let mut game_shaders = CleanItem::new("win.game_shaders", w, g, "Caché de sombreadores de cada juego", "");
    let mut owners: Vec<String> = Vec::new();
    for (name, d) in app_shader_caches(&[ra.clone(), la.clone(), lowlow.clone()]) {
        if !owners.contains(&name) {
            owners.push(name);
        }
        game_shaders = game_shaders.dir(d);
    }
    game_shaders.desc = format!("Sombreadores que guardan por su cuenta algunos juegos, lanzadores y emuladores (pueden ocupar decenas de GB): {}.", owners.join(", "));
    push_if(&mut v, game_shaders.warn("Cierra antes esos juegos. Volverán a compilar sus sombreadores: las primeras partidas pueden ir a tirones."));

    push_if(&mut v, CleanItem::new("win.driver_setup", w, g, "Instaladores de controladores", "Copias que dejan los instaladores de NVIDIA y AMD después de instalar.").admin()
        .dir(format!(r"{}\NVIDIA\DisplayDriver", system_drive()))
        .dir(format!(r"{}\AMD", system_drive()))
        .dir(pd.join(r"NVIDIA Corporation\Downloader")));

    // ---------------- Navegadores ----------------
    add_chromium(&mut v, "chrome", "Google Chrome", &[la.join(r"Google\Chrome\User Data")], "chrome.exe");
    add_chromium(&mut v, "edge", "Microsoft Edge", &[la.join(r"Microsoft\Edge\User Data")], "msedge.exe");
    add_chromium(&mut v, "brave", "Brave", &[la.join(r"BraveSoftware\Brave-Browser\User Data")], "brave.exe");
    add_chromium(&mut v, "vivaldi", "Vivaldi", &[la.join(r"Vivaldi\User Data")], "vivaldi.exe");
    add_chromium(&mut v, "opera", "Opera", &[ra.join(r"Opera Software\Opera Stable"), la.join(r"Opera Software\Opera Stable")], "opera.exe");
    add_chromium(&mut v, "operagx", "Opera GX", &[ra.join(r"Opera Software\Opera GX Stable"), la.join(r"Opera Software\Opera GX Stable")], "opera.exe");

    let ff_local = subdirs(&la.join(r"Mozilla\Firefox\Profiles"));
    let ff_roam = subdirs(&ra.join(r"Mozilla\Firefox\Profiles"));
    if !ff_local.is_empty() || !ff_roam.is_empty() {
        let s = Section::Navegadores;
        let gname = "Mozilla Firefox";
        let mut cache = CleanItem::new("firefox.cache", s, gname, "Caché de Internet", "Archivos de webs guardados temporalmente.").on().procs(&["firefox.exe"]);
        for p in &ff_local {
            cache = cache.dir(p.join("cache2")).dir(p.join("startupCache")).dir(p.join("thumbnails"));
        }
        let mut cookies = CleanItem::new("firefox.cookies", s, gname, "Cookies", "Cookies de las webs.").procs(&["firefox.exe"])
            .warn("Se cerrará la sesión en todas las webs en las que hayas entrado con Firefox.");
        let mut sess = CleanItem::new("firefox.session", s, gname, "Sesión (pestañas guardadas)", "Pestañas y ventanas de la última sesión.").procs(&["firefox.exe"])
            .warn("Se perderán las pestañas guardadas de la sesión anterior.");
        let mut forms = CleanItem::new("firefox.forms", s, gname, "Historial de formularios", "Textos que has escrito en formularios y buscadores.").procs(&["firefox.exe"]);
        for p in &ff_roam {
            cookies = cookies.special(Target::Cookies { db: p.join("cookies.sqlite"), firefox: true });
            sess = sess.file(p.join("sessionstore.jsonlz4")).dir(p.join("sessionstore-backups"));
            forms = forms.file(p.join("formhistory.sqlite"));
        }
        push_if(&mut v, cache);
        push_if(&mut v, cookies);
        push_if(&mut v, sess);
        push_if(&mut v, forms);
    }

    // ---------------- Aplicaciones ----------------
    let a = Section::Aplicaciones;
    push_if(&mut v, CleanItem::new("app.discord", a, "Discord", "Caché", "Imágenes y archivos temporales de Discord.").on().procs(&["discord.exe"])
        .dir(ra.join(r"discord\Cache"))
        .dir(ra.join(r"discord\Code Cache"))
        .dir(ra.join(r"discord\GPUCache"))
        .dir(ra.join(r"discord\DawnCache")));
    if let Some(sp) = steam_path() {
        push_if(&mut v, CleanItem::new("app.steam", a, "Steam", "Caché web, registros y volcados", "Caché del navegador interno de Steam, logs y volcados de errores.").on().procs(&["steam.exe"])
            .dir(sp.join("logs"))
            .dir(sp.join("dumps"))
            .dir(sp.join(r"appcache\httpcache"))
            .dir(la.join(r"Steam\htmlcache")));
        let mut shader = CleanItem::new("app.steam_shaders", a, "Steam", "Caché de sombreadores de juegos", "Sombreadores precompilados de cada juego (pueden ocupar varios GB).")
            .procs(&["steam.exe"])
            .warn("Los juegos volverán a compilar sus sombreadores: las primeras partidas pueden ir a tirones.");
        for lib in steam_libraries(&sp) {
            shader = shader.dir(lib.join(r"steamapps\shadercache"));
        }
        push_if(&mut v, shader);
    }
    let epic = la.join(r"EpicGamesLauncher\Saved");
    if epic.is_dir() {
        let mut it = CleanItem::new("app.epic", a, "Epic Games Launcher", "Caché web y registros", "Caché del navegador interno y logs del lanzador.").on().procs(&["EpicGamesLauncher.exe"]).dir(epic.join("Logs"));
        for d in subdirs(&epic) {
            if d.file_name().map(|n| n.to_string_lossy().to_lowercase().starts_with("webcache")).unwrap_or(false) {
                it = it.dir(d);
            }
        }
        push_if(&mut v, it);
    }
    let mut riot = CleanItem::new("app.riot", a, "Riot Games", "Registros", "Logs del cliente de Riot y League of Legends.").on().procs(&["RiotClientServices.exe", "LeagueClient.exe"])
        .dir(la.join(r"Riot Games\Riot Client\Logs"));
    for d in riot_installs(&pd.join(r"Riot Games\Metadata")) {
        riot = riot.dir(d.join("Logs"));
    }
    push_if(&mut v, riot);
    push_if(&mut v, CleanItem::new("app.battlenet", a, "Battle.net", "Caché y registros", "Caché del navegador interno y logs de Battle.net.").on().procs(&["Battle.net.exe"])
        .dir(la.join(r"Battle.net\BrowserCaches"))
        .dir(la.join(r"Battle.net\Logs")));
    let mut teams = CleanItem::new("app.teams", a, "Microsoft Teams", "Caché", "Caché de Teams (clásico y nuevo).").on().procs(&["Teams.exe", "ms-teams.exe"]);
    for d in ["Cache", "Code Cache", "GPUCache", "tmp"] {
        teams = teams.dir(ra.join(r"Microsoft\Teams").join(d));
    }
    for p in chromium_profiles(&la.join(r"Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\EBWebView")) {
        for d in ["Cache", "Code Cache", "GPUCache"] {
            teams = teams.dir(p.join(d));
        }
    }
    push_if(&mut v, teams);
    push_if(&mut v, CleanItem::new("app.vscode", a, "Visual Studio Code", "Caché y registros", "Caché, datos compilados y logs de VS Code.").on().procs(&["Code.exe"])
        .dir(ra.join(r"Code\Cache"))
        .dir(ra.join(r"Code\CachedData"))
        .dir(ra.join(r"Code\Code Cache"))
        .dir(ra.join(r"Code\GPUCache"))
        .dir(ra.join(r"Code\CachedExtensionVSIXs"))
        .dir(ra.join(r"Code\logs")));
    push_if(&mut v, CleanItem::new("app.spotify", a, "Spotify", "Caché", "Canciones y datos guardados en caché por Spotify.").procs(&["Spotify.exe"])
        .warn("También se borran las canciones descargadas para escuchar sin conexión.")
        .dir(la.join(r"Spotify\Storage"))
        .dir(la.join(r"Spotify\Data"))
        .dir(la.join(r"Packages\SpotifyAB.SpotifyMusic_zpdnekdrzrea0\LocalCache\Spotify\Data")));
    push_if(&mut v, CleanItem::new("app.obs", a, "OBS Studio", "Registros y volcados", "Logs y volcados de errores de OBS.").on().procs(&["obs64.exe"])
        .dir(ra.join(r"obs-studio\logs"))
        .dir(ra.join(r"obs-studio\crashes")));
    push_if(&mut v, CleanItem::new("app.java", a, "Java", "Caché", "Caché de aplicaciones Java descargadas.").on()
        .dir(lowlow.join(r"Sun\Java\Deployment\cache")));
    push_if(&mut v, CleanItem::new("app.npm", a, "Desarrollo", "Caché de npm", "Paquetes de Node.js descargados (se vuelven a descargar si hacen falta).")
        .dir(la.join("npm-cache")));
    push_if(&mut v, CleanItem::new("app.pip", a, "Desarrollo", "Caché de pip", "Paquetes de Python descargados.")
        .dir(la.join(r"pip\cache")));
    push_if(&mut v, CleanItem::new("app.nuget", a, "Desarrollo", "Caché de NuGet", "Paquetes de .NET descargados.")
        .dir(la.join(r"NuGet\v3-cache"))
        .dir(la.join(r"NuGet\Cache")));

    let home = |var: &str, default: PathBuf| Some(env_path(var)).filter(|p| p.is_absolute()).unwrap_or(default);
    let again = "Se volverán a descargar cuando hagan falta (necesita Internet).";
    push_if(&mut v, CleanItem::new("app.gradle", a, "Desarrollo", "Caché de Gradle", "Librerías y resultados de compilar proyectos de Java y Android.").warn(again).procs(&["java.exe", "studio64.exe"])
        .dir(home("GRADLE_USER_HOME", up.join(".gradle")).join("caches")));
    push_if(&mut v, CleanItem::new("app.bun", a, "Desarrollo", "Caché de Bun", "Paquetes de JavaScript descargados por Bun.").warn(again).procs(&["bun.exe"])
        .dir(home("BUN_INSTALL", up.join(".bun")).join(r"install\cache")));
    push_if(&mut v, CleanItem::new("app.yarn", a, "Desarrollo", "Caché de Yarn", "Paquetes de JavaScript descargados por Yarn.").warn(again)
        .dir(la.join(r"Yarn\Cache")));
    push_if(&mut v, CleanItem::new("app.uv", a, "Desarrollo", "Caché de uv", "Paquetes de Python descargados por uv.").warn(again).procs(&["uv.exe"])
        .dir(la.join(r"uv\cache")));
    let cargo = home("CARGO_HOME", up.join(".cargo"));
    push_if(&mut v, CleanItem::new("app.cargo", a, "Desarrollo", "Caché de Cargo (Rust)", "Librerías de Rust descargadas.").warn(again).procs(&["cargo.exe", "rustc.exe"])
        .dir(cargo.join(r"registry\cache"))
        .dir(cargo.join(r"registry\src")));
    push_if(&mut v, CleanItem::new("app.scoop", a, "Desarrollo", "Caché de Scoop", "Instaladores descargados por Scoop.").warn(again)
        .dir(home("SCOOP", up.join("scoop")).join("cache")));
    push_if(&mut v, CleanItem::new("app.go", a, "Desarrollo", "Caché de compilación de Go", "Resultados intermedios de compilar programas en Go.").procs(&["go.exe"])
        .dir(la.join("go-build")));
    push_if(&mut v, CleanItem::new("app.nuget_pkgs", a, "Desarrollo", "Paquetes de NuGet", "Librerías de .NET descargadas para tus proyectos.").warn(again).procs(&["dotnet.exe", "devenv.exe", "MSBuild.exe"])
        .dir(home("NUGET_PACKAGES", up.join(r".nuget\packages"))));
    push_if(&mut v, CleanItem::new("app.unreal", a, "Desarrollo", "Caché de Unreal Engine", "Sombreadores y datos preparados por el editor de Unreal.").procs(&["UnrealEditor.exe"])
        .warn("El editor tardará bastante más la primera vez que abras cada proyecto.")
        .dir(la.join(r"UnrealEngine\Common\DerivedDataCache")));
    push_if(&mut v, CleanItem::new("app.lghub", a, "Logitech G HUB", "Descargas de actualizaciones", "Archivos que G HUB descarga para actualizarse.").procs(&["lghub.exe", "lghub_agent.exe", "lghub_updater.exe"])
        .warn("G HUB puede tener que volver a descargarlos la próxima vez que se actualice.")
        .dir(pd.join(r"LGHUB\cache")));
    let mut upd = CleanItem::new("app.updaters", a, "Otras aplicaciones", "Instaladores de actualizaciones ya usados", "Copias del instalador que guardan muchas aplicaciones después de actualizarse.")
        .warn("Si una aplicación tiene una actualización a medias, la volverá a descargar.");
    for d in updater_dirs(&la) {
        upd = upd.dir(d.join("pending")).file(d.join("installer.exe"));
    }
    push_if(&mut v, upd);
    let mut other = CleanItem::new("app.electron", a, "Otras aplicaciones", "Caché", "");
    let mut names = Vec::new();
    for d in electron_apps(&[ra.clone(), la.clone()]) {
        names.push(d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        for c in CHROMIUM_CACHE.iter().take(6) {
            other = other.dir(d.join(c));
        }
    }
    other.desc = format!("Páginas e imágenes temporales de: {}. Mejor con esas aplicaciones cerradas.", names.join(", "));
    push_if(&mut v, other);

    // ---------------- Personalizado ----------------
    for inc in &cfg.includes {
        let p = PathBuf::from(&inc.path);
        if inc.path.trim().is_empty() || is_protected_root(&p) {
            continue;
        }
        let exts: Vec<String> = inc
            .exts
            .split([',', ';', ' '])
            .map(|e| e.trim().trim_start_matches("*.").trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        let mut it = CleanItem::new(
            &format!("custom.{}", inc.path.to_lowercase()),
            Section::Personalizado,
            "Mis carpetas",
            &inc.path,
            "Carpeta añadida por ti en Opciones.",
        )
        .on();
        it.targets.push(Target::Dir {
            path: p,
            recursive: inc.recursive,
            filter: if exts.is_empty() { Filter::All } else { Filter::Ext(exts) },
            temp_age: false,
            remove_dirs: inc.remove_subdirs && inc.recursive,
        });
        v.push(it);
    }
    if !cfg.keep_cookies.is_empty() {
        for it in v.iter_mut().filter(|i| i.id.ends_with(".cookies")) {
            it.warning = Some(format!(
                "Se cerrará la sesión en las webs, salvo en las {} de «Cookies a conservar» (Opciones).",
                cfg.keep_cookies.len()
            ));
        }
    }
    v
}

/// Carpetas donde están instalados los juegos de Riot, sea cual sea el disco (las apunta su propio cliente).
fn riot_installs(metadata: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for d in subdirs(metadata) {
        for f in fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
            if !f.to_string_lossy().ends_with(".product_settings.yaml") {
                continue;
            }
            for l in fs::read_to_string(&f).unwrap_or_default().lines() {
                if let Some(p) = l.trim().strip_prefix("product_install_full_path:") {
                    let p = PathBuf::from(p.trim().trim_matches('"').replace('/', "\\"));
                    if p.is_absolute() {
                        v.push(p);
                    }
                }
            }
        }
    }
    v
}

/// Carpetas que la limpieza normal ya sabe tratar (para no enseñarlas dos veces en «Espacio oculto»).
pub fn covered_dirs() -> Vec<PathBuf> {
    build_items(&Config::default())
        .into_iter()
        .flat_map(|i| i.targets)
        .filter_map(|t| match t {
            Target::Dir { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

/// Carpetas `*-updater` donde muchas aplicaciones guardan su último instalador.
fn updater_dirs(local: &Path) -> Vec<PathBuf> {
    subdirs(local)
        .into_iter()
        .filter(|d| d.file_name().map(|n| n.to_string_lossy().to_lowercase().ends_with("-updater")).unwrap_or(false))
        .filter(|d| d.join("pending").is_dir() || d.join("installer.exe").is_file())
        .collect()
}

/// Carpetas de sombreadores que están dentro de una carpeta `cache`: `App\cache\shaders` o `Empresa\App\cache\shaders`.
/// Fuera de `cache` no se toca nada: `Dolphin Emulator\Shaders`, por ejemplo, son filtros que pone el usuario.
fn app_shader_caches(roots: &[PathBuf]) -> Vec<(String, PathBuf)> {
    const NAMES: [&str; 9] = [
        "shaders", "shader", "shader_cache", "shadercache", "pipelines", "pipeline", "pipeline_cache", "pipelinecache", "psocache",
    ];
    let lower = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut v = Vec::new();
    for app in roots.iter().flat_map(|r| subdirs(r)) {
        // Los navegadores y las apps de la Tienda ya tienen su propio apartado.
        if ["packages", "temp", "google", "microsoft", "mozilla"].contains(&lower(&app).as_str()) {
            continue;
        }
        // Emuladores que no usan una carpeta «cache» o la tienen más adentro.
        if ["yuzu", "suyu", "sudachi", "citron", "eden", "torzu"].contains(&lower(&app).as_str()) && app.join("shader").is_dir() {
            v.push((lower(&app), app.join("shader")));
        }
        let mut places = vec![app.clone()];
        places.extend(subdirs(&app));
        if lower(&app) == "ryujinx" {
            places.extend(subdirs(&app.join("games")));
        }
        for place in places {
            for cache in subdirs(&place).into_iter().filter(|c| lower(c) == "cache") {
                for d in subdirs(&cache).into_iter().filter(|d| NAMES.contains(&lower(d).as_str())) {
                    v.push((place.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), d));
                }
            }
        }
    }
    v
}

/// Aplicaciones hechas con Electron que no tienen un apartado propio.
fn electron_apps(roots: &[PathBuf]) -> Vec<PathBuf> {
    const KNOWN: [&str; 3] = ["discord", "code", "spotify"];
    roots
        .iter()
        .flat_map(|r| subdirs(r))
        .filter(|d| d.join("Code Cache").is_dir() && (d.join("Local State").is_file() || d.join("Preferences").is_file()))
        .filter(|d| !d.file_name().map(|n| KNOWN.contains(&n.to_string_lossy().to_lowercase().as_str())).unwrap_or(true))
        .collect()
}

/// Bases de datos de cookies de todos los navegadores detectados.
pub fn cookie_databases(cfg: &Config) -> Vec<(PathBuf, bool)> {
    build_items(cfg)
        .into_iter()
        .flat_map(|i| i.targets)
        .filter_map(|t| match t {
            Target::Cookies { db, firefox } if db.is_file() => Some((db, firefox)),
            _ => None,
        })
        .collect()
}

// ---------------- Análisis ----------------

pub struct Options {
    pub min_age_hours: u64,
    pub secure: bool,
    pub exclusions: Vec<String>,
    pub keep_cookies: Vec<String>,
}

impl Options {
    pub fn from_cfg(cfg: &Config) -> Self {
        Self {
            min_age_hours: if cfg.temp_older_24h { 24 } else { 0 },
            secure: cfg.secure_delete,
            keep_cookies: cfg.keep_cookies.clone(),
            exclusions: cfg
                .exclusions
                .iter()
                .map(|e| e.trim().trim_end_matches('\\').to_lowercase())
                .filter(|e| !e.is_empty())
                .collect(),
        }
    }
    fn excluded(&self, p: &Path) -> bool {
        if self.exclusions.is_empty() {
            return false;
        }
        let s = p.to_string_lossy().to_lowercase();
        self.exclusions.iter().any(|e| s == *e || (s.starts_with(e.as_str()) && s[e.len()..].starts_with('\\')))
    }
}

#[derive(Clone, Default)]
pub struct ItemReport {
    pub id: String,
    pub label: String,
    pub files: Vec<(PathBuf, u64)>,
    pub dirs: Vec<PathBuf>,
    pub size: u64,
    pub count: u64,
    pub note: Option<String>,
    /// Bases de cookies en las que hay que borrar solo las cookies no conservadas.
    pub cookie_dbs: Vec<(PathBuf, bool)>,
}

impl ItemReport {
    fn add(&mut self, p: PathBuf, size: u64) {
        self.size += size;
        self.count += 1;
        self.files.push((p, size));
    }
}

#[derive(Clone, Default)]
pub struct Analysis {
    pub reports: Vec<ItemReport>,
    pub total: u64,
    pub count: u64,
}

const EVENT_LOGS: [&str; 3] = ["Application", "System", "Setup"];

pub fn analyze(items: &[CleanItem], opts: &Options, ctl: &Ctl) -> Analysis {
    let mut an = Analysis::default();
    let n = items.len().max(1);
    for (i, it) in items.iter().enumerate() {
        if ctl.cancelled() {
            break;
        }
        ctl.set(format!("Analizando: {}", it.label()), i as f32 / n as f32);
        let mut rep = ItemReport { id: it.id.clone(), label: it.label(), ..Default::default() };
        let mut seen: HashSet<PathBuf> = HashSet::new();
        for t in &it.targets {
            match t {
                Target::Dir { path, recursive, filter, temp_age, remove_dirs } => {
                    let age = if *temp_age { opts.min_age_hours } else { 0 };
                    scan_dir(path, *recursive, filter, age, *remove_dirs, opts, &mut rep, &mut seen, ctl);
                }
                Target::File(p) => {
                    if let Ok(m) = fs::symlink_metadata(p) {
                        if m.is_file() && !opts.excluded(p) && seen.insert(p.clone()) {
                            rep.add(p.clone(), m.len());
                        }
                    }
                }
                Target::Cookies { db, firefox } => {
                    if !db.is_file() || opts.excluded(db) {
                        continue;
                    }
                    if opts.keep_cookies.is_empty() {
                        for suffix in ["", "-journal", "-wal", "-shm"] {
                            let p = PathBuf::from(format!("{}{}", db.display(), suffix));
                            if let Ok(m) = fs::metadata(&p) {
                                if m.is_file() && seen.insert(p.clone()) {
                                    rep.add(p, m.len());
                                }
                            }
                        }
                    } else {
                        match crate::cookies::hosts(db, *firefox) {
                            Ok(h) => {
                                let total: u64 = h.iter().map(|x| x.1).sum();
                                let del: u64 = h.iter().filter(|(host, _)| !crate::cookies::kept(host, &opts.keep_cookies)).map(|x| x.1).sum();
                                rep.count += del;
                                rep.cookie_dbs.push((db.clone(), *firefox));
                                rep.note = Some(format!("{} cookies se borrarán; se conservan {} de tus webs elegidas", fmt_num(del), fmt_num(total - del)));
                            }
                            Err(e) => rep.note = Some(format!("No se pudieron leer las cookies: {}", e)),
                        }
                    }
                }
                Target::RecycleBin => {
                    let (sz, items) = system::recycle_bin_info();
                    rep.size += sz;
                    rep.count += items;
                    rep.note = Some(format!("{} elementos en la papelera", fmt_num(items)));
                }
                Target::Dns => rep.note = Some("Se vaciará la caché DNS".into()),
                Target::Clipboard => rep.note = Some("Se vaciará el portapapeles".into()),
                Target::EventLogs => {
                    let dir = windir().join(r"System32\winevt\Logs");
                    for l in EVENT_LOGS {
                        if let Ok(m) = fs::metadata(dir.join(format!("{}.evtx", l))) {
                            rep.size += m.len();
                        }
                    }
                    rep.note = Some("Registros: Aplicación, Sistema e Instalación".into());
                }
            }
        }
        if it.cbs_log && servicing_reboot_pending() {
            let cbs = windir().join(r"Logs\CBS\CBS.log");
            if let Ok(m) = fs::metadata(&cbs) {
                rep.note = Some(format!(
                    "⚠ CBS.log ({}) está en uso por una actualización pendiente: reinicia Windows y vuelve a limpiar",
                    fmt_size(m.len())
                ));
            }
        }
        an.total += rep.size;
        an.count += rep.files.len() as u64;
        an.reports.push(rep);
    }
    an
}

#[allow(clippy::too_many_arguments)]
fn scan_dir(
    root: &Path,
    recursive: bool,
    filter: &Filter,
    min_age_h: u64,
    remove_dirs: bool,
    opts: &Options,
    rep: &mut ItemReport,
    seen: &mut HashSet<PathBuf>,
    ctl: &Ctl,
) {
    if !root.is_dir() || is_protected_root(root) {
        return;
    }
    let now = SystemTime::now();
    let mut wd = WalkDir::new(root).follow_links(false).min_depth(1).contents_first(true);
    if !recursive {
        wd = wd.max_depth(1);
    }
    for entry in wd.into_iter().filter_map(|e| e.ok()) {
        if ctl.cancelled() {
            return;
        }
        let ft = entry.file_type();
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if opts.excluded(p) {
            continue;
        }
        if ft.is_dir() {
            if remove_dirs {
                rep.dirs.push(p.to_path_buf());
            }
            continue;
        }
        if !filter.matches(p) {
            continue;
        }
        let Ok(md) = entry.metadata() else { continue };
        if min_age_h > 0 {
            let recent = md
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok())
                .map(|d| d < Duration::from_secs(min_age_h * 3600))
                .unwrap_or(true);
            if recent {
                continue;
            }
        }
        if seen.insert(p.to_path_buf()) {
            rep.add(p.to_path_buf(), md.len());
        }
    }
}

// ---------------- Limpieza ----------------

#[derive(Clone, Default)]
pub struct CleanSummary {
    pub freed: u64,
    pub deleted: u64,
    pub failed: u64,
    pub per_item: Vec<(String, u64, u64, u64)>,
    pub cancelled: bool,
}

fn overwrite(p: &Path) -> std::io::Result<()> {
    let len = fs::metadata(p)?.len();
    let mut f = fs::OpenOptions::new().write(true).open(p)?;
    let buf = vec![0u8; 1 << 20];
    let mut left = len;
    while left > 0 {
        let n = left.min(buf.len() as u64) as usize;
        f.write_all(&buf[..n])?;
        left -= n as u64;
    }
    f.sync_all()
}

pub fn delete_file(p: &Path, secure: bool) -> std::io::Result<()> {
    if secure {
        let _ = overwrite(p);
    }
    match fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            // Puede ser de solo lectura: quitar el atributo y reintentar.
            let m = fs::metadata(p)?;
            let mut perm = m.permissions();
            if perm.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                fs::set_permissions(p, perm)?;
                fs::remove_file(p)
            } else {
                Err(e)
            }
        }
        Err(e) => Err(e),
    }
}

pub fn clean(items: &[CleanItem], an: &Analysis, opts: &Options, ctl: &Ctl) -> CleanSummary {
    let mut sum = CleanSummary::default();
    let total_files: u64 = an.reports.iter().map(|r| r.files.len() as u64).sum::<u64>().max(1);
    let mut done: u64 = 0;
    for rep in &an.reports {
        let Some(it) = items.iter().find(|i| i.id == rep.id) else { continue };
        if ctl.cancelled() {
            sum.cancelled = true;
            break;
        }
        ctl.set(format!("Limpiando: {}", it.label()), done as f32 / total_files as f32);
        // CBS.log solo se libera deteniendo TrustedInstaller, y nunca con una actualización a medias.
        if it.cbs_log && is_admin() && !servicing_reboot_pending() {
            ctl.text("Deteniendo el Instalador de módulos de Windows para liberar CBS.log…");
            let _ = run("net", &["stop", "TrustedInstaller", "/y"]);
        }
        for cmd in &it.pre {
            let args: Vec<&str> = cmd[1..].iter().map(|s| s.as_str()).collect();
            let _ = run(&cmd[0], &args);
        }
        let (mut freed, mut del, mut fail) = (0u64, 0u64, 0u64);
        for (p, sz) in &rep.files {
            if ctl.cancelled() {
                sum.cancelled = true;
                break;
            }
            match delete_file(p, opts.secure) {
                Ok(()) => {
                    freed += sz;
                    del += 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => fail += 1,
            }
            done += 1;
            if done % 200 == 0 {
                ctl.set(format!("Limpiando: {}", it.label()), done as f32 / total_files as f32);
            }
        }
        for d in &rep.dirs {
            let _ = fs::remove_dir(d);
        }
        for (db, ff) in &rep.cookie_dbs {
            match crate::cookies::delete_except(db, *ff, &opts.keep_cookies) {
                Ok(n) => del += n,
                Err(_) => fail += 1,
            }
        }
        for t in &it.targets {
            match t {
                Target::RecycleBin => {
                    if system::empty_recycle_bin() {
                        freed += rep.size;
                        del += rep.count;
                    }
                }
                Target::Dns => {
                    let _ = system::flush_dns();
                }
                Target::Clipboard => {
                    system::clear_clipboard();
                }
                Target::EventLogs => {
                    let dir = windir().join(r"System32\winevt\Logs");
                    for l in EVENT_LOGS {
                        let before = fs::metadata(dir.join(format!("{}.evtx", l))).map(|m| m.len()).unwrap_or(0);
                        if run("wevtutil", &["cl", l]).is_ok() {
                            let after = fs::metadata(dir.join(format!("{}.evtx", l))).map(|m| m.len()).unwrap_or(0);
                            freed += before.saturating_sub(after);
                        } else {
                            fail += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        for cmd in &it.post {
            let args: Vec<&str> = cmd[1..].iter().map(|s| s.as_str()).collect();
            let _ = run(&cmd[0], &args);
        }
        sum.freed += freed;
        sum.deleted += del;
        sum.failed += fail;
        sum.per_item.push((it.label(), freed, del, fail));
    }
    ctl.set("Limpieza terminada", 1.0);
    sum
}

/// Programas abiertos que impiden limpiar alguno de los elementos dados.
pub fn running_apps(items: &[CleanItem]) -> Vec<String> {
    let running = running_names();
    let mut out: Vec<String> = Vec::new();
    for it in items {
        for p in &it.processes {
            if running.contains(&p.to_lowercase()) && !out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
                out.push(p.clone());
            }
        }
    }
    out
}

/// Limpieza automática (sin ventana), usada por la tarea programada: Barrendero.exe --auto
pub fn run_auto() {
    let mut cfg = Config::load();
    let running = running_names();
    let items: Vec<CleanItem> = build_items(&cfg)
        .into_iter()
        .filter(|i| cfg.is_on(&i.id, i.default_on))
        .filter(|i| !i.processes.iter().any(|p| running.contains(&p.to_lowercase())))
        .collect();
    let ctl = Ctl::default();
    let opts = Options::from_cfg(&cfg);
    let an = analyze(&items, &opts, &ctl);
    let sum = clean(&items, &an, &opts, &ctl);
    cfg.add_history(sum.freed, sum.deleted, true);
    cfg.save();
    let log = data_dir().join("limpieza_automatica.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(
            f,
            "{}  liberado {}  archivos {}  no borrados {}",
            now_str(),
            fmt_size(sum.freed),
            sum.deleted,
            sum.failed
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sombreadores_solo_dentro_de_cache() {
        let t = std::env::temp_dir().join(format!("barrendero_prueba_sombreadores_{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        for d in [r"Juego\cache\pipelines", r"Juego\cache\images", r"Emu\Cache\Shaders", r"Emu\Shaders", r"Empresa\Otro\cache\shaders", r"npm\src\pipelines", r"Ryujinx\games\01\cache\shader", r"yuzu\shader"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        let mut v: Vec<PathBuf> = app_shader_caches(&[t.clone()]).into_iter().map(|x| x.1.strip_prefix(&t).unwrap().to_path_buf()).collect();
        v.sort();
        let _ = fs::remove_dir_all(&t);
        assert_eq!(v, [r"Empresa\Otro\cache\shaders", r"Emu\Cache\Shaders", r"Juego\cache\pipelines", r"Ryujinx\games\01\cache\shader", r"yuzu\shader"].map(PathBuf::from));
    }

    #[test]
    fn riot_en_cualquier_disco() {
        let t = std::env::temp_dir().join(format!("barrendero_prueba_riot_{}", std::process::id()));
        let d = t.join("league_of_legends.live");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("league_of_legends.live.product_settings.yaml"), "a: 1\nproduct_install_full_path: \"G:/Juegos/League of Legends\"\n").unwrap();
        let v = riot_installs(&t);
        let _ = fs::remove_dir_all(&t);
        assert_eq!(v, [PathBuf::from(r"G:\Juegos\League of Legends")]);
    }
}
