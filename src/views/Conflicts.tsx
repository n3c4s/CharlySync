import { useEffect, useState } from "react";
import { GitMerge, FileWarning } from "lucide-react";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Button, Card, EmptyState, SectionTitle } from "../components/ui";
import type { ConflictEntry } from "../lib/types";

export function Conflicts() {
  const { folders } = useStore();
  const [folderId, setFolderId] = useState<string>("");
  const [conflicts, setConflicts] = useState<ConflictEntry[]>([]);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!folderId && folders.length > 0) setFolderId(folders[0].id);
  }, [folders, folderId]);

  const load = async (id: string) => {
    if (!id) return;
    setLoading(true);
    try {
      setConflicts(await api.listConflicts(id));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load(folderId);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folderId]);

  const resolve = async (conflictRel: string, keepConflict: boolean) => {
    await api.resolveConflict(folderId, conflictRel, keepConflict);
    await load(folderId);
  };

  return (
    <div className="space-y-5">
      <SectionTitle
        title="Resolución de conflictos"
        subtitle="Cuando dos equipos editan el mismo archivo a la vez, se conserva una copia de conflicto."
        action={
          folders.length > 0 ? (
            <select
              value={folderId}
              onChange={(e) => setFolderId(e.target.value)}
              className="rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm text-slate-200 outline-none focus:border-indigo-500"
            >
              {folders.map((f) => (
                <option key={f.id} value={f.id}>
                  {f.label}
                </option>
              ))}
            </select>
          ) : undefined
        }
      />

      {folders.length === 0 ? (
        <EmptyState
          icon={<GitMerge size={32} />}
          title="No hay carpetas"
          hint="Añade una carpeta para poder detectar conflictos."
        />
      ) : loading ? (
        <p className="text-sm text-slate-500">Cargando…</p>
      ) : conflicts.length === 0 ? (
        <EmptyState
          icon={<GitMerge size={32} />}
          title="Sin conflictos"
          hint="Todo está sincronizado sin colisiones en esta carpeta."
        />
      ) : (
        <div className="space-y-3">
          {conflicts.map((c) => (
            <Card key={c.conflict_rel} className="p-4">
              <div className="flex items-start gap-3">
                <FileWarning size={18} className="mt-0.5 text-amber-300" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium text-slate-100">
                    {c.original_rel}
                  </p>
                  <p className="mt-0.5 truncate text-xs text-slate-500">
                    Copia en conflicto: {c.conflict_rel}
                  </p>
                </div>
              </div>
              <div className="mt-3 flex justify-end gap-2">
                <Button variant="ghost" onClick={() => resolve(c.conflict_rel, false)}>
                  Descartar copia
                </Button>
                <Button onClick={() => resolve(c.conflict_rel, true)}>
                  Conservar esta versión
                </Button>
              </div>
            </Card>
          ))}
        </div>
      )}
    </div>
  );
}
