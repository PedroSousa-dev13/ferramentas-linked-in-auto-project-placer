import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink, Inbox } from "lucide-react";

import { Badge, Card, EmptyState, Notice, PageHero } from "../components/ui";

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
    <div className="flex flex-col gap-6">
      <PageHero
        kicker="Histórico"
        title="Histórico"
        body="Todos os jobs de publicação, com recibo e erro quando existirem."
      />

      {error && <Notice tone="error">Erro: {error}</Notice>}

      <Card>
        {jobs === null ? (
          <p className="text-muted">A carregar…</p>
        ) : jobs.length === 0 ? (
          <EmptyState
            icon={<Inbox aria-hidden />}
            title="Ainda não há publicações"
            body="Quando publicares um post, o job aparece aqui com o recibo."
          />
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full border-collapse text-[13px]">
              <thead>
                <tr className="border-b-2 border-[var(--color-line)] text-left">
                  <th className="px-2 py-2 font-semibold">Quando</th>
                  <th className="px-2 py-2 font-semibold">Modo</th>
                  <th className="px-2 py-2 font-semibold">Estado</th>
                  <th className="px-2 py-2 font-semibold">Resultado</th>
                </tr>
              </thead>
              <tbody>
                {jobs.map((job) => (
                  <tr key={job.id} className="border-b border-[var(--color-line)]">
                    <td className="px-2 py-2 whitespace-nowrap">
                      {new Date(job.created_at).toLocaleString("pt-PT")}
                    </td>
                    <td className="px-2 py-2">{MODE_LABELS[job.mode] ?? job.mode}</td>
                    <td className="px-2 py-2">
                      <Badge tone={job.status === "pending" ? "mustard" : job.error ? "ketchup" : "pickle"}>
                        {job.status}
                      </Badge>
                    </td>
                    <td className="px-2 py-2">
                      {job.receipt?.url && (
                        <a
                          href={job.receipt.url}
                          onClick={(e) => {
                            e.preventDefault();
                            openUrl(job.receipt!.url!);
                          }}
                          className="inline-flex items-center gap-1 font-semibold text-ketchup-ink hover:underline"
                        >
                          <ExternalLink className="size-3.5" aria-hidden /> ver post
                        </a>
                      )}
                      {job.error && <span className="text-ketchup-ink"> {job.error}</span>}
                      {!job.receipt?.url && !job.error && <span className="text-muted">—</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </div>
  );
}