# Error and diagnostic conventions — organeyes

Defined 2026-10-10 (work order A-16). Referenced by B-09 (store error handling)
and D-16 (CLI error output). All `organeyes` binaries and libraries follow this.

## Principles

1. **Errors go to stderr, never stdout.** Stdout carries only machine-readable
   success output (JSONL records, HTML board). A diagnostic must never corrupt
   a downstream parse.
2. **No panics on user input.** `unwrap`/`expect` on input data is forbidden.
   Parse failures are `anyhow::bail!`, propagated with context.
3. **Every parse error carries a 1-based line number.** JSONL is the on-disk
   format; the line number is the operator's address into the file.
4. **Model-judgment failures are errors, not fallbacks.** A failed Groq call
   never silently degrades to a heuristic — it errors with `E_JUDGE`.

## Exit codes

| Code | Meaning | Source |
|---|---|---|
| 0 | Success | — |
| 1 | Runtime error: IO failure, unexpected internal error | anyhow propagation |
| 2 | CLI usage error: bad flags, missing args | clap default — do not override |
| 3 | Data error: JSONL parse or validation failure | store / ingest |
| 4 | Integrity error: hash-chain or receipt verification failure | finding log, verify paths |
| 5 | Judge error: Groq call failed, boundary violation, non-conforming model output | judge boundary |

`fn main() -> anyhow::Result<()>` stays the shape: an unhandled `Err` exits 1
with anyhow's `Error: ...` chain on stderr. Commands that need codes 3–5 catch
their typed errors and call `std::process::exit` explicitly.

## Line-numbered parse errors (human form)

Canonical format on stderr:

```
organeyes: <path>:<line>: error[<CODE>]: <detail>
```

- `<line>` is **1-based**, counting every physical line including blanks
  (blank lines are skipped during parse but keep their numbers).
- `<CODE>` is from the error-code vocabulary below.
- `<detail>` is one clause, no trailing period, identifiers in single quotes.

Example:

```
organeyes: data/nodes.jsonl:41: error[E_DUP]: duplicate id 'acme-corp'
```

In Rust, always attach context at the parse site (existing pattern in
`store.rs`):

```rust
let raw: RawNode = serde_json::from_str(line)
    .with_context(|| format!("parsing node line {}", i + 1))?;
anyhow::bail!("node line {}: duplicate id '{}'", i + 1, raw.id);
```

## JSONL error objects (machine form)

With `--diagnostics jsonl`, every diagnostic is also emitted to stderr as one
JSON object per line (same line-delimited discipline as the data format):

```json
{"ts":"2026-10-10T19:00:00Z","level":"error","code":"E_DUP","file":"data/nodes.jsonl","line":41,"message":"duplicate id 'acme-corp'"}
```

Fields: `ts` (RFC3339 UTC), `level` (`error` | `warn`), `code`, `file`
(omitted when not file-bound), `line` (omitted when not line-bound),
`message` (the same `<detail>` as the human form). Warnings use
`level: "warn"` and never change the exit code.

## Error-code vocabulary

| Code | Exit | Meaning |
|---|---|---|
| `E_USAGE` | 2 | CLI usage error (clap) |
| `E_IO` | 1 | File/IO failure: missing file, permission, write error |
| `E_PARSE` | 3 | Line is not valid JSON |
| `E_SCHEMA` | 3 | Valid JSON, wrong shape: missing/ mistyped field |
| `E_DUP` | 3 | Duplicate id within one file |
| `E_REF` | 3 | Dangling reference: edge endpoint not in node set |
| `E_VOCAB` | 3 | Value outside the controlled vocabulary (layer, relation, confidence) |
| `E_INTEGRITY` | 4 | Hash-chain break, receipt signature/anti-replay rejection |
| `E_JUDGE` | 5 | Groq call failed, model output rejected by the boundary, non-Groq provider attempted |

Codes are stable API: adding a code is fine, renaming or reassigning one is a
breaking change and needs a work order.

## anyhow discipline

- Use `.with_context(|| ...)` at every fallible boundary (file read, line
  parse, chain verify). Context strings name the file and line.
- Never `format!` an error twice: context at the site, bail at the decision.
- The top-level handler prints the full anyhow chain (`{:?}`) in human mode so
  the operator sees every context layer.

## Done-state check

`docs/contracts/errors.md` defines exit codes, line-numbered parse errors,
and JSONL error objects; B-09 and D-16 reference this document. ✅
