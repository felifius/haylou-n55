---
name: guia-de-teste
description: Escreve um guia de teste TESTE-<assunto>.md, em português, para o Felipe testar uma função do app no PC dele. Use antes de pedir qualquer teste ou de gerar um build novo.
---

# Guia de teste para o Felipe

O Felipe testa tudo no Windows dele e prefere receber um roteiro em `.md`, agrupando vários testes de uma vez.

## Regras

1. **Primeiro com o que ele já tem instalado.** Se dá para testar com a versão atual (por exemplo com `n55.exe` ou `haylou-n55.exe <comando>`), o guia usa isso. Só peça uma build nova se não houver outro jeito (ver a skill `gerar-build`).
2. Português simples, frases curtas, passos numerados na ordem em que ele vai fazer.
3. Cada passo diz o que ele deve ver e pede uma resposta curta: `(sim / não)` ou ✅ / ❌ / observação.
4. Comandos em bloco de código, do jeito que ele digita no `cmd` dentro da pasta do app.
5. Se o teste usa a linha de comando, lembre de fechar o app antes (ícone da bandeja > Sair), senão dá erro 10048.
6. Diga exatamente o que ele deve mandar de volta (as linhas `resposta:`, o arquivo `%APPDATA%\haylou-n55\log.txt`, um print).
7. Separe em partes: a parte principal pela janela do app e um plano B pela linha de comando, que ele só faz se a principal falhar.
8. Termine com uma seção "Observação" quando houver um limite conhecido (por exemplo, algo que o app ainda não consegue ler do fone).
9. Nada de atalhos de teclado novos: o Felipe não quer.

## Onde salvar

Salve em `/mnt/project-files/haylou-n55/TESTE-<assunto>.md` (pasta compartilhada do projeto) e anexe o arquivo na resposta. Exemplos do formato: `TESTE-toques.md`, `TESTE-v1.3.md` na mesma pasta.
