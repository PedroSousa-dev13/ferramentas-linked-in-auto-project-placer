import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowRight, FolderOpen, FolderPlus, ListTodo } from "lucide-react";

import {
  Button,
  Card,
  EmptyState,
  Field,
  Input,
  Notice,
  PageHero,
  SectionHeading,
  Select,
} from "../components/ui";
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

  async function pickFolder() {
    try {
      const selected = await open({ directory: true, multiple: false });
      if (typeof selected === "string" && selected) setPath(selected);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <PageHero
        kicker="Projetos"
        title="Os teus projetos"
        body="Regista um projeto local ou um repo Git. Cada projeto tem o seu pipeline de post: indexação → imagens → rascunho → publicação."
      />

      {error && <Notice tone="error">Erro: {error}</Notice>}

      <Card>
        <SectionHeading title="Novo projeto" className="mb-4" />
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="Caminho da pasta" className="sm:col-span-2">
            <div className="flex gap-2">
              <Input
                value={path}
                onChange={(e) => setPath(e.target.value)}
                placeholder="C:\Users\...\meu-projeto"
                className="flex-1"
              />
              <Button
                variant="outline"
                onClick={pickFolder}
                icon={<FolderOpen aria-hidden />}
                aria-label="Abrir explorador de pastas"
                title="Abrir explorador de pastas"
                className="shrink-0 px-3.5"
              />
            </div>
          </Field>
          <Field label="Nome (opcional)">
            <Input value={name} onChange={(e) => setName(e.target.value)} placeholder={path || "meu-projeto"} />
          </Field>
          <Field label="Referência do post">
            <Select value={refKind} onChange={(e) => setRefKind(e.target.value)}>
              <option value="local">Projeto local</option>
              <option value="remote">Repo Git</option>
              <option value="none">Sem referência</option>
            </Select>
          </Field>
          {refKind === "remote" && (
            <Field label="URL do repositório" className="sm:col-span-2">
              <Input
                value={repoUrl}
                onChange={(e) => setRepoUrl(e.target.value)}
                placeholder="https://github.com/..."
              />
            </Field>
          )}
        </div>
        <div className="mt-4">
          <Button onClick={addProject} disabled={busy || !path.trim()} loading={busy} icon={<FolderPlus aria-hidden />}>
            Adicionar
          </Button>
        </div>
      </Card>

      <Card>
        <SectionHeading title="Registados" className="mb-4" />
        {projects === null ? (
          <p className="text-muted">A carregar…</p>
        ) : projects.length === 0 ? (
          <EmptyState
            icon={<ListTodo aria-hidden />}
            title="Ainda não há projetos"
            body="Regista o primeiro projeto acima para arrancar o pipeline de post."
          />
        ) : (
          <ul className="flex flex-col gap-2">
            {projects.map((p) => (
              <li
                key={p.id}
                className="flex flex-wrap items-center justify-between gap-3 rounded-[var(--radius-sm)] bg-bun px-3.5 py-3"
              >
                <span className="min-w-0">
                  <strong className="block truncate">{p.display_name}</strong>
                  <span className="block truncate text-[13px] text-muted">
                    <code>{p.path}</code> · {refText(p.repo_ref)}
                  </span>
                </span>
                <span className="flex shrink-0 gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => indexProject(p.id)}
                    disabled={busy || indexingId !== null}
                    loading={indexingId === p.id}
                  >
                    Indexar
                  </Button>
                  <Button size="sm" onClick={() => navigate(`#/post/${p.id}`)} iconRight={<ArrowRight aria-hidden />}>
                    Pipeline
                  </Button>
                </span>
              </li>
            ))}
          </ul>
        )}
      </Card>
    </div>
  );
}