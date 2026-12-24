# Prepara el entorno para compilar Barrendero con las herramientas comunes de Escritorio\herramientas
# (Rust, cargo y MinGW). Ver Escritorio\herramientas\LEEME.md.
. (Join-Path $PSScriptRoot "..\herramientas\entorno.ps1")
$env:RUSTC = Join-Path $env:RUST_BIN "rustc.exe"
# Que el .exe no lleve dentro las rutas de este PC (la carpeta del usuario se guarda como "~").
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
