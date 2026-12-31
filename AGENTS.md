# ReparoRust

The Rust backend of Reparo, being built here until it reaches parity. `Reparo` (Python) is still
the backend in use. At the cutover this repo's files replace `Reparo`'s through one PR, and this
repo is archived.

## Where things are decided

- **Home**: [ReparoHome](https://github.com/TunixR/ReparoHome) (private), cloned next to this repo
  as `../ReparoHome`. Start every session there: it holds the glossary, the cross-repo ADRs and
  the skills.
- **The map**: [Rust backend](https://github.com/TunixR/ReparoHome/issues/87), the decisions behind
  this port, each with its reasons. Its spec, "Spec: Rust backend", is filed in home, and its
  tickets in this repo.
- **Requirements**: the SRS in [ReparoSpecs](https://github.com/TunixR/ReparoSpecs) (private). Its
  Backend requirements are what parity means. Tests are written from its test cases, but code never
  refers to them: no `FR-nnn` or `TC-nnn` in tests, names or comments. The SRS's `Evidence` field
  names the tests instead.
- **Vocabulary**: home's `GLOSSARY.md`. Use its terms in code, issues and docs.
- **The robot contract**: the "Robot protocol" section of
  [`Reparo`'s `ARCHITECTURE.md`](https://github.com/TunixR/Reparo/blob/develop/ARCHITECTURE.md)
  and home's `GLOSSARY.md` are its only sources. Link to them, never copy them. This backend speaks
  contract version 4 ([home ADR 0006](https://github.com/TunixR/ReparoHome/blob/main/docs/adr/0006-bridges-define-their-recovery-actions.md)).

## Commands

You need Rust (rustup installs the version `rust-toolchain.toml` pins), Docker and
[pre-commit](https://pre-commit.com).

```bash
# Set up
pre-commit install                                       # the checks, before each commit
docker compose -f docker/compose.dev.yaml up -d --wait   # Postgres
cp .env.example .env && cargo run -- key:generate
cargo run -- migrate

# Run
cargo run                      # serves on http://127.0.0.1:8000; /up answers 200
cargo run -- list              # every console command
cargo run -- administrator:add <username>         # an Administrator, asking for the password
cargo run -- robot-key:add <name> <description>   # a Robot key, printed once

# Test
cargo test                     # needs Postgres running
cargo test --test robot        # one test target: tests/robot/ plays the Robot on a real port
cargo test --test web          # tests/web/ plays the User, asking for pages and actions

# Check
pre-commit run --all-files     # everything CI checks, except the tests
```

The first run of the hooks builds `cargo-deny` and `cargo-machete`, which takes a few minutes.

## Layout

One crate, whose library is called `app`. `CONTRIBUTING.md` gives each area its paths.
`src/app.rs` configures the app, and `src/testing.rs` is the same app for tests.

A page or an action takes a route file in `src/routes/` and a handler module in
`src/http/handlers/`, one of each per resource. `src/routes/mod.rs` lists the route files, and
everything inside its `Authenticate` group needs a session. `require_password_change` covers the
whole `web` group, so a new page needs nothing for it. A route for Robots is registered in
`src/app.rs` instead, outside the `web` group: it takes a Robot key, not a session or a CSRF token.
Until the cockpit exists, `src/http/stopgaps.rs` and `resources/views/stopgaps/` draw every page: a
new one needs no view file.

- **Laravel Rust is pinned at `=0.5.0`**, and upgrades are deliberate. Its API changes between minor
  versions, so read the docs of the pinned one, in
  `~/.cargo/registry/src/*/laravel-rust-0.5.0/docs/`.
- **Every test runs on Postgres**, in a transaction that is rolled back, on a copy of the database
  that Laravel migrates. `docker/compose.dev.yaml` pins the Postgres version, for CI too.
- **Start tasks with `laravel::task`.** Clippy refuses `tokio::spawn`, whose task has no Laravel
  context. `unsafe` is forbidden.

## Conventions

Write no comments, in code or in configuration: say it with names, tests and commit messages.

Commits, branches, issues, PRs and labels follow `CONTRIBUTING.md`. Read it before committing or
filing an issue. Target branch: `develop`.

## Skills

`.agents/reparo-skills` is a submodule of ReparoHome's generated `skills` branch. `.agents/skills`
holds one link per shared skill (`<name> -> ../reparo-skills/<name>`) and this repo's own skills,
and `.claude/skills` links to it. Edit shared skills only in ReparoHome; they reach this repo, links
included, when a bump PR is merged. Add a skill only this repo needs as a folder in
`.agents/skills`; it wins over a shared skill of the same name. Clone with
`git clone --recurse-submodules https://github.com/TunixR/ReparoRust.git`, or fill the submodule
later with `git submodule update --init`; without access to ReparoHome it stays empty and the links
dangle.
