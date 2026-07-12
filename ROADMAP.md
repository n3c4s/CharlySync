# BlackPixel Sync — Roadmap: de sincronizador a Portable Workspace Platform

> Evaluación (2026-07-12) de la visión "Your work follows you. Not your laptop."
> contra el código real de v0.5.0, y plan por fases para llegar ahí sin morir
> en el intento.

## Veredicto

La visión es correcta en su núcleo: el valor diferencial ya construido es el
**híbrido P2P + S3** (velocidad local + disponibilidad permanente), y la
profesionalización es esconder la complejidad, no añadir protocolos. Dos
matizaciones importantes:

1. **La visión describe dos productos distintos.** Uno es una *app local-first*
   (todo lo que corre en el dispositivo: sync, on-demand, perfiles, viaje,
   checkpoints, salud). Otro es un *SaaS* (identidad, workspaces con invitación,
   consola web, SSO, guest links con cuentas, managed cloud, facturación). El
   primero es alcanzable de forma incremental sobre el código actual. El
   segundo exige servidores, operaciones, seguridad y soporte: es una empresa,
   no una feature. **Decisión: agotar el valor local-first primero; el control
   plane es la última fase, no la primera.**

2. **Varias "features de SaaS" tienen versión serverless.** Los share links
   pueden ser URLs prefirmadas de S3 con caducidad (sin backend). El "managed
   cloud" puede empezar siendo un asistente que crea el bucket B2 por el
   usuario. Los checkpoints son copias congeladas de manifiestos que ya
   existen. Explotar esto retrasa años la necesidad de infraestructura propia.

## Qué tenemos ya (v0.5.0) → mapeo a la visión

| Visión | Estado real |
|---|---|
| Hybrid mesh (P2P + S3) | ✅ iroh (QUIC, NAT traversal, LAN) + bucket S3 con layout legible |
| Archivos bajo demanda | 🔜 Bloque 4 planificado (Cloud Files API, crate `cloud-filter`) |
| Versiones anteriores + papelera | ✅ v0.4.0 (área `versions/`, restauración, 10 versiones) |
| Cifrado | ✅ v0.5.0 E2E por carpeta (XChaCha20-Poly1305, clave en credential store) |
| BYO Storage | ✅ Ya funciona con cualquier S3-compatible (B2, R2, Wasabi, MinIO) |
| File browser | ✅ Explorador in-app (navegar, subir, bajar, renombrar, borrar) |
| Progreso/velocidad | ✅ v0.4.0 |
| Salud "Everything is safe" | ❌ Los datos existen (índice + manifiestos); falta la síntesis UX |
| Perfiles/políticas por carpeta | 🟡 Embrión: `enabled`, `encrypted` por carpeta — el patrón ya está |
| Identidad, workspaces, consola web, SSO | ❌ Requiere control plane (Fase 5) |
| Instalador firmado + auto-update | ❌ Tauri updater existe; falta certificado de firma |

## Los tres estados (adoptar ya)

La mejor idea de bajo coste de toda la visión. Con el índice local + los
manifiestos del bucket ya se puede calcular por archivo y por carpeta:

- **Safe** — hay copia verificada en S3 (el manifiesto propio la lista y el
  objeto existe con hash coincidente).
- **Synced** — los demás dispositivos del clúster ya tienen la versión.
- **Available offline** — está físicamente en este disco (trivial hoy; deja de
  serlo con on-demand).

## Plan por fases

### Fase 1 — Producto instalable con confianza (semanas)
Objetivo: que un no-técnico lo use sin entender S3.
- [ ] Dashboard "Everything is safe": síntesis de los 3 estados + "N archivos
      necesitan tu atención" (conflictos ya detectados hoy).
- [ ] Auto-update (tauri-plugin-updater) + instalador firmado (Azure Trusted
      Signing o cert OV; coste ~10 €/mes).
- [ ] Asistente de conexión a Backblaze: pedir solo keyID/appKey y derivar
      endpoint/región automáticamente (parsear `s3.<region>.backblazeb2.com`).
- [ ] Onboarding: detectar Documentos/Escritorio/Proyectos y proponer carpetas.
- [ ] Telemetría de errores opt-in (Sentry o similar).

### Fase 2 — Movilidad (el diferenciador) (1-2 meses)
- [ ] **Bloque 4: archivos bajo demanda** (Cloud Files API / `cloud-filter`).
      Prerequisito de casi todo lo demás. Sesión dedicada.
- [ ] Políticas por elemento: `always_offline | on_demand | cloud_only`
      (extiende el patrón `encrypted` en `FolderConfig`).
- [ ] **Prepare for travel**: botón que hidrata proyectos activos + recientes
      + críticos y reporta cobertura offline estimada.
- [ ] **Make this computer mine / Leave this computer**: perfiles de máquina
      (permanente / temporal / servidor); en temporal: caché limitada, borrado
      seguro al salir, revocación del device (ya hay identidad ed25519 por
      dispositivo — la base existe).
- [ ] Workspace Checkpoints: congelar el conjunto de manifiestos bajo
      `checkpoints/<nombre>/` y "Restore workspace here". Barato con el layout
      actual.

### Fase 3 — Equipos (2-3 meses)
- [ ] Share links serverless: URLs prefirmadas con caducidad
      (`object_store::signer::Signer::signed_url`), copiar y listo.
- [ ] Venue/Site Mode: descubrimiento LAN (iroh ya lo trae), priorizar peers
      locales sobre S3, límites de ancho de banda, "pausa durante el show".
- [ ] Cache node: el agente actual en modo headless (`--managed`) en un NAS/PC
      del venue; se empareja con QR/código.
- [ ] File locking simple (lock advisory en el bucket) para archivos de
      proyecto grandes.

### Fase 4 — Vertical live production
- [ ] App Manifests ("Install approved apps" — manifiesto, no clonado de apps).
- [ ] Preflight/Readiness para show (todo hidratado, hashes verificados).
- [ ] Packs (Live Production / Creative / Executive) = presets de políticas
      sobre el mismo motor. No tocar el core.

### Fase 5 — Control plane (solo si el producto tracciona)
Identidad con OAuth, workspaces con invitación, consola web, guest upload con
análisis, SSO, managed cloud con facturación. Es el salto a empresa: equipo,
infraestructura y soporte. No antes.

## Qué NO hacer (de acuerdo con la visión)
- No sincronizar registro, apps instaladas, cookies, contraseñas, drivers.
- No construir la consola web antes de que exista quién la pida.
- No cerrar el producto al nicho disguise: beachhead, no límite.

## Reglas de producto
- La pantalla principal nunca muestra buckets, peers ni hashes.
- Todo error visible al usuario en lenguaje humano; el detalle técnico, en
  "Avanzado".
- Cada feature nueva debe funcionar sin control plane mientras sea posible.
