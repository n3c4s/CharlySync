import { useEffect, useState } from "react";
import { GitMerge, FileWarning } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useStore } from "../store";
import { api } from "../lib/api";
import { Button, Card, EmptyState, SectionTitle, Skeleton } from "../components/ui";
import { toast } from "../lib/toast";
import type { ConflictEntry } from "../lib/types";

export function Conflicts() {
  const { t } = useTranslation();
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
    toast.success(t("conflicts.resolveSuccess"));
    await load(folderId);
  };

  return (
    <div className="space-y-5">
      <SectionTitle
        title={t("conflicts.title")}
        subtitle={t("conflicts.subtitle")}
        action={
          folders.length > 0 ? (
            <select
              value={folderId}
              onChange={(e) => setFolderId(e.target.value)}
              className="rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-700 outline-none focus:border-indigo-500 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-200"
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
          title={t("conflicts.noFoldersTitle")}
          hint={t("conflicts.noFoldersHint")}
        />
      ) : loading ? (
        <div className="space-y-3">
          {Array.from({ length: 3 }).map((_, i) => (
            <Skeleton key={i} className="h-[72px] rounded-xl" />
          ))}
        </div>
      ) : conflicts.length === 0 ? (
        <EmptyState
          icon={<GitMerge size={32} />}
          title={t("conflicts.noConflictsTitle")}
          hint={t("conflicts.noConflictsHint")}
        />
      ) : (
        <div className="space-y-3">
          {conflicts.map((c) => (
            <Card key={c.conflict_rel} className="p-4">
              <div className="flex items-start gap-3">
                <FileWarning size={18} className="mt-0.5 text-amber-500 dark:text-amber-300" />
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium text-slate-900 dark:text-slate-100">
                    {c.original_rel}
                  </p>
                  <p className="mt-0.5 truncate text-xs text-slate-500 dark:text-slate-500">
                    {t("conflicts.conflictCopy", { name: c.conflict_rel })}
                  </p>
                </div>
              </div>
              <div className="mt-3 flex justify-end gap-2">
                <Button variant="ghost" onClick={() => resolve(c.conflict_rel, false)}>
                  {t("conflicts.discard")}
                </Button>
                <Button onClick={() => resolve(c.conflict_rel, true)}>
                  {t("conflicts.keep")}
                </Button>
              </div>
            </Card>
          ))}
        </div>
      )}
    </div>
  );
}
