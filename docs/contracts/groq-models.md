# Groq live model catalog — retrieved list

Retrieved: 2026-10-10T20:42:26Z (UTC)
Source: `GET https://api.groq.com/openai/v1/models` via the Groq skill CLI
(`~/workspace/skills/groq/bin/groq.py models`), authd surrogate exchange,
`custom.groq` credential. Live catalog, not guessed.

## Model IDs (12, sorted)

- allam-2-7b
- canopylabs/orpheus-arabic-saudi
- canopylabs/orpheus-v1-english
- meta-llama/llama-prompt-guard-2-22m
- meta-llama/llama-prompt-guard-2-86m
- openai/gpt-oss-120b
- openai/gpt-oss-20b
- openai/gpt-oss-safeguard-20b
- qwen/qwen3.6-27b
- qwen/qwen3.8-27b
- whisper-large-v3
- whisper-large-v3-turbo

## Notes

- Lane default remains `qwen/qwen3.8-27b` (present in this catalog).
- This list is a point-in-time snapshot; lanes must re-check the catalog
  rather than hard-coding IDs from this file.
- `whisper-large-v3*` are speech models, not chat targets.
- `llama-prompt-guard-2-*` are guard models.

---

## G-04 selection — strongest suitable model for coding/reasoning

Selected: 2026-10-10T~20:55Z (UTC)
Method: filtered the 12-model catalog to chat-capable candidates, then ran a live
codegen probe via the skill CLI (`groq.py chat`, browser UA, authd surrogate).

### Candidates considered
- `openai/gpt-oss-120b` — 120B open-weight, largest chat model in catalog
- `openai/gpt-oss-20b` — smaller sibling
- `qwen/qwen3.8-27b` — existing lane default
- `qwen/qwen3.6-27b`
- Excluded: `whisper-large-v3*` (speech), `llama-prompt-guard-2-*` (guard),
  `canopylabs/orpheus-*` (TTS), `openai/gpt-oss-safeguard-20b` (safety),
  `allam-2-7b` (7B, too small for "strongest").

### Probe
Task: "Write a Python function is_prime(n) ... Output ONLY the function code."
Correctness harness: 11 cases incl. n<2, evens, 97, 2^31-1 (Mersenne prime), 2^31.

| model | correct | CoT leak | verdict |
|---|---|---|---|
| openai/gpt-oss-120b | yes (11/11) | no | **SELECTED** |
| qwen/qwen3.8-27b | yes (11/11) | no | fallback / fast default |
| openai/gpt-oss-20b | yes (11/11) | no | acceptable |
| qwen/qwen3.6-27b | no (exec fail, unicode artifact) | **yes** (`<think>` block) | DISQUALIFIED |

All four responded in ~2-3s each. gpt-oss-120b additionally used the 6k±1 wheel
optimization, indicating stronger algorithmic reasoning, with clean output.

### Decision
- **Primary for coding/reasoning judgment points: `openai/gpt-oss-120b`.**
- **`qwen/qwen3.8-27b` retained** as the fast lane default for simple generations
  (measured clean twice: this probe + G-01's echo/JSON probes).
- `qwen/qwen3.6-27b` is disqualified for agentic use until its CoT leak is resolved.

### Standing rules
- Point-in-time selection; lanes re-check the catalog rather than hard-coding.
- Model output is advisory only — it never mutates authoritative facts (G boundary).
- Every model call is 100% Groq; behavior is recorded in `~/workspace/model-behavior/LEDGER.md`,
  not assumed from spec sheets.
