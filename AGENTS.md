# Ferramentas LinkedIn — Agent Instructions

<!-- Source of truth for all CLI agents. CLAUDE.md and .cursorrules are symlinks
     (or synced copies on Windows) to this file. Keep them in sync. -->

## Project Overview & Tech Stack

- Desktop app (Tauri v2 + Rust) that turns a local Git repo into a LinkedIn post: index the
  project, generate a description with an LLM (BYOK), screenshot the running app, review, and
  only publish after explicit approval. Nothing is published without the approval gate.
- Runtime: Rust stable, edition 2024 · Cargo workspace (lockfile: `Cargo.lock`)
- Frontend: React 19 + Vite 7 + Tailwind 4, TypeScript strict · Package manager: npm (lockfile: `frontend/package-lock.json`)
- Storage: SQLite (sqlx) in `%APPDATA%\com.pedrosousa.ferramentas-linkedin` · Secrets: Windows
  Credential Manager via `keyring` crate — never in the DB, logs, or env files. No `.env` files in this repo.
- Quality gates: `.github/workflows/ci.yml` runs fmt, clippy (`-D warnings`), tests, cargo audit,
  cargo deny (`deny.toml`), and the frontend build.

## Exact Commands (verified)

```sh
# install (frozen lockfile — use this in worktrees)
cargo fetch && (cd frontend && npm ci)

# dev server (Vite on :5173 + app window with hot reload; run from repo root)
npx @tauri-apps/cli dev

# build (installers in target/release/bundle/{msi,nsis}; run from repo root)
npx @tauri-apps/cli build

# lint
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# typecheck (frontend)
cd frontend && npx tsc --noEmit

# full test run
cargo test --workspace

# single crate / single test
cargo test -p <crate> <test_name>

# frontend build (tsc --noEmit + vite build)
cd frontend && npm run build

# security/license audit (needs cargo-audit, cargo-deny installed)
cargo audit && cargo deny check licenses bans
```

## Architecture & Code Conventions

- Cargo workspace, one crate per layer:
  - `crates/domain` — core types and the publish approval gate
  - `crates/storage` — SQLite (sqlx) + keyring
  - `crates/git-index` — repo indexing (`ignore`, `git2`)
  - `crates/llm` — BYOK LLM adapters (`reqwest`)
  - `crates/media` — screenshots and image pipeline (`image`)
  - `crates/publish` — LinkedIn OAuth PKCE + Posts API
  - `crates/app` — Tauri commands, bin `ferramentas-linkedin` (`crates/app/tauri.conf.json`)
- `frontend/src` — React UI (`App.tsx`, `main.tsx`, `components/`, `pages/`, `lib/`); Tauri
  invokes commands via `@tauri-apps/api`.
- Errors: `thiserror` error types per crate; no `unwrap` in library paths that user input reaches.
- Typing: TS `strict: true` in `frontend/tsconfig.json`; Rust warnings are errors in CI
  (`-D warnings`) — keep clippy clean.
- Tests: in-crate `#[cfg(test)]`; SQLite in-memory, HTTP mocked with `wiremock`. The keyring test
  is `#[ignore]`d (touches the real system keyring): `cargo test -p storage -- --ignored`, own
  machine only.
- Clean architecture: clear layer boundaries; no shortcuts that pollute the structure to
  "make it pass".

## Autonomous Execution Rules (CRITICAL)

1. **Plan First:** any task touching >2 files gets a step-by-step plan in `.agent/PLAN.md`
   before code is modified.
2. **Atomic Changes:** small, modular, focused edits. Targeted diffs over whole file rewrites.
3. **Zero-Trust Verification Loop:** after every code change run the typechecker, linter and
   relevant tests above. Fix all errors before finishing. Never declare a task "done" without
   passing verification.
4. **Context Hygiene:** before ending a session, update `.agent/STATE.md` with completed work,
   architectural decisions and pending steps.
5. **Safety Guardrails:** never commit secrets; secrets live only in the system keyring — never
   in tracked files, DB, or logs. Never run destructive commands (`rm -rf`, `git reset --hard`,
   `git push --force`, `DROP TABLE`) without explicit owner approval. Never kill processes by
   image name — find the concrete PID by port (`netstat -ano | findstr :<port>`) and kill only
   that PID. Never publish to LinkedIn from automation without the explicit approval gate.

## Worktree Setup

New worktree: run `bash scripts/worktree-setup.sh` (installs deps with frozen lockfile). It is
idempotent.

## Project-Specific Notes

- Planning docs and decisions live in the project's Obsidian vault (outside the repo).
- README is in Portuguese; code comments and tests use Portuguese identifiers — match the local
  style. New top-level agent docs are in English.
- Canonical remote: `origin` = `PedroSousa-dev13/ferramentas-linked-in-auto-project-placer`,
  default branch `main`, PRs via `gh`.