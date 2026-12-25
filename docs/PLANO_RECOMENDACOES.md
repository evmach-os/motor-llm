# Recomendações para rodar junto com o jogo: plano

> Pedido do dono (20/12/2026): "trazer recomendações, outras IAs, preferencialmente leves, para sempre ter
> opções boas para 1 GB e 8 GB, para rodar as IAs junto com o jogo". O uso é decisão, tradução e resposta em
> JSON. Ele também pediu compatibilidade com Llama, Nemotron (NVIDIA) e "o novo da Amazon", e preferir o
> Gemma ao Qwen.

## Decisões do dono

| # | Pergunta | Resposta |
|---|---|---|
| R1 | Arquiteturas novas | **Llama + Granite** e **Ministral 3**. O Nemotron 3 Nano (híbrido com Mamba-2) fica de fora. |
| R2 | Modelo padrão (hoje o Gemma 4 E2B) | **Decidido em 20/12/2026: continua o Gemma 4 E2B.** Foi medido lado a lado com o Nemotron 3.5 Bolt E2B (A6) antes da decisão. |
| R3 | Onde os leves rodam junto com o jogo | **Medir e recomendar por modelo**, na CPU e na placa. |
| R4 | Como validar o Llama (o oficial exige aceitar a licença) | Com a **cópia pública idêntica** (`unsloth/Llama-3.2-*-Instruct`). A licença da Meta vale igual. |

## O que a pesquisa achou

Pesquisa de 20/12/2026, conferida na API do Hugging Face.

- **Amazon:** o "novo" é o **Ergo**, um MoE de 1,1 trilhão de parâmetros. Em 8 bits ocupa cerca de 1 TB, então
  não roda em PC. Os modelos pequenos do org `amazon/` não servem: um é para código e os outros são pesquisa
  ou classificadores.
- **NVIDIA:**
  - os **Nemotron 3.5 Bolt E2B/E4B** são Gemma 4 ajustados para ferramentas, JSON e personagens de jogo, com a
    arquitetura `gemma4`: o motor já roda;
  - o **Llama-3.1-Nemotron-Nano-4B** é `llama`: entra com a família do Llama;
  - o Nemotron 3 Nano 4B é `nemotron_h` (Mamba-2) e ficou fora por R1.
- **Meta:** não lançou nada pequeno depois do Llama 3.2 (1B/3B).
- **Qwen:** o Qwen3.5 é um modelo geral, com 201 idiomas no card. A linha de código é outra (Qwen-Coder).

## Etapas

| Etapa | O quê | Como se confere |
|---|---|---|
| A1 | `motor/src/arquiteturas/llama.rs`: `llama`, `granite`, `granitemoehybrid` (só a variante toda de atenção) e `mistral3`/`ministral3` (RoPE YaRN + escala do Llama 4) | `referencia-teste` contra o oficial, camada a camada, na CPU e na placa |
| A2 | A conferência antes de baixar passa a aceitar essas arquiteturas; o download usa só os pesos do índice (a Mistral publica os pesos duas vezes) | `motor/tests/conferir.rs` com os `config.json` reais |
| A3 | Bolt E2B/E4B pelo fluxo da tela (busca, download, teste) | o teste automático e o `referencia-teste` do E2B |
| A4 | Medir cada candidato nas tarefas de NPC: decisão em JSON, tradução e fala, na CPU (7 núcleos) e na placa | `nucleo/examples/medir_npc.rs` → `.docs/validacoes/motor-llm-recomendacoes-2026-12-20/` |
| A5 | Recomendações na tela Modelos, por faixa (~1 GB, ~2–5 GB, ~8 GB): para que servem, licença, números medidos, onde rodar, botão Baixar | validação de ponta a ponta com print |
| A6 | Gemma E2B × Bolt E2B lado a lado, para o dono decidir o padrão (R2) | tabela com as respostas e os números |

## Andamento

| Etapa | Situação |
|---|---|
| A1 | ✅ Contra o oficial (pior camada, CPU/placa), com geração gulosa idêntica nos quatro: Llama 3.2 1B 2,5e-6/6,3e-6 · Granite 4.0 1B 5,9e-6/5,2e-6 · Granite 4.2 3B 2,6e-6/4,9e-6 · Ministral 3 3B 7,4e-6/9,9e-6 |
| A2 | ✅ 18 modelos aceitos (de 29 configs reais) e os recusados com o motivo; o `consolidated.safetensors` (7,3 GB) não é mais baixado |
| A3 | ✅ Bolt E2B × oficial: 2,5e-6/5,8e-6; teste no app: "A capital do Brasil é Brasília.", 121 tok/s. Bolt E4B pelo app: teste ok |
| A4 | ✅ 12 modelos × CPU (7 núcleos) e placa = 24 medidas, JSON válido em todas. Tabela em `docs/DESEMPENHO.md` (Modelos para NPC). Defeitos achados e corrigidos no caminho: o `strftime_now` ignorava o formato (Ministral) e `none` contava como iterável (Granite 4.2) |
| A5 | ✅ "Recomendados para rodar junto com o jogo" na tela Modelos, com as respostas medidas de cada um; validação 26/26 e prints `14-recomendados.png`/`14b-recomendados-leves.png`. Na mesma passada, corrigida a rolagem da janela inteira (D63) |
| A6 | ✅ Medido: Gemma E2B 410 ms/132 tok/s × Bolt E2B 485 ms/127 tok/s, mesma memória. Na decisão medida, o Bolt chamou a guarda e o Gemma fugiu. Com as ferramentas internas, os dois deram 7/7. **O dono manteve o Gemma 4 E2B como padrão** (20/12/2026). |
