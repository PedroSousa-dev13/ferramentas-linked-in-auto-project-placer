import { FolderKanban, History, Rocket, Settings } from "lucide-react";

import { cx } from "../lib/cx";
import { navigate } from "../lib/router";

const LINKS = [
  { path: "#/", label: "Projetos", icon: FolderKanban },
  { path: "#/config", label: "Configuração", icon: Settings },
  { path: "#/historico", label: "Histórico", icon: History },
  { path: "#/setup", label: "Primeiros passos", icon: Rocket },
];

export function Nav({ route }: { route: string }) {
  return (
    <header className="fixed inset-x-0 top-0 z-50 px-3 pt-3">
      <nav
        aria-label="Principal"
        className="on-ink mx-auto flex h-16 max-w-[1392px] items-center justify-between gap-3 rounded-[var(--radius-md)] bg-ink pr-3 pl-4 shadow-[0_14px_30px_-18px_rgb(0_0_0/0.6)] sm:pl-5"
      >
        <a
          href="#/"
          onClick={(e) => {
            e.preventDefault();
            navigate("#/");
          }}
          className="on-ink inline-flex min-w-0 items-center gap-2.5 rounded-[var(--radius-sm)] text-cream"
        >
          <span className="flex size-9 shrink-0 items-center justify-center rounded-[var(--radius-sm)] bg-ketchup text-cream shadow-[var(--shadow-hard-sm)]">
            <Rocket className="size-[18px]" aria-hidden />
          </span>
          <span className="condensed truncate text-[19px] leading-none tracking-[0.01em] uppercase">
            Ferramentas LinkedIn
          </span>
        </a>

        <nav className="flex items-center gap-1">
          {LINKS.map((link) => {
            const active = route === link.path;
            const Icon = link.icon;
            return (
              <a
                key={link.path}
                href={link.path}
                aria-current={active ? "page" : undefined}
                onClick={(e) => {
                  e.preventDefault();
                  navigate(link.path);
                }}
                className={cx(
                  "inline-flex h-10 items-center gap-2 rounded-[var(--radius-sm)] px-3 text-[14px] font-semibold transition-colors duration-[var(--duration-fast)]",
                  active
                    ? "bg-ketchup text-cream"
                    : "text-on-ink-muted hov:bg-white/10 hov:text-cream",
                )}
              >
                <Icon className="size-4 shrink-0" aria-hidden />
                <span className="hidden md:inline">{link.label}</span>
              </a>
            );
          })}
        </nav>
      </nav>
    </header>
  );
}