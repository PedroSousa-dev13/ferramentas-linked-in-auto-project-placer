# Template 01 — Plan a feature (strict technical PRD + task breakdown)

> Use BEFORE coding. Output goes to `.agent/PLAN.md`. No code in this step.

You are planning, not implementing. For the task described below:

1. **Restate the goal** in one sentence and list what is explicitly OUT of scope.
2. **Read the relevant code first** — name the files you inspected and why.
3. **Write a strict technical PRD**: inputs/outputs, data shapes (types), edge
   cases, error cases, and acceptance criteria (testable, not vague).
4. **Break the work into atomic tasks** — each touches ≤2 files, is independently
   verifiable, and has its own verification command (typecheck/lint/test).
5. **Order the tasks** so the project stays green after each one. Mark the task
   that introduces migrations or external calls, if any.
6. **List risks and unknowns** — anything you could not confirm from the code.

Format the result as: `## Goal` / `## Out of scope` / `## PRD` / `## Tasks`
(checkbox list, each with `Files:` and `Verify:`) / `## Risks`.

Task description:
{{TASK_DESCRIPTION}}