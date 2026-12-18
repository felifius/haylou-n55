#!/bin/bash
# Regra do Felipe: só gerar build no GitHub quando precisar. Pede confirmação antes de
# um commit com [build] ou de disparar o workflow à mão.
cmd=$(jq -r '.tool_input.command // ""')
if [[ "$cmd" == *"git commit"*"[build]"* || "$cmd" == *"/dispatches"* ]]; then
  jq -n '{hookSpecificOutput: {hookEventName: "PreToolUse", permissionDecision: "ask",
    permissionDecisionReason: "Isso gera um build no GitHub. O Felipe pediu build só quando for realmente necessário: já mandou o teste com a versão instalada?"}}'
fi
exit 0
