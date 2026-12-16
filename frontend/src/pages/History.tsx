import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

interface PublishJob {
  id: string;
  draft_id: string;
  mode: string;
  status: string;
  receipt: { id: string; url: string | null } | null;
  error: string | null;
  created_at: string;
}

const MODE_LABELS: Record<string, string> = {
  api: "Posts API",
  legacy_api: "ugcPosts legado",
  browser: "Browser (manual)",
  dry_run: "Dry-run",
};

export function History() {
  const [jobs, setJobs] = useState<PublishJob[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    invoke<PublishJob[]>("list_publish_jobs")
      .then(setJobs)
      .catch((e) => {
        setError(String(e));
        setJobs([]);
      });
  }, []);

  return (
    <div>
      <h1>Histórico</h1>
      <p className="muted">Todos os jobs de publicação, com recibo e erro quando existirem.</p>

      {error && <div className="banner err">Erro: {error}</div>}

      <div className="card">
        {jobs === null ? (
          <p className="muted">A carregar…</p>
        ) : jobs.length === 0 ? (
          <p className="muted">Ainda não há publicações registadas.</p>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>Quando</th>
                <th>Modo</th>
                <th>Estado</th>
                <th>Resultado</th>
              </tr>
            </thead>
            <tbody>
              {jobs.map((job) => (
                <tr key={job.id}>
                  <td>{new Date(job.created_at).toLocaleString("pt-PT")}</td>
                  <td>{MODE_LABELS[job.mode] ?? job.mode}</td>
                  <td>
                    <span className={`badge ${job.status === "pending" ? "warn" : job.error ? "err" : "ok"}`}>
                      {job.status}
                    </span>
                  </td>
                  <td>
                    {job.receipt?.url && (
                      <a
                        href={job.receipt.url}
                        onClick={(e) => {
                          e.preventDefault();
                          openUrl(job.receipt!.url!);
                        }}
                      >
                        ver post
                      </a>
                    )}
                    {job.error && <span style={{ color: "var(--color-danger)" }}> {job.error}</span>}
                    {!job.receipt?.url && !job.error && <span className="muted">—</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </div>
  );
}