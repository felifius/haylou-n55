---
name: gerar-build
description: Gera uma versão nova no GitHub (exe assinado, widget e zip) e devolve o link do Release. Só quando o Felipe pedir ou aprovar.
disable-model-invocation: true
---

# Gerar build

O CI (`.github/workflows/build.yml`) só compila quando a mensagem do commit na `main` tem `[build]`, numa tag `v*`, ou quando é disparado à mão. Cada build leva vários minutos e o Felipe não gosta de esperar à toa: confirme que um guia de teste com a versão instalada não resolve antes (skill `guia-de-teste`).

## Passos

1. Confira que o código compila para Windows: `cargo check --target x86_64-pc-windows-gnu --all-targets` (o hook do projeto já faz isso a cada edição de `.rs`).
2. Dispare o build de um destes jeitos:
   - Commit na `main` com `[build]` no fim da mensagem; ou
   - Disparo manual: `gh api -X POST repos/felifius/haylou-n55/actions/workflows/build.yml/dispatches -f ref=main`.
3. Acompanhe: `gh api "repos/felifius/haylou-n55/actions/runs?per_page=1"` (campos `status`, `conclusion`, `html_url`). Não fique em loop curto: espere alguns minutos entre olhadas.
4. Se falhar, leia o log do job que falhou (`gh api repos/felifius/haylou-n55/actions/runs/<id>/jobs`) e corrija.
5. Quando passar, mande o link do Release (`https://github.com/felifius/haylou-n55/releases/latest`) junto com o guia de teste.

Lembretes: o container não consegue baixar os artefatos do Actions; use a página de Releases. O instalador é o `instalar.bat` de dentro do zip.
