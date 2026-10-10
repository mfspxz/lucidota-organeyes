# Layers contract — OrganEyes four-layer enum

Work order A-12. Prerequisite: A-09 (seed schema census).

## 1. The enum

OrganEyes models every organization on exactly four first-class layers.
The canonical enum (Rust name suggestion: `Layer`) has four variants:

| Variant | Canonical JSONL string | Covers |
|---|---|---|
| `HUMAN` | `"human"` | people, roles, influence, affiliations, relationships |
| `TECHNICAL` | `"technical"` | products, infrastructure, domains, authentication, data flows |
| `JURISDICTIONAL` | `"jurisdictional"` | entities, regulators, filings, IP, compliance |
| `MARKET` | `"market"` | competitors, customers, channels, partners, pricing |

Layer assignment is a claim about *what aspect of the organization a node
describes*, not a claim about importance. A node belongs to exactly one layer.
Cross-layer relationships are edges, not dual membership.

## 2. Serialization (JSONL)

- Field name: `"layer"`.
- Value: one of the four canonical strings above — lowercase ASCII, exact.
- Example node line:
  `{"id":"n001","label":"Embed AI Solutions Ltd","layer":"jurisdictional",...}`

## 3. Deserialization (strict, deterministic)

- Matching is **exact and case-sensitive**. `"human"` parses; `"HUMAN"`,
  `"Human"`, `" HUMAN"`, `"human "` do not.
- Any value that is not one of the four canonical strings is a **parse error**
  (`unknown_layer`). The offending value MUST be reported verbatim in the error.
- Missing `"layer"` on a node record is a **parse error** (`missing_layer`).
- A `null` or non-string `"layer"` is a **parse error** (`invalid_layer_type`).
- The parser MUST NOT coerce, guess, or default an unknown layer to a
  "closest" variant. Unknown stays unknown; the record is rejected, not repaired.
- Rationale: silent coercion is how a neutral map starts taking sides.

## 4. Contract stability

- The four-variant set is closed for OrganEyes v1. Adding a variant is a
  **breaking contract change**: it requires a contract version bump and a
  migration note in this file. No producer may emit a fifth string and expect
  consumers to accept it.
- Renaming a canonical string is likewise breaking.
- The Rust port MUST implement these exact strings and this exact strictness
  (byte-identical behavior on the four canonical inputs and on representative
  rejects: `"HUMAN"`, `"human "`, `""`, `null`, missing field).

## 5. Worked rejects

| Input `"layer"` value | Verdict |
|---|---|
| `"human"` | parses → `HUMAN` |
| `"technical"` | parses → `TECHNICAL` |
| `"jurisdictional"` | parses → `JURISDICTIONAL` |
| `"market"` | parses → `MARKET` |
| `"HUMAN"` | parse error `unknown_layer` |
| `"human "` | parse error `unknown_layer` |
| `""` | parse error `unknown_layer` |
| `null` | parse error `invalid_layer_type` |
| *(absent)* | parse error `missing_layer` |
| `"social"` | parse error `unknown_layer` |
