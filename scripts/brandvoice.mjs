// Rewrites the high-visibility copy in the UNSUPPORTED_ voice: deadpan, blunt,
// a bit rude. Functional strings (field labels, errors with instructions) are
// deliberately left alone -- a sync tool still has to be readable at 3am.
// Run with: node scripts/brandvoice.mjs
import { readFileSync, writeFileSync } from "node:fs";

const COPY = {
  es: {
    "app.ticker":
      "SNEAKERNET_ · TUS ARCHIVOS, TUS MÁQUINAS, TU PROBLEMA · P2P DIRECTO · SIN NUBE AJENA · SIN SUSCRIPCIÓN · NO LEEMOS MANUALES · UNSUPPORTED.ONE",
    "sidebar.tagline": "P2P + BUCKET",
    "sidebar.scrawl": "sin nube.\nsin permiso.",
    "header.defaultDevice": "Máquina sin nombre",
    "header.lastSync": "último pase: {{time}}",
    "header.syncing": "moviendo",
    "header.sync": "Sincronizar",
    "dashboard.heroSafe": "Todo clonado",
    "dashboard.heroSafeSub":
      "{{folders}} carpetas idénticas · {{connections}} enlace(s) vivo(s)",
    "dashboard.heroSyncing": "Moviendo bits",
    "dashboard.heroAttention": "Algo ha petado",
    "dashboard.heroOffline": "A oscuras",
    "dashboard.heroOfflineSub":
      "Ningún transporte vivo. Mira las conexiones en Ajustes.",
    "dashboard.trafficUp": "subido",
    "dashboard.trafficDown": "bajado",
    "dashboard.statFolders": "Carpetas",
    "dashboard.statFiles": "Archivos / Peso",
    "dashboard.statDevices": "Máquinas",
    "dashboard.statTransports": "Transportes",
    "dashboard.activity": "Registro",
    "dashboard.activityChart": "Actividad",
    "dashboard.noActivity":
      "Aquí todavía no ha pasado nada. Añade una carpeta y empareja otra máquina.",
    "dashboard.noChartData": "Sin datos. Aún no has movido nada.",
    "update.title": "Actualizaciones",
    "update.subtitle": "Estás en la v{{version}}. Las descargas van firmadas: si la firma no cuadra, no se instala.",
    "update.check": "Buscar",
    "update.checking": "Mirando…",
    "update.install": "Instalar v{{version}}",
    "update.restart": "Reiniciar",
    "update.idleHint": "Nadie ha mirado todavía si hay algo nuevo.",
    "update.currentHint": "Vas al día. No hay nada más reciente.",
    "update.foundHint": "Hay una v{{version}} esperando.",
    "update.downloading": "Bajando…",
    "update.readyHint": "Instalada. Reinicia para estrenarla.",
  },
  en: {
    "app.ticker":
      "SNEAKERNET_ · YOUR FILES, YOUR MACHINES, YOUR PROBLEM · DIRECT P2P · NOBODY ELSE'S CLOUD · NO SUBSCRIPTION · WE DON'T READ MANUALS · UNSUPPORTED.ONE",
    "sidebar.tagline": "P2P + BUCKET",
    "sidebar.scrawl": "no cloud.\nno permission.",
    "header.defaultDevice": "Unnamed machine",
    "header.lastSync": "last pass: {{time}}",
    "header.syncing": "moving",
    "header.sync": "Sync",
    "dashboard.heroSafe": "All cloned",
    "dashboard.heroSafeSub":
      "{{folders}} folders identical · {{connections}} live link(s)",
    "dashboard.heroSyncing": "Moving bits",
    "dashboard.heroAttention": "Something broke",
    "dashboard.heroOffline": "Lights out",
    "dashboard.heroOfflineSub":
      "No transport alive. Check your connections in Settings.",
    "dashboard.trafficUp": "up",
    "dashboard.trafficDown": "down",
    "dashboard.statFolders": "Folders",
    "dashboard.statFiles": "Files / Size",
    "dashboard.statDevices": "Machines",
    "dashboard.statTransports": "Transports",
    "dashboard.activity": "Log",
    "dashboard.activityChart": "Activity",
    "dashboard.noActivity":
      "Nothing has happened here yet. Add a folder and pair another machine.",
    "dashboard.noChartData": "No data. You haven't moved anything yet.",
    "update.title": "Updates",
    "update.subtitle": "You're on v{{version}}. Downloads are signed: if the signature doesn't match, it doesn't install.",
    "update.check": "Check",
    "update.checking": "Looking…",
    "update.install": "Install v{{version}}",
    "update.restart": "Restart",
    "update.idleHint": "Nobody has looked for anything new yet.",
    "update.currentHint": "You're current. Nothing newer out there.",
    "update.foundHint": "There's a v{{version}} waiting.",
    "update.downloading": "Downloading…",
    "update.readyHint": "Installed. Restart to use it.",
  },
};

for (const [lang, entries] of Object.entries(COPY)) {
  const path = `src/i18n/locales/${lang}.json`;
  const tree = JSON.parse(readFileSync(path, "utf8"));
  for (const [dotted, value] of Object.entries(entries)) {
    const parts = dotted.split(".");
    let node = tree;
    for (const part of parts.slice(0, -1)) node = node[part] ??= {};
    node[parts.at(-1)] = value;
  }
  writeFileSync(path, JSON.stringify(tree, null, 2) + "\n");
  console.log(`${path}: ${Object.keys(entries).length} strings`);
}
