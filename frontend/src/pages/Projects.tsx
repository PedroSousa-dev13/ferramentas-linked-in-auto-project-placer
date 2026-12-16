import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { navigate } from "../lib/router";

interface Project {
  id: string;
  path: string;
  display_name: string;
  repo_ref: string | { Remote: string };
}

function refText(ref: Project["repo_ref"]): string {
  if (typeof ref === "string") return ref;
  return `Git: ${ref.Remote}`;
}

export function Projects() {
  const [projects, setProjects] = useState<Project[] | null>(null);
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [refKind, setRefKind] = useState("local");
  const [repoUrl, setRepoUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [indexingId, setIndexingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function refresh() {
    try {
      setProjects(await invoke<Project[]>("list_projects"));
    } catch (e) {
      setError(String(e));
      setProjects([]);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function addProject() {
    setBusy(true);
    setError(null);
    try {
      await invoke("add_project", {
        path,
        displayName: name || path,
        repoRefKind: refKind,
        repoUrl: refKind === "remote" ? repoUrl : null,
      });
      setPath("");
      setName("");
      setRepoUrl("");
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function indexProject(id: string) {
    setIndexingId(id);
    setError(null);
    try {
      await invoke("index_project", { projectId: id });
      navigate(`#/post/${id}`);
    } catch (e) {
      setError(String(e));
    } finally {
      setIndexingId(null);
    }
  }

  return (
    <div>
      <h1>Projetos</h1>
      <p className="muted">
        Regista um projeto local ou um repo Git. Cada projeto tem o seu pipeline de post:
        indexação → imagens → rascunho → publicação.
      </p>

      {error && <div className="banner err">Erro: {error}</div>}

      <div className="card">
        <h2>Novo projeto</h2>
        <div className="form-row">
          <label className="field" style={{ flexBasis: 280 }}>
            Caminho da pasta
            <input
              className="input"
              value={path}
              onChange={(e) => setPath(e.target.value)}
              placeholder="C:\Users\...\meu-projeto"
            />
          </label>
          <label className="field">
            Nome (opcional)
            <input
              className="input"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={path || "meu-projeto"}
            />
          </label>
          <label className="field">
            Referência do post
            <select className="input" value={refKind} onChange={(e) => setRefKind(e.target.value)}>
              <option value="local">Projeto local</option>
              <option value="remote">Repo Git</option>
              <option value="none">Sem referência</option>
            </select>
          </label>
          {refKind === "remote" && (
            <label className="field">
              URL do repositório
              <input
                className="input"
                value={repoUrl}
                onChange={(e) => setRepoUrl(e.target.value)}
                placeholder="https://github.com/..."
              />
            </label>
          )}
          <button className="btn" onClick={addProject} disabled={busy || !path.trim()}>
            Adicionar
          </button>
        </div>
      </div>

      <div className="card">
        <h2>Registados</h2>
        {projects === null ? (
          <p className="muted">A carregar…</p>
        ) : projects.length === 0 ? (
          <p className="muted">Ainda não há projetos registados.</p>
        ) : (
          <ul className="checklist">
            {projects.map((p) => (
              <li key={p.id} className="done" style={{ justifyContent: "space-between" }}>
                <span>
                  <strong>{p.display_name}</strong>
                  <br />
                  <span className="muted" style={{ fontSize: 13 }}>
                    <code>{p.path}</code> · {refText(p.repo_ref)}
                  </span>
                </span>
                <span style={{ display: "inline-flex", gap: 8, flexShrink: 0 }}>
                  <button
                    className="btn secondary small"
                    onClick={() => indexProject(p.id)}
                    disabled={busy || indexingId !== null}
                  >
                    {indexingId === p.id ? "A indexar…" : "Indexar"}
                  </button>
                  <button className="btn small" onClick={() => navigate(`#/post/${p.id}`)}>
                    Abrir pipeline →
                  </button>
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>

      <p className="muted" style={{ fontSize: 13 }}>
        <a href="#/legado" onClick={(e) => { e.preventDefault(); navigate("#/legado"); }}>
          UI antiga (em transição — remove na fatia e)
        </a>
      </p>
    </div>
  );
}