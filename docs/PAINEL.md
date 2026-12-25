# Painel de depuração do motor

> **Hoje (19/12/2026), o painel é parte do app de PC.** As telas **Conversa** e **Depuração** do
> `EvMachMotorLLM.exe` (React + @evmach/ui) fazem o que este documento descreve, e qualquer pedido pode ser
> depurado, inclusive os que chegam pelo gRPC com `detalhe = DEPURACAO`. O servidor antigo (`painel/`, porta
> 8090), a página HTML e o motor como cliente gRPC (`trabalhador`) eram da fase de estudo. Foram removidos
> em 19/12/2026, com cópia em `.backup/legado-fase-estudo-2026-12-19.zip`. Continuam valendo
> as seções **Os parâmetros**, **Como ler os números** e **Registro em disco** (`dados\registros\*.jsonl`).

Uma página local para conversar com qualquer modelo carregado no motor e **ver tudo o que acontece por
dentro**: o prompt renderizado, cada token com seus candidatos, o tempo de cada camada, a memória de
geração e quanto o resultado muda em outro formato numérico. Feito para testar fine-tuning, pesos
trocados e modelos novos.

```
┌──────────────── navegador ────────────────┐
│ http://127.0.0.1:8090                      │  chat + logs (HTML/JS embutido no binário)
└──────────────┬─────────────────────────────┘
               │ HTTP: /api/pedidos · /api/historico · /api/eventos (SSE)
┌──────────────▼─────────────────────────────┐
│ PAINEL  (container evmach-proto-motor-painel) │  servidor gRPC :50051 + HTTP :8090
│ grava tudo em /dados/sessoes/*.jsonl       │  (volume evmach-proto-motor-dados)
└──────────────▲─────────────────────────────┘
               │ gRPC Painel.Conectar — stream nos dois sentidos
               │ (o MOTOR disca; painel → motor: Pedido/Cancelar; motor → painel: Registro/Evento)
┌──────────────┴─────────────────────────────┐
│ MOTOR  (um container por modelo)            │  carrega o modelo uma vez, executa pedidos em fila
│ evmach-proto-motor-<modelo>                 │  reconecta sozinho se o painel cair
└─────────────────────────────────────────────┘
```

O contrato é `protocolo/proto/motor.proto`. Neste desenho,
quem tem o modelo **disca**, e não precisa de porta aberta.

## Uso

```powershell
.\rodar.ps1 -Acao painel                                          # sobe o painel → http://127.0.0.1:8090
.\rodar.ps1 -Acao motor                                        # padrão: google/gemma-4-E2B-it, na GPU (um motor por modelo)
.\rodar.ps1 -Acao motor -Modelo LiquidAI/LFM3-1.7B -Dispositivo cpu  # outro, ao mesmo tempo, na CPU
.\rodar.ps1 -Acao parar                                           # derruba tudo
.\rodar.ps1 -Acao validar                                         # validação ponta a ponta (18 cenários)
```

⚠️ Memória (WSL com 20 GB, dividida com os outros projetos): com os pesos em bf16, o Qwen ocupa ~1,7 GB, o
LFM3 ~3,5 GB, o Gemma QAT ~2,5 GB e o **Gemma normal ~9 GB**. Na placa (12 GB): Qwen ~1,7, LFM3 ~3,5,
Gemma normal ~4,4 GB.

Os dois serviços só escutam em **127.0.0.1**: é ferramenta local, sem autenticação.

## A página

**Esquerda — conversa**
- **System prompt** (âmbar), **prompt** (azul) e **resposta final** (verde), destacados para leitura.
- O **pensamento** (`<think>…</think>`) aparece recolhível, em cinza, separado da resposta.
- A conversa é **multi-turno**: as respostas anteriores voltam no template do próximo pedido.
- Parâmetros: max tokens, temperatura (0 = guloso, reprodutível), top-k, top-p, semente, nº de
  candidatos, **comparar precisão** (bf16 · fp16 · int8) e **camadas no decode**.

### Os parâmetros (em "Parâmetros de geração e depuração")

A cada passo, o modelo dá uma **nota (logit)** para cada um dos ~128–262 mil tokens do vocabulário. O
softmax transforma as notas em probabilidades que somam 100%. Os quatro primeiros parâmetros abaixo decidem
**como escolher** um token dessa lista; os três últimos são só de depuração e não mudam a resposta.

