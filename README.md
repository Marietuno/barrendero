<h1 align="center">Barrendero</h1>

<p align="center">
  Limpiador y optimizador de Windows: gratis, sin anuncios, sin telemetría y sin instalador.<br>
  <b>Castellano</b> · <a href="README.en.md">English</a>
</p>

<p align="center">
  <a href="https://github.com/Marietuno/barrendero/releases/latest"><b>⬇ Descargar Barrendero.exe</b></a>
</p>

![Pantalla de limpieza](docs/limpieza.png)

Barrendero libera espacio y mantiene al día un PC con Windows. Es **un solo archivo** de unos 10 MB, escrito en Rust:
se abre con doble clic, no instala nada y se borra igual de fácil.

## Empezar

1. Descarga `Barrendero.exe` desde [la última versión](https://github.com/Marietuno/barrendero/releases/latest).
2. Ábrelo con doble clic. El programa no está firmado, así que Windows puede enseñar el aviso «Windows protegió su PC»:
   pulsa *Más información* → *Ejecutar de todas formas*.
3. En **Limpieza**, pulsa *Analizar*. Solo mira: no borra nada.
4. Revisa la lista, desmarca lo que quieras conservar y pulsa *Limpiar*.

**Requisitos:** Windows 10 u 11 de 64 bits. Se desarrolla y se prueba en Windows 11; en Windows 10 debería funcionar, pero
no está comprobado. No necesita administrador salvo para lo marcado con 🛡.

## Qué hace

| Sección | Para qué sirve |
|---|---|
| **Resumen** | Estado del equipo, revisión rápida y acciones rápidas |
| **Limpieza** | Temporales, papelera, navegadores, sombreadores de juegos y cachés de aplicaciones y de herramientas de desarrollo |
| **Registro** | Busca entradas que apuntan a archivos que ya no existen; guarda siempre una copia `.reg` antes de tocar nada |
| **Herramientas → Espacio oculto** | Lo grande que otros limpiadores no ven: discos virtuales de WSL y Docker, restos de compilación, `node_modules`, hibernación, puntos de restauración… |
| **Herramientas** (resto) | Desinstalar y actualizar programas, inicio de Windows, anuncios de Windows, analizador de disco, duplicados, carpetas vacías, accesos rotos, reparación y limpieza programada |
| **Discos** | Particiones, salud SMART, velocidad, recuperar archivos borrados, clonar e imágenes de disco |

El detalle de cada función está en el **[manual (LEEME.md)](LEEME.md)**.

![Anuncios de Windows](docs/anuncios.png)

## Antes de usarlo: qué puede borrar

- **Lo que limpia se borra de verdad**, no va a la papelera. Los duplicados, las carpetas vacías y los accesos rotos sí van a la papelera.
- Vaciar la papelera viene **marcado** de serie en *Limpieza*. Desmárcalo si guardas algo ahí.
- Lo marcado con ⚠ tiene un aviso: léelo antes. Por ejemplo, borrar cookies cierra tus sesiones en las webs.
- Los sombreadores y las cachés de desarrollo se vuelven a crear o a descargar: la primera vez después irá más lento.
- En **Discos** hay funciones que **borran un disco entero** (formatear, eliminar particiones, clonar, escribir una imagen).
  Las particiones de Windows están protegidas y las operaciones peligrosas piden escribir unas palabras, pero comprueba dos veces qué disco eliges.
- Haz copia de lo importante. El programa se ofrece tal cual, sin garantía: lo usas bajo tu responsabilidad.

## Privacidad

Barrendero no envía datos a ningún sitio, no tiene cuentas y no lleva publicidad. Solo usa Internet cuando se lo pides:
*Actualizar programas* llama a `winget`, el gestor de paquetes de Windows, y algunas reparaciones usan Windows Update.
Su configuración y las copias del registro se quedan en `%APPDATA%\Barrendero`.

## Preguntas frecuentes

**¿Cómo lo desinstalo?** Si activaste la limpieza programada, desactívala primero. Después borra `Barrendero.exe` y, si quieres, la carpeta `%APPDATA%\Barrendero`.

**¿Se puede usar sin abrir la ventana?** Sí: `Barrendero.exe --auto` hace la limpieza automática, y `Barrendero.exe --espacio` abre directamente *Espacio oculto*.

**«Compactar» no funciona con mi WSL.** Hace falta una versión reciente: ejecuta `wsl --update` y vuelve a probar.

**¿Está en inglés?** El programa está solo en castellano. La [documentación en inglés](README.en.md) incluye la traducción de los menús.

**He encontrado un fallo.** Cuéntalo en [Issues](https://github.com/Marietuno/barrendero/issues), con tu versión de Windows y lo que estabas haciendo. Antes de adjuntar una captura, mira que no enseñe datos tuyos.

## Compilar

Hace falta [Rust](https://rustup.rs) en su variante GNU y [MinGW-w64](https://www.mingw-w64.org/downloads/), con `gcc` y `windres` en el PATH:

```powershell
rustup default stable-x86_64-pc-windows-gnu
git clone https://github.com/Marietuno/barrendero.git
cd barrendero
.\compilar.bat
```

El resultado queda en `Barrendero.exe`, en la misma carpeta. Las pruebas se lanzan con `cargo test --release`; algunas
examinan tu propio equipo, pero solo leen.

| Archivo | Contenido |
|---|---|
| `src/cleaner.rs` | Qué se limpia y cómo |
| `src/hogs.rs` | Buscador de *Espacio oculto* |
| `src/registry.rs`, `src/disks.rs`, `src/ntfs.rs`… | El resto de funciones |
| `src/ui/` | Las pantallas (egui) |
| [LEEME.md](LEEME.md) · [MANUAL.en.md](MANUAL.en.md) | Manual en castellano y en inglés |
| [CAMBIOS.txt](CAMBIOS.txt) | Cambios de cada versión |

## Autoría y licencia

Idea y autor: **Mario Miras** ([@Marietuno](https://github.com/Marietuno)). Copyright © 2026 Mario Miras.
Si reutilizas el código, conserva el aviso de [AUTHORS.md](AUTHORS.md).

[GPL-3.0](LICENSE). Puedes usarlo, estudiarlo, modificarlo y compartirlo gratis; si repartes una versión modificada, tiene que
llevar la misma licencia e ir con su código. Las bibliotecas que incluye y sus licencias están en [LICENCIAS-TERCEROS.md](LICENCIAS-TERCEROS.md).
