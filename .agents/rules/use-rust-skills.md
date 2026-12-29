---
trigger: always_on
---

# Mandatory Rust Skills Usage

Whenever editing, reviewing, debugging, or refactoring any Rust code (`.rs` or `Cargo.toml`) in this project:
1. Consult `.agents/skills/rust-skills/SKILL.md` first.
2. Open and apply the relevant rule files under `.agents/skills/rust-skills/rules/<id>.md`.
3. When reporting review findings or fixes, cite the matching rule id (for example `err-no-unwrap-prod`, `own-borrow-over-clone`, `anti-empty-catch`).
