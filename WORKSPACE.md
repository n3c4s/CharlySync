# Plan: el clon entre PCs (Windows y macOS)

> Objetivo (2026-07-13): sentarme en un PC nuevo —Windows o Mac— y en minutos
> tener mi entorno: carpetas, proyectos, presets y apps, sin reinstalar a mano
> ni pasear pendrives. Construido sobre lo que ya existe en v0.10.0.

## Qué tenemos ya que lo hace posible

- **Motor multiplataforma**: charly-core es Rust puro y el repo ya compila
  para macOS (Apple Silicon); iroh (P2P) y object_store funcionan igual en
  ambos; keyring ya incluye `apple-native`.
- **Los datos ya viajan solos**: carpetas enlazadas por id (P2P directo entre
  PCs, LAN incluida) + conexiones cloud simultáneas con enrutado por carpeta.
  Un PC nuevo con las mismas conexiones y carpetas enlazadas se reconstruye
  completo, con verificación por hash.
- **Filtros por carpeta** (dev/.gitignore, disguise) para que el clon sea
  solo lo necesario.

## Lo que falta, por fases

### Fase A — "Configurar este equipo" (workspace manifest) ← empezar aquí
La pieza clave. Hoy, montar un PC nuevo exige recrear conexiones y enlazar
carpeta a carpeta copiando ids a mano.

- El engine publica en cada conexión un `workspace.json` (cifrable E2E):
  lista de carpetas del workspace (id, nombre, filtros, enrutado, cifrado),
  ajustes declarados y el app-manifest de la Fase B. Sin rutas absolutas:
  las rutas son por-dispositivo.
- En una instalación nueva: añades UNA conexión → botón **"Configurar este
  equipo"** → lee el manifest, propone una ruta base (`~/Sneakernet/…`),
  enlaza todas las carpetas de golpe (herendando filtros/enrutado) y empieza
  a descargar. El P2P se empareja con el QR/código de clúster ya existente.
- Elección por carpeta: completa / bajo demanda (Windows) / omitir.

### Fase B — Apps sin reinstalar a mano (app manifest)
No se clonan binarios ni registro (frágil y peligroso); se declara y se
instala con el gestor de paquetes de cada OS:

- `apps` en el workspace manifest: `{ nombre, winget_id, brew_id, opcional }`.
- Botón **"Instalar apps del workspace"**: en Windows ejecuta `winget install`
  por cada id; en macOS `brew install --cask`. Estado ✓/⚠ por app.
- Editor simple en Ajustes para mantener la lista (d3, Resolume, VS Code…).

### Fase C — Compatibilidad Windows↔Mac de verdad
- **Guardia de nombres**: avisar (y opcionalmente renombrar) archivos con
  caracteres inválidos en Windows (`<>:"|?*`, nombres reservados, espacios
  finales) creados desde Mac; hoy fallarían silenciosamente al bajar.
- Normalización Unicode de nombres (NFC/NFD) entre APFS y NTFS.
- Rutas de carpetas "conocidas" por OS (Documentos, Escritorio) resueltas
  por dispositivo al configurar el equipo.

### Fase D — Perfiles de máquina y salida limpia
- Al configurar: ¿equipo permanente / temporal / servidor de show? El
  temporal no descarga carpetas personales y activa **"Abandonar este
  equipo"**: sube pendientes, borra el workspace local de forma segura y
  revoca el dispositivo del clúster.

### Fase E — On-demand en macOS (más adelante)
El equivalente mac de Cloud Files API es una File Provider extension
(Swift + empaquetado especial): trabajo grande. Hasta entonces, en Mac el
clon usa sync normal + Explorador integrado.

## Qué NO entra (decidido)
Clonar programas instalados, registro/preferencias binarias del sistema,
drivers o licencias: casos extremos infinitos y riesgo alto. Las credenciales
van en un gestor de contraseñas, no en archivos sincronizados.

## Orden de construcción propuesto
1. Fase A completa (manifest + configurar este equipo) — es la que elimina
   el 90% del dolor.
2. Build macOS firmado del estado actual y prueba real Windows↔Mac por P2P
   y por QNAP.
3. Fase C (guardia de nombres) antes de usarlo en producción entre OS.
4. Fase B (apps), luego D, y E cuando el producto lo pida.
