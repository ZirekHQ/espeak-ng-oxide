## Summary

<!-- What does this change do, and why? Name the C function it mirrors, if any. -->

## Checklist

- [ ] PR title is a [Conventional Commit](https://www.conventionalcommits.org/) with the issue id (`fix: … (#123)`)
- [ ] `cargo fmt`, `cargo clippy -- -D warnings` and the panic-lint ratchet pass
- [ ] Tests added or updated; golden ceilings lowered where counts dropped
- [ ] `CHANGELOG.md` updated under `[Unreleased]`
- [ ] Docs (`README.md`, `PUBLISHING.md`, doc comments) match the change

## Org rules

<!-- See https://github.com/ZirekHQ/.github/blob/main/AGENTS.md. Tick each box, or say why it does not apply. -->

- [ ] Adds nothing derived from eSpeak NG (code, data files, rules or recorded output), except in espeak-ng-oxide or as an edit to the current Kurmanji data in eDeng's `edeng-kmr` that adds no newly derived material.
- [ ] Any new language data names its source and licence.
- [ ] Makes this change in the repository that owns the feature (see `docs/architecture.md` in ZirekHQ/.github).
