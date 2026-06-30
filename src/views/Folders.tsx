import { useState } from "react";
import { Folder, FolderPlus, Link2, RefreshCw, Trash2 } from "lucide-react";
import { useStore } from "../store";
import { api } from "../lib/api";
import {
  Badge,
  Button,
  Card,
  CopyButton,
  EmptyState,
  Input,
  SectionTitle,
} from "../components/ui";
import { formatBytes } from "../lib/format";

export function Folders() {
  const { folders, refreshFolders } = useStore();
  const [mode, setMode] = useState<null | "new" | "link">(null);
  const [path, setPath] = useState("");
  const [label, setLabel] = useState("");
  const [linkId, setLinkId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const pick = async () => {
    const dir = await api.pickDirectory();
    if (dir) {
      setPath(dir);
      if (!label) setLabel(dir.split(/[\\/]/).filter(Boolean).pop() ?? dir);
    }
  };

  const reset = () => {
    setMode(null);
    setPath("");
    setLabel("");
    setLinkId("");
    setError(null);
  };

  const submit = async () => {
    if (!path || !label) return;
    setBusy(true);
    setError(null);
    try {
      if (mode === "link") {
        await api.addLinkedFolder(linkId.trim(), path, label);
      } else {
        await api.addFolder(path, label);
      }
      await refreshFolders();
      reset();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const remove = async (id: string) => {
    await api.removeFolder(id);
    await refreshFolders();
  };

  const scan = async (id: string) => {
    await api.scanFolder(id);
    await refreshFolders();
  };

  return (
    <div className="space-y-5">
      <SectionTitle
        title="Carpetas sincronizadas"
        subtitle="Las carpetas se enlazan entre dispositivos por su identificador."
        action={
          <div className="flex gap-2">
            <Button variant="ghost" onClick={() => setMode("link")}>
              <Link2 size={15} /> Enlazar
            </Button>
            <Button onClick={() => setMode("new")}>
              <FolderPlus size={15} /> Añadir
            </Button>
          </div>
        }
      />

      {mode && (
        <Card className="space-y-3 p-4">
          <p className="text-sm font-medium text-slate-200">
            {mode === "link" ? "Enlazar carpeta existente" : "Añadir carpeta nueva"}
          </p>
          {mode === "link" && (
            <div>
              <label className="mb-1 block text-xs text-slate-400">
                Identificador de carpeta (cópialo del otro dispositivo)
              </label>
              <Input
                value={linkId}
                onChange={(e) => setLinkId(e.target.value)}
                placeholder="p.ej. k3f9x2…"
              />
            </div>
          )}
          <div>
            <label className="mb-1 block text-xs text-slate-400">Ruta local</label>
            <div className="flex gap-2">
              <Input
                value={path}
                onChange={(e) => setPath(e.target.value)}
                placeholder="C:\\Users\\tu\\Documentos"
              />
              <Button variant="subtle" onClick={pick}>
                Elegir…
              </Button>
            </div>
          </div>
          <div>
            <label className="mb-1 block text-xs text-slate-400">Nombre</label>
            <Input
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder="Documentos"
            />
          </div>
          {error && <p className="text-xs text-rose-400">{error}</p>}
          <div className="flex justify-end gap-2">
            <Button variant="ghost" onClick={reset}>
              Cancelar
            </Button>
            <Button
              onClick={submit}
              disabled={busy || !path || !label || (mode === "link" && !linkId.trim())}
            >
              {busy ? "Guardando…" : "Guardar"}
            </Button>
          </div>
        </Card>
      )}

      {folders.length === 0 && !mode ? (
        <EmptyState
          icon={<Folder size={36} />}
          title="No hay carpetas todavía"
          hint="Añade una carpeta para empezar a indexar y sincronizar su contenido."
        />
      ) : (
        <div className="space-y-3">
          {folders.map((f) => (
            <Card key={f.id} className="p-4">
              <div className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <Folder size={16} className="text-indigo-300" />
                    <p className="truncate text-sm font-semibold text-slate-100">
                      {f.label}
                    </p>
                    <Badge tone={f.enabled ? "green" : "slate"}>
                      {f.enabled ? "activa" : "pausada"}
                    </Badge>
                  </div>
                  <p className="mt-1 truncate text-xs text-slate-500">{f.path}</p>
                  <div className="mt-2 flex items-center gap-3 text-xs text-slate-400">
                    <span>{f.stats.file_count} archivos</span>
                    <span>·</span>
                    <span>{formatBytes(f.stats.total_bytes)}</span>
                    <span>·</span>
                    <span className="flex items-center gap-1">
                      id: <code className="text-slate-300">{f.id}</code>
                      <CopyButton value={f.id} label="" />
                    </span>
                  </div>
                </div>
                <div className="flex shrink-0 gap-2">
                  <Button variant="ghost" onClick={() => scan(f.id)}>
                    <RefreshCw size={14} />
                  </Button>
                  <Button variant="danger" onClick={() => remove(f.id)}>
                    <Trash2 size={14} />
                  </Button>
                </div>
              </div>
            </Card>
          ))}
        </div>
      )}
    </div>
  );
}
