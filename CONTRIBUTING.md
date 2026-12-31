# Contributing

How changes are named, described and labelled here. Repo setup, commands and code style are in
`AGENTS.md`.

The repo uses one vocabulary everywhere: a **type** (what kind of change) and an **area** (which
part of the system). The same words show up in branch names, commit messages, PR titles and labels.
The types are in `.github/scripts/conventions.py`; the areas are the `area:` labels of
`.github/labels.yml`, and that script reads them from there. CI checks every PR title against
both.

## Types

| Type | Use for | Label |
| --- | --- | --- |
| `feat` | new behaviour, a requirement | `type: feature` |
| `fix` | a bug | `type: bug` |
| `refactor` | restructuring without behaviour change | `type: refactor` |
| `perf` | performance | `type: perf` |
| `test` | tests only | `type: test` |
| `docs` | documentation only | `type: docs` |
| `build`, `ci`, `chore`, `revert` | build, CI, tooling, dependencies, reverts | `type: chore` |

`type: security` is applied by hand to vulnerability fixes.

## Areas

An area is both a commit scope and an `area:` label. Leave the scope out when a change is truly
cross-cutting, as one to `tests/` or to the files directly in `src/` often is. A path that doesn't
exist yet is created by the first ticket that needs it.

| Area / scope | Covers | Paths |
| --- | --- | --- |
| `recovery` | the Recovery's lifecycle: the Robot WebSocket, its connection driver, the cancel signal | `src/recovery/` |
| `agents` | agents, graphs and the runner that walks them, prompts | `src/agents/` |
| `gui-agent` | the GUI agent loop, grounding (coordinate spaces, image limits), Recovery actions | `src/gui_agent/` |
| `tools` | the tool registry, Strands tools and hooks | `src/tools/` |
| `providers` | Models, Model providers and their prices | `src/providers/` |
| `auth` | Users, Roles, sessions, Robot keys | `src/auth/`, `src/config/session.rs` |
| `traces` | Trace writes, screenshots in S3, downloads and deletes | `src/traces/` |
| `observability` | OpenTelemetry, the `otel-agent`, SigNoz | `src/observability/`, `docker/observability/` |
| `db` | models and hand-written queries, migrations, the seeder | `src/models/`, `database/`, `build.rs` |
| `web` | Inertia pages and actions, routes, the Run outcome report endpoint | `src/http/`, `src/routes/`, `resources/` |
| `evals` | none here: evals run only on `Reparo`'s `python` branch; the label stays for its issues | |
| `docker` | the Compose stack and the image | `docker/` |
| `ci` | `.github/`, the checks, these conventions | `.github/`, `.pre-commit-config.yaml`, `.jscpd.json`, `clippy.toml`, `deny.toml`, `rust-toolchain.toml` |
| `deps` | dependency bumps (`Cargo.toml`, `Cargo.lock`); labelled `dependencies` | `Cargo.toml`, `Cargo.lock` |
| `skills` | the skills submodule (`.agents/reparo-skills`, from ReparoHome's `skills` branch), `.agents/skills` (its links and this repo's own skills) and the `.claude/skills` link; commit scope only, no label | `.agents/`, `.claude/skills` |

A new area goes into `.github/labels.yml` and the table above in the same PR.

## Commits

```
<type>(<area>)!: <imperative, lowercase summary>

<body: why, not what>

BREAKING CHANGE: <what breaks and how to migrate>
Refs #123
```

- Write the summary in the imperative and start it lowercase (`add`, not `Added`), with no trailing
  period. Aim for 72 characters or fewer; the hard limit is 100.
- Mark breaking changes (robot contract, database schema without a migration path, settings
  renames) with `!` and a `BREAKING CHANGE:` footer.
- Footers: `Refs #N`, `Closes #N`.
- Put work in progress in a draft PR, not under a `wip` scope.

## Branches

- `<type>/<issue>-<slug>`, e.g. `fix/207-report-result`, `feat/215-agent-runner`. Use `feat/`,
  not `feature/`.
- Leave dependency-bot branches as the bot names them.
- `develop` is the default branch, and every PR targets it. There is no release branch.

## Issues

Most issues come from `/to-tickets`, filed with `gh` under a map in ReparoHome. `gh` applies no
labels: add the `type:` label and up to three `area:` labels by hand.

- Write the title as a plain description, with no `Bug:` / `Docs:` prefix: type and area are labels.
- Give enough context to start work without asking: the requirement in ReparoSpecs, current vs.
  expected behaviour, acceptance criteria.

## Pull requests

- Write the title as a Conventional Commit, checked in CI. It becomes the squash commit.
- Add the `type:` and `area:` labels by hand, and `breaking` for a `!`.
- Write the body with the `pr` skill, with `Closes #N`.
- Squash-merge by default. Rebase-merge only when every commit is a reviewable Conventional Commit.
  `develop` takes changes only through a PR, never a force push.

## Labels

Labels are managed as code in `.github/labels.yml`. On push to `develop` they are synced to the
repository, and labels missing from the file are deleted. At the cutover this repo's files replace
`Reparo`'s, labels included, so the file keeps every label `Reparo`'s open issues use. Labels other
than `type:`, `area:`, `breaking` and `dependencies` mark the state of an issue:
`priority: high|low` (unlabelled = normal), `status: blocked|needs-info|needs-design`, and the
GitHub defaults (`good first issue`, `help wanted`, `duplicate`, `invalid`, `wontfix`, `question`).
