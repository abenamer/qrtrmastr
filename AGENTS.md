# Agent instructions

Read [docs/index.md](docs/index.md) and the REAS standard, vendored at [standards/reas/standard/index.md](standards/reas/standard/index.md). Keep domain behaviour, states, ports and adapters easy to locate. Verify changes with the actual tools before you report success, and report only the checks that ran. Update the [self-audit](docs/self-audit.md) when a rule's evidence changes. Never read or print a raw mail export; see the Privacy section of CLAUDE.md.

## Execution protocol (REAS 1.9.1-draft)

Follow these five steps, in order, on each implementation task. They bound the work; they do not lower the floor, and the commit protocol of CLAUDE.md stays as it is.

1. **Lock the rules.** Before you write code, name the two to four rule files that apply and the rule identifiers that you follow. Do not open another file of `standards/reas/standard/` while you implement, unless a compiler error names a construct that the locked files do not cover. A rule that you did not lock is an item for the second phase or a note for the maintainer, never a reason to write the first phase again.
2. **Commit to one architecture.** Decide one time, before code: the layout (here it is decided: the three layers with ports and adapters), a runtime enum or a typestate for each state (REAS-STATE-002), and generic adapter parameters or trait objects (REAS-ARCH-006). Do not switch during the task; a reason to switch is a finding for the maintainer.
3. **Phase 1, the working slice.** Implement the domain types, the transitions and the adapters, with one or two happy-path or seam tests for each component at most. No error-chain assertion, no matrix of negative paths, no test of a diagnostic and no doc test yet. The phase ends when the public types and seams compile and its tests pass.
4. **Phase 2, the hardening.** Only then add the failure-mode tests, the invariant tests, the diagnostic checks and the doc tests that REAS-TEST-001 and the locked rules name. Test invariants and typed variants, not a snapshot of a text or of a layout.
5. **Check discipline.** In phase 1 run `cargo check` and the tests of what you changed (`cargo test --lib <module>`, or one test target). Run `scripts/check.sh all` one time, as the final gate after phase 2, before the security review and the commit.

- Do not write a test of phase 2 in phase 1, and do not open a rule file to justify one.
- Do not change the architecture or the shape of a public type in the middle of a task to make a test pass; stop and report.
- **Three strikes.** When a compiler error or a failing test needs changes in more than two files, or a third attempt, stop editing. Report in five lines: the component; what was expected and what was observed; the conflict of a type or a seam at the root; your confidence; the options, with your recommendation. Wait for the maintainer.