| Parâmetro | Padrão | O que faz | Quando mexer |
|---|---|---|---|
| **max tokens** | 256 | Teto de tokens **gerados** (o prompt não conta). A geração para antes se o modelo emitir o token de fim (`<\|im_end\|>`, `<turn\|>`…); se bater no teto, o motivo no fim é `limite` | Modelos que raciocinam (LFM3 com `<think>`) gastam centenas de tokens pensando antes de responder: se a resposta sair cortada, aumente |
| **temperatura** | 0 | **0 = guloso**: sempre o token mais provável. A resposta é **determinística**, e o mesmo pedido gera sempre os mesmos tokens. **> 0 = sorteio**: as notas são divididas pela temperatura antes do softmax. Abaixo de 1 (0,3–0,7), a distribuição fica mais "pontuda" (mais conservador); acima de 1, mais "achatada" (mais variado e mais propenso a erro) | Mantenha 0 para **comparar** (fine-tuning, pesos trocados, CPU × GPU): qualquer diferença é do modelo, não do sorteio. Use 0,6–0,8 para ver variedade |
| **top-k** | 0 (sem corte) | Só vale com temperatura > 0. Antes de sortear, fica só com os **k** tokens mais prováveis (ex.: 40) e descarta o resto | Evita que um sorteio "azarado" pegue um token absurdo da cauda da distribuição |
| **top-p** | 0 (sem corte) | Só vale com temperatura > 0. Fica com o **menor grupo** de tokens cuja probabilidade somada chega a **p** (ex.: 0,9 = os que somam 90%). Diferente do top-k, o tamanho do grupo se adapta: com o modelo seguro, sobram 1 ou 2; em dúvida, sobram muitos. 0 ou 1 = sem corte | Combine com temperatura: 0,8 + top-p 0,9 é um ponto de partida comum. Os cortes valem em ordem: top-k, depois top-p |
| **semente** | 0 | Ponto de partida do sorteio, que é **reprodutível**: mesma semente + mesmos parâmetros + mesmo prompt ⇒ mesma resposta, inclusive com temperatura > 0. **0 não é "aleatório"**: usa uma semente fixa interna. Para variar, troque o número (1, 2, 3…) | Para reproduzir exatamente uma resposta "sorteada" que você quer investigar |
| **candidatos** | 5 | Só depuração. Quantos tokens alternativos mostrar em cada passo (aba Tokens): os N mais prováveis, com a probabilidade de cada um | Aumente (10–20) para ver o que mais o modelo considerava num trecho em que ele errou |
| **comparar precisão** | — | Só depuração. Refaz o **prefill** (a leitura do prompt) num segundo jeito e compara camada a camada com a CPU em f32 (aba Precisão): <br>• **bf16 / fp16**: as lineares calculadas como se fossem nesses formatos de 16 bits; <br>• **int8**: pesos quantizados em 8 bits por linha (prévia do que uma quantização faria); <br>• **gpu × cpu**: a GPU deste motor contra a CPU (o motor precisa estar em GPU). <br>A geração em si continua no modo normal | Antes de converter ou quantizar um modelo (o top-1 continua igual? o KL fica baixo?), ou para conferir a GPU. Custa um prefill a mais, que entra no TTFT |
| **camadas no decode** | desligado | Só depuração. Ligado, emite um evento **por camada a cada token gerado**, e não só no prefill. Com isso, a aba Camadas ganha a coluna "decode (média)" | Para ver quais camadas pesam no decode. É volumoso (24–35 camadas × cada token) e deixa a geração um pouco mais lenta |

**Combinações úteis**

| Objetivo | max tokens | temperatura | top-k | top-p | semente |
|---|---|---|---|---|---|
| Comparar duas versões do modelo / CPU × GPU | o mesmo nas duas | **0** | — | — | — |
| Conversa natural | 256–512 | 0,7 | 40 | 0,9 | qualquer |
| Reproduzir uma resposta sorteada | o mesmo | o mesmo | o mesmo | o mesmo | **a mesma** |

Com temperatura 0, top-k, top-p e semente são **ignorados**: não há sorteio. Na aba Tokens, a coluna
"prob" é sempre a probabilidade **crua** (temperatura 1, sem cortes); a probabilidade usada no sorteio vem
no JSON como `prob_amostragem`.

**Direita — depuração** do pedido selecionado (qualquer um do histórico):

| Aba | O que mostra |
|---|---|
| cartões | status, tokens do prompt/gerados, TTFT, prefill e decode em tok/s, GFLOP/s, memória de geração, tempo total |
| **Linha do tempo** | cada evento com o tempo desde o início: pedido, template renderizado, tokens (id + texto), estado criado, cada camada, precisão, cada token, fim. Filtro por categoria |
| **Tokens** | para cada token gerado: probabilidade, posição entre os candidatos (rank), **entropia** (o quanto o modelo estava em dúvida), os N candidatos com %, tempo do forward e memória |
| **Camadas** | por camada: tempo total e por parte (operador, MLP, PLE), estatísticas da saída (‖h‖, média, desvio, max), tempo somado por tipo de camada |
| **Precisão** | o mesmo prefill em f32 e no formato pedido: erro relativo e cosseno por camada, KL do próximo token, top-1 igual?, top-5 em comum. Modo **gpu × cpu** (motor em GPU): a GPU deste motor contra a CPU f32 — validação ao vivo da placa |
| **Gráficos** | tempo de cada token do decode (o prefill vai no título), probabilidade (0–100%), entropia (bits) e memória de geração, com eixos, escala e unidade; eixo X por nº do token ou por tempo; valor exato ao passar o mouse |
| **JSON** | os eventos crus do pedido |

