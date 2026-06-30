<div align="center">

# Blackpixel Sync

**Sincronización de archivos P2P + S3 para Windows**

Mantén tus carpetas idénticas en todos tus PCs, automáticamente y sin depender de servicios de terceros como Dropbox.

[![Web](https://img.shields.io/badge/web-blackpixel.one-6366f1)](https://blackpixel.one)
[![Plataforma](https://img.shields.io/badge/plataforma-Windows-0078D6)](#)
[![Licencia](https://img.shields.io/badge/licencia-MIT-green)](#licencia)

[blackpixel.one](https://blackpixel.one)

</div>

---

## ¿Qué es?

Blackpixel Sync es una aplicación de escritorio que sincroniza carpetas entre tus equipos
de forma **automática y continua**. Está pensada para quien trabaja en varios PCs (un equipo
fijo en casa + portátiles) y quiere tener siempre los mismos datos sin pagar suscripciones ni
ceder sus archivos a la nube de otros.

- **P2P directo** entre tus equipos mediante [iroh](https://www.iroh.computer/) (QUIC con
  NAT traversal y relays públicos): cuando dos PCs están encendidos, los archivos viajan
  directamente entre ellos.
- **Relevo S3 opcional** para cuando tus equipos **no coinciden encendidos**: un bucket S3
  (o compatible: Cloudflare R2, MinIO…) actúa como peer "siempre disponible".
- **Resolución de conflictos estilo Syncthing**: nunca se pierden datos. Si dos equipos
  editan el mismo archivo a la vez, se conserva una copia `*.sync-conflict-*`.
- **Tus claves, tu confianza**: cada dispositivo tiene una identidad ed25519 y se agrupan en
  un "cluster" con secreto compartido. Las conexiones QUIC van autenticadas mutuamente.

## Características

- Sincronización bidireccional en tiempo real (watcher del sistema de archivos con debounce).
- Índice local en SQLite con hashing **BLAKE3** → deduplicación por contenido.
- **Version vectors** por archivo para detectar ediciones concurrentes.
- Borrados propagados con *tombstones* (no "resucitan" archivos).
- Integración con Windows: **icono en la bandeja**, cierre a bandeja (sigue sincronizando en
  segundo plano) y **arranque automático** opcional al iniciar sesión.
- Credenciales S3 guardadas en el **Almacén de credenciales de Windows**, nunca en texto plano.
- UI moderna (React + Tailwind) con panel de estado, gestión de carpetas/dispositivos y
  resolución de conflictos.

## Arquitectura

```mermaid
flowchart TB
  subgraph PC_A [PC Casa]
    uiA[UI React] --> coreA[charly-core Rust]
    coreA --> dbA[(SQLite indice)]
    coreA --> watchA[notify watcher]
    watchA --> folderA[Carpeta sincronizada]
  end
  subgraph PC_B [Laptop]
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
| UI | React + TypeScript + Vite + Tailwind CSS |
| Transporte P2P | iroh (QUIC, relays, descubrimiento) |
| Almacenamiento de respaldo | S3 / S3-compatible vía `object_store` |
| Índice | SQLite (`rusqlite`) + hashing BLAKE3 |

### Estructura del repositorio

```
.
├── crates/charly-core/   # Motor de sincronización puro (sin Tauri), testeable
│   └── src/
│       ├── identity.rs        # Clave del dispositivo (ed25519) + secreto de cluster
│       ├── index.rs           # Escaneo de carpetas + índice SQLite + BLAKE3
│       ├── watcher.rs         # Cambios en tiempo real (notify)
│       ├── versioning.rs      # Version vectors por archivo
│       ├── transport_p2p.rs   # Protocolo de sync sobre iroh/QUIC
│       ├── transport_s3.rs    # Backend S3 (object_store)
│       ├── sync_engine.rs     # Lógica de decisiones de sync y conflictos
│       └── engine.rs          # Orquestador
├── src-tauri/            # App Tauri (comandos + eventos hacia la UI)
└── src/                  # Frontend React
```

> El nombre interno de los *crates* de Rust (`charly-core`) y del protocolo P2P se mantiene
> estable por compatibilidad; el producto de cara al usuario es **Blackpixel Sync**.

## Requisitos para compilar

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) LTS
- **Microsoft C++ Build Tools** (necesarios para compilar Rust en Windows)
- WebView2 (ya viene preinstalado en Windows 10/11)

## Desarrollo

```bash
# Instalar dependencias del frontend
npm install

# Levantar la app en modo desarrollo (hot-reload de UI + backend)
npm run tauri dev
```

## Compilar el instalador

```bash
npm run tauri build
```

El instalador NSIS (instalación por usuario, sin permisos de administrador) se genera en:

```
src-tauri/target/release/bundle/nsis/Blackpixel Sync_0.1.0_x64-setup.exe
```

## Uso (emparejar dos PCs)

1. Abre Blackpixel Sync en el **primer PC** → **Dispositivos** → *Crear cluster*. Copia el
   código del cluster.
2. En el **segundo PC** → **Dispositivos** → *Unirse a un cluster* y pega el código.
3. Intercambia los **Node ID** de ambos equipos (botón de copiar) y añádelos como *peers*.
4. En **Carpetas**, añade una carpeta en el primer PC; en el segundo, enlázala con el mismo
   **ID de carpeta**.
5. (Opcional) En **Ajustes**, configura un bucket **S3** como relevo para cuando los equipos
   no estén encendidos a la vez, y activa el **arranque automático**.

## Privacidad y seguridad

- Las conexiones P2P van cifradas y autenticadas mutuamente por las claves ed25519 de cada
  dispositivo (QUIC/TLS).
- El *secret access key* de S3 se guarda en el Almacén de credenciales de Windows.
- No hay servidores intermedios propios: el descubrimiento y los relays usan la
  infraestructura pública de iroh; el contenido siempre viaja cifrado.

## Licencia

MIT. Hecho con cariño por [Blackpixel](https://blackpixel.one).
