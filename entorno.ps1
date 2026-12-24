# Prepara el entorno para compilar Barrendero.
# - Si al lado de esta carpeta existe "herramientas" (herramientas comunes del autor), usa ese Rust y ese MinGW.
# - Si no, usa los que haya instalados en el equipo (cargo, gcc y windres tienen que estar en el PATH).
$comun = Join-Path $PSScriptRoot "..\herramientas\entorno.ps1"
if (Test-Path $comun) {
    . $comun
    $env:RUSTC = Join-Path $env:RUST_BIN "rustc.exe"
} else {
    foreach ($p in "cargo", "gcc", "windres") {
        if (-not (Get-Command $p -ErrorAction SilentlyContinue)) {
            Write-Warning "No se encuentra '$p' en el PATH. Mira el apartado Compilar de README.md. / '$p' not found in PATH, see Building in README.en.md."
        }
    }
}
# Que el .exe no lleve dentro las rutas de este PC (la carpeta del usuario se guarda como "~").
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
