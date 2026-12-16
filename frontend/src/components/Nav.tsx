import { navigate } from "../lib/router";

const LINKS = [
  { path: "#/", label: "Projetos" },
  { path: "#/config", label: "Configuração" },
  { path: "#/historico", label: "Histórico" },
  { path: "#/setup", label: "Primeiros passos" },
];

export function Nav({ route }: { route: string }) {
  return (
    <header className="topnav">
      <a
        className="brand"
        href="#/"
        onClick={(e) => {
          e.preventDefault();
          navigate("#/");
        }}
      >
        <span className="dot" aria-hidden /> Ferramentas LinkedIn
      </a>
      <nav aria-label="Principal">
        {LINKS.map((link) => (
          <a
            key={link.path}
            href={link.path}
            aria-current={route === link.path ? "page" : undefined}
            onClick={(e) => {
              e.preventDefault();
              navigate(link.path);
            }}
          >
            {link.label}
          </a>
        ))}
      </nav>
    </header>
  );
}