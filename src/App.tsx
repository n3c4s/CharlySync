import { useEffect, useState } from "react";
import { useStore } from "./store";
import { Sidebar, type View } from "./components/Sidebar";
import { Header } from "./components/Header";
import { SyncProgressBar } from "./components/SyncProgressBar";
import { Dashboard } from "./views/Dashboard";
import { Folders } from "./views/Folders";
import { Devices } from "./views/Devices";
import { Explorer } from "./views/Explorer";
import { Machine } from "./views/Machine";
import { Conflicts } from "./views/Conflicts";
import { DiskClone } from "./views/DiskClone";
import { Settings } from "./views/Settings";
import { ToastContainer } from "./components/Toast";
import { ConfirmDialogHost } from "./lib/confirm";
import { Skeleton } from "./components/ui";

function LoadingSkeleton() {
  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {Array.from({ length: 4 }).map((_, i) => (
          <Skeleton key={i} className="h-[68px] rounded-xl" />
        ))}
      </div>
      <Skeleton className="h-40 rounded-xl" />
    </div>
  );
}

function App() {
  const { ready, coreVersion, init } = useStore();
  const [view, setView] = useState<View>("dashboard");

  useEffect(() => {
    init();
  }, [init]);

  return (
    <div className="flex h-full bg-slate-100 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <Sidebar view={view} onChange={setView} coreVersion={coreVersion} />
      <div className="flex min-w-0 flex-1 flex-col">
        <Header />
        <SyncProgressBar />
        <main className="flex-1 overflow-y-auto px-6 py-5">
          {!ready ? (
            <div className="mx-auto max-w-4xl">
              <LoadingSkeleton />
            </div>
          ) : (
            <div className="mx-auto max-w-4xl">
              {view === "dashboard" && <Dashboard />}
              {view === "folders" && <Folders />}
              {view === "devices" && <Devices />}
              {view === "explorer" && <Explorer />}
              {view === "conflicts" && <Conflicts />}
              {view === "machine" && <Machine />}
              {view === "clone" && <DiskClone />}
              {view === "settings" && <Settings />}
            </div>
          )}
        </main>
      </div>
      <ToastContainer />
      <ConfirmDialogHost />
    </div>
  );
}

export default App;