Link direto: `http://127.0.0.1:8090/?pedido=<id>&aba=<tempo|tokens|camadas|precisao|graficos|json>`.

## Como ler os números

- **Entropia** alta (ex.: > 2 bits) = o modelo estava dividido entre vários tokens. É onde uma resposta
  "erra com pouca convicção". Exemplo real: o Qwen 0,8B escolheu `São` (Paulo) com 57,6%, contra `Rio`
  com 14%. Num fine-tuning, é a métrica que mostra se o modelo ficou **mais seguro**.
- **Precisão** responde *"posso rodar este modelo em bf16/int8?"* antes de converter de verdade:
  - erro por camada ~1e-3 (bf16) a ~4e-2 (int8) é normal;
  - o que importa é **KL baixo** e **top-1 igual**;
  - se uma camada salta muito acima das outras, é ali que o formato quebra o modelo.
- **TTFT** inclui o template, a tokenização, o prefill **e a comparação de precisão** (quando pedida).
- **Gemma 4 na GPU (forward residente):**
  - o prompt entra na placa token a token, e as lineares não têm tempo separado (estão na mesma fila que
    o resto). Por isso a etapa de prefill diz "tokens, um a um, inteiros na placa" e não traz o tempo das
    lineares;
  - os eventos por camada (prefill e "camadas no decode") vêm do **último token**, medidos com uma espera
    em cada parte (operador, MLP, PLE);
  - com "camadas no decode" ligado, a geração deixa de usar o grafo CUDA e fica mais lenta: é só para ver.
- **GFLOP/s** conta só as lineares (o grosso das contas). No decode, valor baixo é esperado: a CPU fica
  esperando a memória (ver o estudo de IA, seção 4.2).
- **Memória de geração** cresce 1 linha de KV por token nas camadas de atenção. Nas convoluções (LFM3) e
  no DeltaNet (Qwen), ela é **fixa**: o gráfico mostra a diferença entre as arquiteturas.

## Registro em disco

Cada execução do painel grava `/dados/sessoes/painel-<epoch>.jsonl` (volume `evmach-proto-motor-dados`).
Cada linha é um item: `motor_entrou`, `pedido` (o pedido completo), `evento` (com `ev.tipo.*`) e
`motor_saiu`. Para comparar duas versões de um modelo, rode o mesmo pedido (temperatura 0) nas duas e
compare os JSONL: tokens, probabilidades, tempos por camada.

```powershell
docker run --rm -v evmach-proto-motor-dados:/d alpine ls -la /d/sessoes
```

## Validação da fase de estudo (`validar-painel.ps1`, removido) — 21/21, com o motor em GPU

> Hoje a validação é a do app: `.\rodar.ps1 -Acao validar` (`ferramentas/validar-app.mjs`).

| | Cenário |
|---|---|
| P-01 | motor registrado pelo gRPC aparece em `/api/motores` |
| P-02 | pedido termina sem erro |
| P-03 | template renderizado contém o system e o prompt |
| P-04 | etapa de tokenização lista todos os tokens |
| P-05/06 | prefill emite 1 evento por camada (+ embedding), cada um com tempo e partes |
| P-07 | comparação f32 × bf16 cobre todas as camadas |
| P-08/09 | um evento por token, com candidatos, probabilidade e entropia |
| P-10 | eventos em ordem (seq crescente, tempo não decresce) |
| P-11 | resposta final e métricas preenchidas |
| P-12 | guloso é determinístico (mesmos tokens) |
| P-13 | conversa multi-turno: o turno anterior entra no template |
| P-14 | cancelar interrompe a geração |
| P-15 | motor desconhecido → 404 |
| P-16 | página e logo servidos |
| P-17 | tudo gravado em JSONL |
| P-18 | print da página e das abas |
| P-19 | motor em GPU: GPU × CPU camada a camada (erro < 1e-4) e mesmo token mais provável |
| P-20 | top-k fracionário (ex.: 0,7) → 400 explicando que é uma quantidade inteira |
| P-21 | top-p fora de 0–1 → 400 explicando que é uma fração |

A página também confere os parâmetros antes de enviar, com as mesmas regras: o campo inválido fica em
vermelho e a explicação aparece ao lado do botão.

Observado também: ao reiniciar o painel, o motor reconecta sozinho em ~3 s.
