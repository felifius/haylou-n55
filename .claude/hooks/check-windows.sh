#!/bin/bash
# Depois de editar um .rs, compila (sem gerar exe) para Windows: pega erros de cfg(windows) antes de gastar um build no GitHub.
f=$(jq -r '.tool_input.file_path // ""')
[[ "$f" == *.rs ]] || exit 0
cd "$CLAUDE_PROJECT_DIR" || exit 0
command -v cargo >/dev/null || exit 0
t=x86_64-pc-windows-gnu
rustup target list --installed 2>/dev/null | grep -qx "$t" || rustup target add "$t" >/dev/null 2>&1 || exit 0
out=$(cargo check --target "$t" --all-targets --message-format short 2>&1) && exit 0
echo "cargo check para Windows falhou depois de editar $f:" >&2
echo "$out" | grep -E '^(error|src/.*error)' | head -30 >&2
exit 2
