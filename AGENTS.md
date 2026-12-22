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

## State

Nothing is built yet. The first ticket lays out the app (Laravel Rust, pinned at `=0.2.0`), the CI
and the pre-commit checks. Until then the repo holds its conventions, labels and skills.

## Conventions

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
