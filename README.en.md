<h1 align="center">Barrendero</h1>

<p align="center">
  A Windows cleaner and optimizer: free, no ads, no telemetry, no installer.<br>
  <a href="README.md">Castellano</a> · <b>English</b>
</p>

<p align="center">
  <a href="https://github.com/Marietuno/barrendero/releases/latest"><b>⬇ Download Barrendero.exe</b></a>
</p>

![Cleaning screen](docs/limpieza.png)

Barrendero (Spanish for *street sweeper*) frees up disk space and keeps a Windows PC tidy. It is **a single file** of about
10 MB, written in Rust: double-click to open it. It installs nothing and is just as easy to remove.

> [!NOTE]
> The program itself is **in Spanish only**. This page and the [English manual](MANUAL.en.md) translate its menus and buttons.

## Getting started

1. Download `Barrendero.exe` from the [latest release](https://github.com/Marietuno/barrendero/releases/latest).
2. Double-click it. The program is not code-signed, so Windows may show "Windows protected your PC":
   choose *More info* → *Run anyway*.
3. In **Limpieza** (Cleaning), press *Analizar* (Analyze). It only looks; nothing is deleted.
4. Review the list, untick anything you want to keep, and press *Limpiar* (Clean).

**Requirements:** 64-bit Windows 10 or 11. It is developed and tested on Windows 11; Windows 10 should work but has not been
verified. Administrator rights are only needed for items marked 🛡.

## What it does

| Section | Purpose |
|---|---|
| **Resumen** (Overview) | PC status, quick check and quick actions |
| **Limpieza** (Cleaning) | Temporary files, Recycle Bin, browsers, game shader caches, app and developer-tool caches |
| **Registro** (Registry) | Finds entries pointing to files that no longer exist; always saves a `.reg` backup before changing anything |
| **Herramientas → Espacio oculto** (Tools → Hidden space) | The big things other cleaners miss: WSL and Docker virtual disks, build leftovers, `node_modules`, hibernation, restore points… |
| **Herramientas** (other tools) | Uninstall and update programs, startup items, Windows ads, disk analyzer, duplicates, empty folders, broken shortcuts, repair and scheduled cleaning |
| **Discos** (Disks) | Partitions, SMART health, speed tests, recovering deleted files, cloning and disk images |

Every feature is described in the **[English manual](MANUAL.en.md)**.

![Windows ads screen](docs/anuncios.png)

## Before you use it: what it can delete

- **Cleaned files are really deleted**, not moved to the Recycle Bin. Duplicates, empty folders and broken shortcuts do go to the Recycle Bin.
- Emptying the Recycle Bin (*Papelera de reciclaje*) is **ticked by default** under *Limpieza*. Untick it if you keep things there.
- Items marked ⚠ carry a warning: read it first. Deleting cookies, for example, signs you out of websites.
- Shader and developer caches are rebuilt or downloaded again, so things will be slower the first time afterwards.
- **Discos** contains functions that **erase a whole disk** (format, delete partitions, clone, write an image).
  Windows partitions are protected and dangerous operations make you type a phrase, but check twice which disk you pick.
- Back up anything important. The program is provided as is, without warranty; you use it at your own risk.

## Privacy

Barrendero sends no data anywhere, has no accounts and shows no ads. It only uses the Internet when you ask it to:
*Actualizar programas* (Update programs) calls `winget`, Windows' own package manager, and some repairs use Windows Update.
Its settings and registry backups stay in `%APPDATA%\Barrendero`.

## FAQ

**How do I uninstall it?** If you turned on scheduled cleaning, turn it off first. Then delete `Barrendero.exe` and, if you like, the `%APPDATA%\Barrendero` folder.

**Can I use it without opening the window?** Yes: `Barrendero.exe --auto` runs the automatic cleaning, and `Barrendero.exe --espacio` opens *Hidden space* directly.

**"Compactar" (Compact) does not work with my WSL.** It needs a recent version: run `wsl --update` and try again.

**I found a bug.** Please open an [issue](https://github.com/Marietuno/barrendero/issues), in English or Spanish, with your Windows version and what you were doing. Check that any screenshot does not show personal data.

## Building

You need the GNU flavour of [Rust](https://rustup.rs) and [MinGW-w64](https://www.mingw-w64.org/downloads/), with `gcc` and `windres` in your PATH:

```powershell
rustup default stable-x86_64-pc-windows-gnu
git clone https://github.com/Marietuno/barrendero.git
cd barrendero
.\compilar.bat
```

The result is `Barrendero.exe` in the same folder. Run the tests with `cargo test --release`; some of them inspect your own
PC, but they only read.

| File | Contents |
|---|---|
| `src/cleaner.rs` | What gets cleaned, and how |
| `src/hogs.rs` | The *Hidden space* finder |
| `src/registry.rs`, `src/disks.rs`, `src/ntfs.rs`… | The other features |
| `src/ui/` | The screens (egui) |
| [MANUAL.en.md](MANUAL.en.md) · [LEEME.md](LEEME.md) | Manual in English and in Spanish |
| [CAMBIOS.txt](CAMBIOS.txt) | Changelog (in Spanish) |

## Author and license

Idea and author: **Mario Miras** ([@Marietuno](https://github.com/Marietuno)). Copyright © 2026 Mario Miras.
If you reuse the code, keep the notice in [AUTHORS.md](AUTHORS.md).

[GPL-3.0](LICENSE). You may use, study, change and share it for free; if you distribute a modified version, it must keep the same
license and come with its source code. The libraries it includes and their licenses are listed in [LICENCIAS-TERCEROS.md](LICENCIAS-TERCEROS.md).
