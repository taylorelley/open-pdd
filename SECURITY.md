# Security and soundness reports

open-pdd decides what counts as evidence, so a bug that makes it accept something it should reject is a security problem, even when no system is breached.

## What to report privately

Report these privately if they could let unreviewed or unproved work pass as reviewed or proved:

- a way to change a locked file (one listed in `approvals.json` or `pdd.lock`) that `spec-lock` or `pdd_approve.py verify` does not catch;
- a way to forge, replay or alter an approval record, sign-off or signature that `verify` accepts;
- an escape hatch (`assume`, `admit`, `external_body`, `unsafe` and so on) that the `escape-hatch` gate misses;
- a receipt that labels a requirement **proved** when the prover did not check it, or that drops a failing gate;
- a way for an agent to run the human-only `/pdd-approve` command or record an approval.

The guard hook is an early warning, not the enforcement: its own documentation says that a determined agent can get around a text check of shell commands. A bypass of the guard alone is therefore welcome as an ordinary issue, unless the same route also gets past CI.

## How to report

Use GitHub's private vulnerability reporting: on the repository's **Security** tab, choose **Report a vulnerability**. Please include the open-pdd commit, a minimal reproduction (synthetic data only) and what you expected the gate to do.

We aim to acknowledge a report within 7 days. This is a small, early project, so fixes are best effort. We will credit you in the changelog unless you ask us not to.

## Supported versions

open-pdd has not yet had a stable release. Fixes go to `main`; there are no maintained release branches.

## Scope note

open-pdd is a draft toolkit. Its outputs, including a passing receipt, are drafts until a competent person reviews and approves them under the applicant's own processes. A report that open-pdd's process falls short of a standard's objective is welcome, but as a normal issue, not a vulnerability.
