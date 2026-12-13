# Tool qualification data (draft)

open-pdd's gates decide what counts as evidence, so in most safety
standards they are a verification tool that needs classifying and possibly
qualifying. This folder holds draft inputs to a tool qualification data
package. None of it has been reviewed by a qualified person **[verify]**,
and none of it is a qualification: the applicant classifies and qualifies
tools under their own processes, with the certification authority where
one is involved.

| File | What it is |
|---|---|
| [tool-operational-requirements.md](tool-operational-requirements.md) | What each gate must detect and what open-pdd must never do, each with the cases or tests that show it |
| [classification.md](classification.md) | Each gate's likely class or level under DO-330, IEC 61508-3, ISO 26262-8, EN 50716 and ED-153 (draft, our reading) |
| [environment.md](environment.md) | The pinned toolchain a qualification run depends on, and the gaps |
| `crates/open-pdd/qualification/known-answers.toml` | The known-answer suite, with planted defects each gate must catch |

Run the suite and keep its report:

```
open-pdd qualify --out qualify-report.md --json qualify-report.json
```

It exits 0 only if every case gives its known answer. CI runs it on every
push (the `gates` job runs `cargo test`, which includes the suite, and the
`qualify` step keeps the report). Keep the report with the verification
record for the open-pdd version used.

The trusted core is kept small so this stays practical: the gates are
deterministic, offline and AI-free, and external tools (provers, coverage
and mutation tools, differential and analysis runs) are inputs with their
own evidence.
