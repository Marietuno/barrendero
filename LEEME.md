# Manual de Barrendero

**Castellano** · [English](MANUAL.en.md) · [Volver a la portada](README.md)

Limpiador y optimizador de Windows hecho a medida: sin anuncios, sin telemetría y sin instalador.
Es un único archivo: **Barrendero.exe** (doble clic para abrirlo). Vale para cualquier PC con Windows 10 u 11 de 64 bits:
basta con copiar ese archivo; no lleva rutas fijas de ningún equipo y la configuración se guarda aparte en cada uno.

## Qué hace

**Resumen**: estado del equipo (Windows, procesador, gráficas, RAM, discos), *Revisión rápida* (basura + registro + inicio
de una vez) y acciones rápidas (vaciar papelera, liberar RAM, vaciar DNS, crear punto de restauración).

**Limpieza**: marca lo que quieras, pulsa *Analizar* (solo mira) y luego *Limpiar*.
- Windows: temporales, papelera, miniaturas, iconos, caché de Internet, volcados de memoria, informes de errores, logs,
  Optimización de distribución, Windows Update, Prefetch, documentos recientes, portapapeles, DNS, registros de eventos,
  caché de sombreadores DirectX/NVIDIA/AMD y la que guarda cada juego o emulador por su cuenta (`cache\shaders`,
  `cache\pipelines`), instaladores de controladores.
- Navegadores: Chrome, Edge, Brave, Vivaldi, Opera, Opera GX y Firefox (caché, historial, cookies, sesión…).
- Aplicaciones: Discord, Steam (incluida la caché de sombreadores de cada biblioteca), Epic, Riot, Battle.net, Teams,
  VS Code, Spotify, OBS, Java, Logitech G HUB, npm, pip, NuGet, Gradle, Bun, Yarn, uv, Cargo, Go, Scoop, Unreal; instaladores
  de actualizaciones ya usados y caché de otras aplicaciones (Electron).
- Carpetas personalizadas y exclusiones (en *Opciones*), y botón *Excluir* en la lista de archivos.
- Cookies a conservar (en *Opciones*): al limpiar cookies se mantienen las de las webs que elijas.
- CBS.log (log de Windows Update, puede ocupar GB): se libera deteniendo un momento el Instalador de módulos,
  salvo si hay una actualización pendiente de reinicio (entonces avisa de que reinicies).
- Si un programa está abierto, pregunta si cerrarlo o limpiar sin él.
- ⚠ = tiene aviso (léelo antes de marcar). 🛡 = necesita administrador.

**Registro**: busca entradas que apuntan a archivos que ya no existen (11 categorías). Antes de reparar guarda siempre
una copia `.reg`, que se puede restaurar desde *Copias de seguridad*. Las entradas de programas desinstalados salen
sin marcar para revisarlas una a una.

**Herramientas**
- Programas: desinstalar (incluidas apps de la Tienda), quitar entradas huérfanas, exportar la lista.
- Actualizar programas: busca versiones nuevas con winget (incluido en Windows) y las instala.
- Espacio oculto: busca cosas grandes que no son basura normal y deja elegir qué hacer con cada una: discos virtuales de
  WSL (los compacta sin perder nada), restos de compilación de Rust (conserva los .exe), `node_modules`, extensiones viejas
  de VS Code, restos atascados en la papelera, Windows Sandbox y cachés grandes de programas que Barrendero no conoce.
  Mira en todos los discos fijos (como mucho 25 s por disco; si no da tiempo, lo avisa) y en Escritorio y Documentos aunque
  estén movidos u OneDrive. Además: hibernación (desactivar o reducir), memoria virtual, límite de los puntos de restauración y Windows.old.
- Anuncios de Windows: quita sugerencias del Inicio, anuncios de la pantalla de bloqueo, ID de publicidad,
  publicidad del Explorador, Bing en la búsqueda… (reversible, solo para tu usuario).
- Inicio: programas al arrancar (activar/desactivar como el Administrador de tareas), tareas programadas y servicios.
- Analizador de disco: qué carpetas y archivos ocupan más, y por tipo.
- Duplicados (por contenido exacto o por nombre y tamaño), carpetas vacías y accesos directos rotos.
- Puntos de restauración: ver, crear y borrar.
- Borrador de espacio libre (1, 3 o 7 pasadas).
- Reparación: SFC, DISM, chkdsk, restablecer red, reiniciar Explorador, liberar RAM…
- Limpieza programada: diaria, semanal o al iniciar sesión, sin abrir ventanas (`Barrendero.exe --auto`).

**Discos** (casi todo necesita abrir Barrendero como administrador)
- Discos y particiones: mapa de cada disco y, por partición, abrir, cambiar letra o nombre, comprobar y reparar errores,
  desfragmentar/optimizar, marcar sectores dañados (chkdsk /r), ampliar o reducir, formatear, eliminar y crear.
  Las particiones de Windows están protegidas; formatear o eliminar pide escribir una palabra para confirmar.
- Salud y velocidad: estado SMART, temperatura, desgaste, horas y errores; test de velocidad (secuencial y 4K);
  test de superficie (busca sectores dañados, solo lectura); y *Diagnosticar*, que explica por qué un disco va lento
  (espacio, fragmentación, TRIM, plan de energía, calor, USB…) con botón para arreglarlo.
- Recuperar archivos: búsqueda rápida en NTFS (nombre, carpeta, fecha y estado de cada archivo borrado) y búsqueda
  profunda por tipo (fotos, PDF, Office/ZIP, vídeo, 7z) para USB, tarjetas o unidades formateadas. Lo recuperado se guarda
  siempre en otra unidad. En SSD, lo borrado suele perderse pronto por TRIM.
- Clonar e imágenes: disco → imagen .img, imagen → disco y disco → disco, con verificación y saltando sectores dañados.
  El disco de Windows no se clona en caliente: para él está *Copia del sistema* (imagen de Windows con wbadmin).

## Dónde guarda sus datos

`%APPDATA%\Barrendero` (antes `Limpiador`, se traslada sola): configuración (`config.json`), copias del registro y registro de limpiezas automáticas.

## Compilar

Doble clic en `compilar.bat`. Necesita Rust (variante GNU) y MinGW-w64 en el PATH; los pasos están en el
[README](README.md#compilar). Si al lado de esta carpeta existe `herramientas` (las herramientas comunes del autor), usa esas.
Pruebas de solo lectura: `cargo test --release -- --nocapture`.
