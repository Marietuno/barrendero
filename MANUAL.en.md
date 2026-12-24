# Barrendero manual

[Castellano](LEEME.md) · **English** · [Back to the front page](README.en.md)

The program is in Spanish. Each section below gives the Spanish name you will see on screen, followed by its meaning.

**On-screen signs:** ⚠ = has a warning, read it before ticking · 🛡 = needs administrator rights
(*Abrir como administrador*, bottom left).

## Words you will need

| On screen | Meaning | On screen | Meaning |
|---|---|---|---|
| Analizar | Analyze (only looks) | Limpiar | Clean |
| Buscar | Search | Borrar / Eliminar | Delete |
| Ver | View | Excluir | Exclude |
| Compactar | Compact | Ejecutar | Run |
| Cancelar | Cancel | Opciones | Settings |

## Resumen (Overview)

PC status (Windows, processor, graphics cards, RAM, disks), *Revisión rápida* (quick check: junk, registry and startup in
one go) and quick actions: empty the Recycle Bin, free RAM, flush DNS, create a restore point.

## Limpieza (Cleaning)

Tick what you want, press *Analizar* and then *Limpiar*.

- **Windows:** temporary files, Recycle Bin, thumbnails, icons, Internet cache, memory dumps, error reports, logs, Delivery
  Optimization, Windows Update, Prefetch, recent documents, clipboard, DNS, event logs, DirectX/NVIDIA/AMD shader caches,
  the shader caches each game or emulator keeps for itself, and leftover driver installers.
- **Browsers:** Chrome, Edge, Brave, Vivaldi, Opera, Opera GX and Firefox (cache, history, cookies, session…).
- **Applications:** Discord, Steam (including per-library shader caches), Epic, Riot, Battle.net, Teams, VS Code, Spotify,
  OBS, Java, Logitech G HUB, npm, pip, NuGet, Gradle, Bun, Yarn, uv, Cargo, Go, Scoop, Unreal; used update installers and
  the caches of other Electron apps.
- Custom folders and exclusions (in *Opciones*), plus an *Excluir* button in the file list.
- Cookies to keep (in *Opciones*): the sites you choose stay signed in when cookies are cleaned.
- CBS.log (a Windows Update log that can reach several GB) is freed by briefly stopping the Windows Modules Installer,
  unless an update is waiting for a restart; in that case it tells you to restart.
- If a program is open, it asks whether to close it or clean without it.

## Registro (Registry)

Looks for entries pointing to files that no longer exist (11 categories). A `.reg` backup is always saved before repairing
and can be restored from *Copias de seguridad* (Backups). Entries of uninstalled programs are left unticked so you can
review them one by one.

## Herramientas (Tools)

- **Programas** (Programs): uninstall, including Store apps; remove orphaned entries; export the list.
- **Actualizar programas** (Update programs): finds and installs new versions with winget, which comes with Windows.
- **Inicio** (Startup): programs that start with Windows (on/off, as in Task Manager), scheduled tasks and services.
- **Espacio oculto** (Hidden space): finds large things that are not ordinary junk and lets you decide on each one.
  - WSL virtual disks, which it compacts without losing anything inside.
  - Rust build leftovers (the finished `.exe` files are kept), `node_modules` and old VS Code extensions.
  - Leftovers stuck in the Recycle Bin, Windows Sandbox, and large caches of programs Barrendero does not know.
  - It searches every fixed drive, for at most 25 seconds each, and tells you if it ran out of time. Desktop and Documents
    are found even if they were moved or are in OneDrive.
  - Also: hibernation (turn off or shrink), virtual memory, the restore point limit and Windows.old.
- **Anuncios de Windows** (Windows ads): turns off Start suggestions, lock screen ads, the advertising ID, Explorer ads,
  Bing in search… Reversible, and only for your user.
- **Analizador de disco** (Disk analyzer): which folders, files and file types take up the most space.
- **Duplicados, Carpetas vacías, Accesos rotos** (Duplicates, Empty folders, Broken shortcuts): duplicates are matched by
  exact content or by name and size.
- **Restauración** (Restore points): view, create and delete.
- **Borrador de disco** (Free space wiper): overwrites free space with 1, 3 or 7 passes.
- **Reparación** (Repair): SFC, DISM, chkdsk, network reset, restart Explorer, free RAM…
- **Limpieza programada** (Scheduled cleaning): daily, weekly or at sign-in, without opening a window (`Barrendero.exe --auto`).

## Discos (Disks)

Almost everything here needs Barrendero to be opened as administrator.

- **Disks and partitions:** a map of each disk. For each partition: open, change letter or name, check and repair errors,
  defragment/optimize, mark bad sectors (`chkdsk /r`), extend or shrink, format, delete and create. Windows partitions are
  protected, and formatting or deleting asks you to type a word to confirm.
- **Health and speed:** SMART status, temperature, wear, hours and errors; speed test (sequential and 4K); surface test
  (looks for bad sectors, read-only); and *Diagnosticar* (Diagnose), which explains why a disk is slow and offers a fix.
- **Recover files:** quick NTFS search (name, folder, date and condition of each deleted file) and deep search by type
  (photos, PDF, Office/ZIP, video, 7z) for USB sticks, cards or formatted drives. Recovered files are always saved to a
  different drive. On SSDs, deleted data is usually lost soon because of TRIM.
- **Cloning and images:** disk → `.img`, `.img` → disk and disk → disk, with verification and skipping bad sectors.
  The Windows disk is not cloned while in use; *Copia del sistema* (System copy) makes a Windows image with wbadmin instead.

## Where it keeps its data

`%APPDATA%\Barrendero`: settings (`config.json`), registry backups and the log of automatic cleanings.
