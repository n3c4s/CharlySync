<div align="center">

# Blackpixel Sync

**Sincronización de archivos P2P + S3 para Windows y macOS**

*[Read in English](README.md)*

Mantén tus carpetas idénticas en todos tus equipos, automáticamente, sin depender de servicios
de terceros como Dropbox.

[![CI](https://github.com/n3c4s/CharlySync/actions/workflows/ci.yml/badge.svg)](https://github.com/n3c4s/CharlySync/actions/workflows/ci.yml)
[![Release](https://github.com/n3c4s/CharlySync/actions/workflows/release.yml/badge.svg)](https://github.com/n3c4s/CharlySync/actions/workflows/release.yml)
[![Web](https://img.shields.io/badge/web-blackpixel.one-6366f1)](https://blackpixel.one)
[![Plataforma](https://img.shields.io/badge/plataforma-Windows%20%7C%20macOS-0078D6)](#)
[![Licencia](https://img.shields.io/badge/licencia-MIT-green)](#licencia)

[blackpixel.one](https://blackpixel.one)

</div>

---

## ¿Qué es?

Blackpixel Sync es una aplicación de escritorio que sincroniza carpetas entre tus equipos de
forma **automática y continua**. Está pensada para quien trabaja en varios equipos (uno fijo en
casa más uno o varios portátiles, en Windows y/o macOS) y quiere tener siempre los mismos datos
sin pagar suscripciones ni ceder sus archivos a la nube de otros.

- **P2P directo** entre tus equipos mediante [iroh](https://www.iroh.computer/) (QUIC con NAT
  traversal y relays públicos): cuando dos equipos están encendidos a la vez, los archivos viajan
  directamente entre ellos.
- **Relevo S3 opcional** para cuando tus equipos **no coinciden encendidos**: un bucket S3 (o
  compatible: Cloudflare R2, MinIO…) actúa como peer "siempre disponible".
- **Resolución de conflictos estilo Syncthing**: nunca se pierden datos en silencio. Si dos
  equipos editan el mismo archivo a la vez, se conserva una copia `*.sync-conflict-*`.
- **Tus claves, tu confianza**: cada dispositivo tiene una identidad ed25519 y se agrupan en un
  "clúster" con secreto compartido. Las conexiones QUIC van autenticadas mutuamente.

## Descargar

La última versión instalable se publica automáticamente en
**[Releases](https://github.com/n3c4s/CharlySync/releases)** cada vez que se etiqueta una versión
(ver [CI/CD](#cicd-con-github-actions)):

- **Windows**: `Blackpixel Sync_x.y.z_x64-setup.exe` — no requiere permisos de administrador, se
  instala solo para tu usuario.
- **macOS (Apple Silicon)**: `Blackpixel Sync_x.y.z_aarch64.dmg` — ábrelo y arrastra la app a
  `Aplicaciones`.

> **Nota sobre builds sin firmar:** este es un proyecto independiente/open-source sin un
> certificado de firma de código de pago, así que el sistema operativo avisará la primera vez que
> lo ejecutes.
>
> - **Windows SmartScreen**: pulsa **Más información** → **Ejecutar de todas formas**.
> - **macOS Gatekeeper**: clic derecho sobre la app → **Abrir** → **Abrir** otra vez en el
>   diálogo (o ejecuta `xattr -cr "/Applications/Blackpixel Sync.app"` en Terminal). Esto es
>   normal para cualquier app distribuida fuera de la App Store sin certificado de desarrollador
>   de Apple.

## Características

- Interfaz **bilingüe (Español/Inglés)**, con detección automática del idioma del sistema y
  selector manual (también localiza el menú de la bandeja/barra de menús).
- **Modo claro y oscuro**, con selector en la barra lateral.
- Sincronización bidireccional en tiempo real (watcher del sistema de archivos con debounce).
- Índice local en SQLite con hashing **BLAKE3** → deduplicación por contenido.
- **Version vectors** por archivo para detectar ediciones concurrentes.
- Borrados propagados con *tombstones* (no "resucitan" archivos).
- **Pausar/reanudar la sincronización** de cada carpeta de forma individual.
- **Arrastrar y soltar** una carpeta del explorador de archivos/Finder para añadirla.
- Buscador/filtro en las listas de carpetas y dispositivos, notificaciones *toast* y
  confirmaciones antes de eliminar carpetas o dispositivos.
- **Notificaciones nativas del sistema** ante conflictos o errores de sincronización.
- Integración con el sistema: **icono en la bandeja/barra de menús**, cerrar la ventana sigue
  sincronizando en segundo plano, y **arranque automático** opcional al iniciar sesión.
- Credenciales S3 guardadas en el **almacén de credenciales del sistema** (Almacén de
  credenciales de Windows / Llavero de macOS), nunca en texto plano.
- UI moderna (React + Tailwind) con panel de estado, gestión de carpetas/dispositivos,
  resolución de conflictos y mini-gráfico de actividad reciente.

## Arquitectura

```mermaid
flowchart TB
  subgraph PC_A [Equipo de escritorio]
    uiA[UI React] --> coreA[charly-core Rust]
    coreA --> dbA[(SQLite indice)]
    coreA --> watchA[notify watcher]
    watchA --> folderA[Carpeta sincronizada]
  end
  subgraph PC_B [Portatil]
    uiB[UI React] --> coreB[charly-core Rust]
    coreB --> dbB[(SQLite indice)]
  end
  coreA <-->|"iroh QUIC"| coreB
  coreA <-->|relevo cuando offline| s3[(Bucket S3)]
  coreB <-->|relevo cuando offline| s3
  coreA -.->|descubrimiento/relay| relays[Relays publicos iroh]
  coreB -.->|descubrimiento/relay| relays
```

| Componente | Tecnología |
|---|---|
| Backend / motor | Rust |
| Escritorio | [Tauri 2](https://tauri.app/) |
| UI | React + TypeScript + Vite + Tailwind CSS + react-i18next |
| Transporte P2P | iroh (QUIC, relays, descubrimiento) |
| Almacenamiento de respaldo | S3 / S3-compatible vía `object_store` |
| Índice | SQLite (`rusqlite`) + hashing BLAKE3 |

### Estructura del repositorio

```
.
├── crates/charly-core/   # Motor de sincronización puro (sin Tauri), testeable
│   └── src/
│       ├── identity.rs        # Clave del dispositivo (ed25519) + secreto de clúster
│       ├── index.rs           # Escaneo de carpetas + índice SQLite + BLAKE3
│       ├── watcher.rs         # Cambios en tiempo real (notify)
│       ├── versioning.rs      # Version vectors por archivo
│       ├── transport_p2p.rs   # Protocolo de sync sobre iroh/QUIC
│       ├── transport_s3.rs    # Backend S3 (object_store)
│       ├── sync_engine.rs     # Lógica de decisiones de sync y conflictos
│       └── engine.rs          # Orquestador
├── src-tauri/            # App Tauri (comandos + eventos hacia la UI, bandeja, notificaciones)
│   ├── tauri.conf.json        # Configuración compartida
│   ├── tauri.windows.conf.json # Overrides solo Windows (instalador NSIS)
│   └── tauri.macos.conf.json   # Overrides solo macOS (.app / .dmg)
├── src/                  # Frontend React
│   └── i18n/                  # Diccionarios ES/EN (react-i18next)
└── .github/workflows/    # CI (build/check) y Release (instaladores Windows + macOS)
```

> El nombre interno de los *crates* de Rust (`charly-core`) y del protocolo P2P se mantiene
> estable por compatibilidad; el producto de cara al usuario es **Blackpixel Sync**.

## Requisitos para compilar desde el código fuente

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) LTS
- **Windows**: Microsoft C++ Build Tools (necesarios para compilar Rust en Windows); WebView2 ya
  viene preinstalado en Windows 10/11.
- **macOS**: Xcode Command Line Tools (`xcode-select --install`).

## Desarrollo

```bash
# Instalar dependencias del frontend
npm install

# Levantar la app en modo desarrollo (hot-reload de UI + backend)
npm run tauri dev
```

## Compilar el instalador localmente

```bash
npm run tauri build
```

Esto genera, según tu sistema operativo:

```
# Windows
src-tauri/target/release/bundle/nsis/Blackpixel Sync_<version>_x64-setup.exe

# macOS
src-tauri/target/release/bundle/dmg/Blackpixel Sync_<version>_aarch64.dmg
src-tauri/target/release/bundle/macos/Blackpixel Sync.app
```

## CI/CD con GitHub Actions

El repositorio incluye dos workflows en [.github/workflows](.github/workflows):

- **[`ci.yml`](.github/workflows/ci.yml)**: en cada push/PR a `main`, compila el frontend
  (`npm run build`) y valida el workspace de Rust (`cargo check --workspace`) tanto en
  **Windows** como en **macOS**. Rápido, no genera instaladores.
- **[`release.yml`](.github/workflows/release.yml)**: al empujar una etiqueta `vX.Y.Z` (o
  ejecutarlo manualmente desde la pestaña *Actions*), compila los instaladores completos con
  [`tauri-apps/tauri-action`](https://github.com/tauri-apps/tauri-action) en una matriz
  Windows + macOS (Apple Silicon), y publica ambos como borrador de **Release** en GitHub,
  listos para revisar y publicar.

Para sacar una nueva versión:

```bash
git tag v0.2.0
git push origin v0.2.0
```

## Uso (emparejar dos equipos)

1. Abre Blackpixel Sync en el **primer equipo** → **Dispositivos** → *Crear clúster*. Copia el
   código del clúster.
2. En el **segundo equipo** → **Dispositivos** → *Unirse a un clúster* y pega el código.
3. Intercambia los **Node ID** de ambos equipos (botón de copiar) y añádelos como *peers*.
4. En **Carpetas**, añade una carpeta en el primer equipo (o arrástrala desde el explorador de
   archivos/Finder); en el segundo, enlázala con el mismo **ID de carpeta**.
5. (Opcional) En **Ajustes**, configura un bucket **S3** como relevo para cuando los equipos no
   estén encendidos a la vez, y activa el **arranque automático**.

## Privacidad y seguridad

- Las conexiones P2P van cifradas y autenticadas mutuamente por las claves ed25519 de cada
  dispositivo (QUIC/TLS).
- El *secret access key* de S3 se guarda en el almacén de credenciales del sistema operativo.
- No hay servidores intermedios propios: el descubrimiento y los relays usan la infraestructura
  pública de iroh; el contenido siempre viaja cifrado.

## Licencia

MIT. Hecho con cariño por [Blackpixel](https://blackpixel.one).
