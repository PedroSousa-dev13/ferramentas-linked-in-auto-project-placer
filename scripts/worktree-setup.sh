#!/usr/bin/env bash
# Worktree setup — prepares a fresh git worktree for autonomous agents.
# Idempotent: safe to run every time a worktree is created (Orca).
# Stack: Rust cargo workspace (root) + React/Vite frontend (frontend/, npm).
# This repo has NO env files — secrets live in the Windows Credential Manager (keyring).
set -euo pipefail

CURRENT_ROOT="$(pwd)"
# First line of `git worktree list --porcelain` is the main worktree.
MAIN_ROOT="$(git worktree list --porcelain | awk '/^worktree /{print $2; exit}')"

echo "==> Worktree setup: $CURRENT_ROOT"
echo "    main worktree: $MAIN_ROOT"

# 1) Copy env files from the main worktree when missing here (never overwrite).
#    (Repo uses no .env files; kept as a no-op hook in case one appears.)
for f in .env .env.local .env.development.local; do
  if [ -f "$MAIN_ROOT/$f" ] && [ ! -f "$CURRENT_ROOT/$f" ]; then
    cp "$MAIN_ROOT/$f" "$CURRENT_ROOT/$f"
    echo "    copied $f from main worktree"
  fi
done

# 2) Rust dependencies (frozen lockfile).
cargo fetch

# 3) Frontend dependencies (npm, frozen lockfile).
if [ -f frontend/package-lock.json ]; then
  (cd frontend && npm ci)
else
  echo "    frontend/package-lock.json missing; skipping frontend install"
fi

echo "==> Worktree Ready"
echo "    root:   $CURRENT_ROOT"
echo "    branch: $(git branch --show-current)"