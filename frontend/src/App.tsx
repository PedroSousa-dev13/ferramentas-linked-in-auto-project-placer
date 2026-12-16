import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Nav } from "./components/Nav";
import { navigate, useHashRoute } from "./lib/router";
import { Config } from "./pages/Config";
import { History } from "./pages/History";
import Home from "./pages/Home";
import { Post } from "./pages/Post";
import { Projects } from "./pages/Projects";
import { Setup } from "./pages/Setup";

function Placeholder({ route }: { route: string }) {
  return (
    <div className="card">
      <h2>Página em refactorização</h2>
      <p className="muted">
        A rota <code>{route}</code> fica disponível na fatia (d) do plano de interface (ADR-016).
      </p>
      <button className="btn secondary" onClick={() => navigate("#/")}>
        ← Voltar aos projetos
      </button>
    </div>
  );
}

export default function App() {
  const route = useHashRoute();
  const [profileCount, setProfileCount] = useState<number | null>(null);

  async function refreshProfileCount() {
    try {
      const list = await invoke<{ id: string }[]>("list_llm_profiles");
      setProfileCount(list.length);
    } catch {
      setProfileCount(0);
    }
  }

  useEffect(() => {
    refreshProfileCount();
  }, []);

  const needsSetup = profileCount !== null && profileCount === 0;

  // Sem perfil LLM não há geração: a app arranca sempre no /setup (ADR-016).
  useEffect(() => {
    if (needsSetup && route !== "#/setup") navigate("#/setup");
  }, [needsSetup, route]);

  if (profileCount === null) {
    return (
      <main className="page">
        <p>A carregar…</p>
      </main>
    );
  }

  return (
    <>
      <a className="skip-link" href="#main">
        Saltar para o conteúdo
      </a>
      <Nav route={route} />
      <main id="main" className="page">
        {route === "#/setup" || needsSetup ? (
          <Setup
            onDone={async () => {
              await refreshProfileCount();
              navigate("#/");
            }}
          />
        ) : route === "#/" ? (
          <Projects />
        ) : route === "#/legado" ? (
          <Home />
        ) : route === "#/config" ? (
          <Config />
        ) : route === "#/historico" ? (
          <History />
        ) : route.startsWith("#/post/") ? (
          <Post projectId={route.slice("#/post/".length)} />
        ) : (
          <Placeholder route={route} />
        )}
      </main>
    </>
  );
}