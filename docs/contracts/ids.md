# Node identifier contract — OrganEyes
Work order A-10. Authoritative definition of stable node IDs.
Referenced by B-01 (Node struct: stable id, layer enum, label, attributes map).

## Format

```
<kind>:<slug>
```

- `kind`: entity-type tag. `[a-z][a-z0-9-]{0,31}` — starts with a lowercase ASCII
  letter, then lowercase letters, digits, or hyphens. Max 32 chars.
  Examples: `person`, `org`, `product`, `domain`, `regulator`, `filing`, `competitor`, `channel`.
- `slug`: human-meaningful discriminator. `[a-z0-9][a-z0-9-]{0,62}` — starts with a
  lowercase ASCII letter or digit, then lowercase letters, digits, or hyphens. Max 63 chars.
- Separator: exactly one ASCII colon `:`.
- Total ID max length: **96 bytes** (32 + 1 + 63).
- Charset: ASCII only. No Unicode, no whitespace, no uppercase. IDs are case-sensitive
  and are always stored in canonical lowercase form.

The layer (HUMAN / TECHNICAL / JURISDICTIONAL / MARKET) is a separate enum field on
the Node — it is NOT embedded in the ID. Embedding the layer would duplicate state
and break ID stability when a node's layer assignment is corrected.

## Canonicalization (input → canonical ID)

Apply in order; if validation fails after canonicalization, reject the ID:

1. Strip leading/trailing whitespace.
2. Lowercase (ASCII).
3. Replace each maximal run of whitespace or underscores with a single `-`.
4. Validate against the grammar above, plus:
   - exactly one `:`; non-empty `kind` and `slug`
   - no leading/trailing `-` in either segment
   - no `--` (consecutive hyphens) in either segment

Canonicalization is deterministic: the same input always yields the same ID, and a
canonical ID canonicalizes to itself (idempotent).

## Stability rules

- IDs are immutable once assigned. A node's ID never changes.
- IDs are never reused: deleting a node tombstones its ID permanently.
- Two distinct nodes never share an ID (uniqueness enforced by the store, B-02).

## Valid examples

1. `person:sean-jordan`
2. `org:embed-ai-solutions-ltd`
3. `domain:managestrata-ca`

## Invalid examples

1. `Person:Sean-Jordan` — uppercase violates the charset; canonical form would be
   `person:sean-jordan`, but the raw string is not a valid ID as given.
2. `person:` — empty slug.
3. `person:sean jordan` — raw space violates the charset (canonicalization would map it
   to `person:sean-jordan`, which is a *different* valid ID, not this string).

## Rust mapping (for B-01)

`Node.id: String` (or a validated newtype) holding exactly the canonical form above.
Validation is a pure function over bytes; no allocation beyond the `String` itself.
