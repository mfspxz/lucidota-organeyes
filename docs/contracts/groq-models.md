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
