import { useEffect, useState } from "react";
import { useStore } from "./store";
import { Sidebar, type View } from "./components/Sidebar";
import { Header } from "./components/Header";
import { Dashboard } from "./views/Dashboard";
import { Folders } from "./views/Folders";
import { Devices } from "./views/Devices";
import { Conflicts } from "./views/Conflicts";
import { Settings } from "./views/Settings";

function App() {
  const { ready, coreVersion, init } = useStore();
  const [view, setView] = useState<View>("dashboard");

  useEffect(() => {
    init();
  }, [init]);

  return (
    <div className="flex h-full bg-slate-950 text-slate-100">
      <Sidebar view={view} onChange={setView} coreVersion={coreVersion} />
      <div className="flex min-w-0 flex-1 flex-col">
        <Header />
        <main className="flex-1 overflow-y-auto px-6 py-6">
          {!ready ? (
            <p className="text-sm text-slate-500">Cargando…</p>
          ) : (
            <div className="mx-auto max-w-4xl">
              {view === "dashboard" && <Dashboard />}
              {view === "folders" && <Folders />}
              {view === "devices" && <Devices />}
              {view === "conflicts" && <Conflicts />}
              {view === "settings" && <Settings />}
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

export default App;
