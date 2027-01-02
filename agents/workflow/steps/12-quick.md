---
name: pdd-quick
description: "open-pdd, the short path for small work under the generic profile: draft the requirements, spec and trusted register together, for one review by a person, then code, prove, test and write the receipt."
argument-hint: "<crate-dir> <what you want, in your own words>"
model-invocable: false
---

# The short path

Arguments: `$ARGUMENTS`. The first word is the crate directory; the rest is the request, in the person's own words.

**Prover.** The steps are written for Verus. If `[backend] prover` in `open-pdd.toml` is another, also follow `{{WORKFLOW}}/provers.md`.

Same evidence and same gates as the full workflow, with one review at the start instead of three. Use it for a first version of something small: a few requirements and one or two public functions. Stop and say so, and suggest `/pdd-intent`, when any of these holds:

- the project has a standards profile other than `generic`, or `pdd-agent.json` asks for independent or signed approvals;
- the crate already has approved or locked files (change those with `/pdd-change-request`);
- it needs a protocol design (`01-intent.md` says when);
- the work turns out to need more than about ten requirements, or a part whose behaviour is still being argued about.

In autonomous mode use `/pdd-auto` instead.

## 1. Draft everything a person decides, in one go

1. Ask your questions in one batch, each with your recommended answer. Use the `generic` profile; do not ask about it, but say you used it.
2. If the crate does not exist, create it with `open-pdd --config <crate> init --starter --name "<name>" --package <package>`. It writes a small working project. Replace its example content: none of its requirements are the person's.
3. Write `intent.md` (`{{WORKFLOW}}/steps/01-intent.md`), the spec files and `open-pdd.toml` (`02-spec.md`), and `trusted.md` (`04-boundary.md`), following those steps for content. Do not stop for the separate reviews they end with.
4. Nothing is implemented before the spec is approved. In a starter project, empty the example's code and test files but keep them, with the module declarations in `src/lib.rs`, because that file is locked with the spec. Take `mutants.json` out of `[lock] files` and delete it: step 3 writes the real one, after the lock.
5. Run `python3 {{TOOLS}}/pdd_spec.py check <crate>` and the `verify` gate, and fix what they report. Write the review pack as `03-spec-check.md` says, including the back-translation.

## 2. One review

Show the person the output of `python3 {{TOOLS}}/pdd_spec.py decisions <crate>`, the trusted register and any difference the back-translation found. Then tell them that one command records the reviews of the requirements, the spec and the register together, and wait:

`/pdd-approve <crate> ALL author="<Name> <email>"`

It first shows what would be recorded and a confirmation code; typing it again with `code=<code>` records it. The person supplies the names. You never run it. They also sign off each register entry with `/pdd-approve <crate> TCB-nn`, before or after.

## 3. Code, tests, receipt

Follow `05-prove.md`, `06-tests.md` and `07-receipt.md` without stopping between them. From here the files are locked, and a change to one needs a change request like any other.

## Finish

Report as `07-receipt.md` says. If the crate has code no prover checks, the review left is R7: `/pdd-approve <crate> R7 author="<Name> <email>"`.
