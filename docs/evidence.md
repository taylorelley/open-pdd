# Citing external evidence

A requirement's evidence does not always come from open-pdd's own gates. In
a port, it can be a differential run against the legacy binary, a static
analysis or bounded proof run recorded by another tool, or a proof imported
from elsewhere. open-pdd cites such records per requirement, checks that
each one exists and is unchanged, and lists them in the receipt. It does
not read or judge them: the producing tool and the reviewer do that.

This keeps open-pdd a small, deterministic trusted core with no AI and no
network access, which matters if it is ever put forward for tool
qualification (see [qualification/](qualification/README.md); the DO-330
implications are to be checked **[verify]**).

## 1. Citation format (stable, version 1)

Each citation is an `[[evidence]]` table in the crate's `open-pdd.toml`:

```toml
[[evidence]]
req = "RB-002"                       # a requirement ID defined in intent.md
kind = "diff-run"                    # diff-run | analysis-run | proof-import
id = "DIFF-0001"                     # the producer's record identifier
path = "evidence/DIFF-0001.json"     # the record, relative to open-pdd.toml
sha256 = "e4f5121047095899a846521cbf3768d6cd88072d47477354d42d22c07e2b0a40"
producer = "example-diff-tool"       # the tool that wrote the record
```

| Field | Rule |
|---|---|
| `req` | Must be defined in the intent file (the `evidence` gate fails otherwise). |
| `kind` | One of `diff-run` (a differential run against an oracle, such as a legacy binary), `analysis-run` (a static analysis or bounded proof run), `proof-import` (a proof produced outside open-pdd's prover gates). |
| `id` | The record's own identifier, for example `RUN-0042`. A record may be cited for several requirements; the same `id` may not be cited twice for one requirement. |
| `path` | The record file. It must resolve inside the open-pdd workspace (`[project] workspace`), so evidence is kept in the repository or an evidence bundle checked out into it. |
| `sha256` | SHA-256 of the record file as cited: 64 lowercase hex digits. |
| `producer` | Free text naming the tool, for example `fva` or `safety-analysis-toolkit`. |

Unknown keys are refused. New fields will only ever be optional, so a
citation written for version 1 stays valid.

The record itself can be in any format. open-pdd hashes its bytes and
nothing else.

## 2. What the `evidence` gate checks

`open-pdd check --gate evidence` (a static gate, in the default set) fails
if any citation:

- names a requirement the intent does not define;
- points at a file that does not exist, or that resolves outside the
  workspace (for example through `..` or a symbolic link);
- points at a file whose SHA-256 differs from the citation: the record
  changed after it was cited and reviewed.

Its JSON result lists each citation with a status (`ok`, `missing`,
`outside`, `unreadable`, `changed`). With no citations it passes with
"no external evidence cited".

`open-pdd.toml` is a locked file, so adding or changing a citation is a
locked-file change: the new citation is reviewed (R2) and re-locked like
any other configuration change.

## 3. Writing a citation

Producing tools, or a person, can let open-pdd compute the hash:

```
open-pdd --config <crate> cite --req RB-002 --kind diff-run --id DIFF-0001 \
    --path evidence/DIFF-0001.json --producer example-diff-tool
```

It prints the `[[evidence]]` table for review. It never edits
`open-pdd.toml`.

## 4. In the receipt

Each requirement's "Where" column lists its cited records (kind, id,
producer, path and the start of the hash), and an "External evidence"
section lists every citation in full. The evidence label (proved, tested,
assumed) is still decided at review R1; a citation adds to the evidence for
that label, it does not replace the `trace` gate's checks.

## 5. A proof that code follows a design

`examples/control-grant` cites a `proof-import`: a Lean proof that the Rust
code, as Aeneas translates it, follows the protocol design. open-pdd runs
the design's own checks (the `design` gate) but not this proof, so the
requirement stays *assumed* and the register says what the proof trusts.

## 6. Example

`examples/ring-buffer-kani` cites a differential run for RB-002 and an
analysis run for RB-003. Both records are synthetic, hand-written examples
(they say so in their own text). The tests in
`crates/open-pdd/tests/kani.rs` change each record and check that the gate
fails.
