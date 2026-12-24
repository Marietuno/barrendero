# Barrendero

Limpiador y optimizador de Windows hecho a medida, en Rust: sin anuncios, sin telemetría y sin instalador.

**Descargar:** el `Barrendero.exe` de la última versión está en [Releases](https://github.com/Marietuno/barrendero/releases/latest).
Es un único archivo para Windows 10 u 11 de 64 bits. No está firmado, así que Windows puede avisar la primera vez.

| Archivo | Contenido |
|---|---|
| [LEEME.md](LEEME.md) | Manual: qué hace cada parte, dónde guarda sus datos y cómo compilarlo |
| [CAMBIOS.txt](CAMBIOS.txt) | Registro de cambios por versión |
| `src/` | El código (`src/ui/` son las pantallas) |
| `compilar.bat` | Compila y deja `Barrendero.exe` en la carpeta |

Para compilar hace falta la carpeta común `herramientas` (Rust y MinGW) al lado de la del proyecto; no está en este repositorio.
