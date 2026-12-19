# Template 02 — Execute one atomic task from the plan

> Use per task from `.agent/PLAN.md`. One task = one session = one verification.

Execute ONLY this task from `.agent/PLAN.md`: {{TASK_REFERENCE}}

Rules:
1. Re-read the task's `Files:` and `Verify:` lines before touching anything.
2. Make the smallest change that satisfies the acceptance criteria. Targeted
   diffs; never rewrite a whole file when a small edit works. No refactors
   outside the task scope.
3. Follow the project's typing rules (strict, no `any`) and clean-architecture
   conventions from `AGENTS.md`.
4. **Mandatory verification loop** — run all of these after the change and fix
   every error before reporting:
   - typecheck (e.g. `npx tsc --noEmit`)
   - lint (e.g. `npm run lint`)
   - the task's `Verify:` tests, plus the full test suite if the suite is fast
5. Update `.agent/STATE.md`: task done, what changed, anything pending.
6. Report: files changed, verification output summary, and whether the next task
   is unblocked. Never say "done" with a failing verification.