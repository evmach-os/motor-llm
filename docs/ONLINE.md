# Modelos online: APIs externas no lugar (ou ao lado) dos modelos locais

> O motor atende os mesmos pedidos (sessões, streaming, imagem, JSON por esquema, ferramentas, raciocínio) com
> um modelo que roda numa **API externa**: Claude (Anthropic), GPT (OpenAI), Grok (xAI), Nemotron (NVIDIA),
> Gemini (Google), DeepSeek, MiniMax, GLM (Z.ai) e OpenRouter. Os programas conectados (o jogo, o Studio do
> modbridge) não mudam nada além do nome do modelo.
>
> **Antes de qualquer coisa sair do computador, o usuário aceita o envio de dados para fora.** A regra mora no
> núcleo (não só na tela): sem o aceite, o motor recusa todo pedido online.
>
> Código: `nucleo/src/online/`. Escrito em 21/12/2026. **Nenhuma chamada real a um provedor foi feita** no
> desenvolvimento: tudo foi validado contra um provedor falso local (§[Como foi validado](#como-foi-validado)).

## Em uma página

| | |
|---|---|
| Nome de um modelo online | `provedor:modelo` — ex.: `anthropic:claude-sonnet-5-6`, `openai:gpt-6.2-sol`, `openrouter:anthropic/claude-haiku-5-5`. Vale em todo lugar que aceita um modelo (`AbrirSessao.modelo`, `Gerar.modelo`, `PedidoGerar.modelo`, modelo padrão) |
| Consentimento | único e global, com data e hora, em `dados\online.json`; revogável. Sem ele: nada online aparece na lista, nada vira padrão e todo pedido falha com `CONSENTIMENTO_ONLINE` (gRPC `FAILED_PRECONDITION`, metadado `motivo: consentimento_online`; painel 412) |
| Chaves | uma por provedor, em `dados\online\<provedor>.chave`, criptografadas pelo Windows (DPAPI) para o usuário atual. Nunca no registro, nunca para os clientes gRPC, só mascaradas na tela |
| "Carregar" | não há pesos: carregar = conferir consentimento, chave e se o provedor conhece o modelo |
| Padrão online | com o aceite, um modelo online pode ser o padrão. Revogou: o padrão que vale volta na hora para a **reserva local** (Configurações) |
| Onde configurar | **Modelos** › **Online**, separado por função (Texto, Visão, Áudio e Modelagem 3D têm provedores; as outras abas dizem que não há): os modelos (adicionar, validar, usar como padrão, remover), os provedores (chaves, URL base, testar) e o consentimento. **Locais** tem os baixados, os recomendados e "Adicionar modelo"; as últimas abas usadas ficam lembradas em `dados\tela.json` |

## O consentimento

O texto (versão **4**, em `online::TEXTO`; a 4 passou a citar o texto enviado para virar voz, então quem tinha aceitado precisa aceitar de novo) diz **o que** é enviado (mensagens, system, imagens e prints do jogo,
contexto do jogo, descrição e resultados das ferramentas — e a conversa inteira de novo a cada pedido),
**para quem** (o provedor escolhido; no OpenRouter, também o provedor que ele escolher), que **o provedor tem a
política dele** (pode guardar os pedidos) e que **os custos são do usuário**. A versão 2 inclui os modelos 3D por API: a descrição, as **imagens** e as malhas (`docs/3D.md`). O motor serve o mesmo texto para
a tela dele e para o Studio (rpc `Online`): a fonte é uma só.

- **Aceitar** exige mandar a `versao_texto` que a pessoa leu. O aceite vale até ser revogado: se o texto mudar
  depois, a tela avisa (`texto_mudou`), mas não pede de novo.
- **Revogar** corta na hora: os pedidos online em andamento são cancelados (o fluxo confere o consentimento a
  cada 100 ms), as sessões abertas com modelo online passam a responder `CONSENTIMENTO_ONLINE`, a lista deixa
  de mostrar os online e o padrão online cai para a reserva local. As chaves ficam gravadas.
- **Onde a regra é conferida** (todas no núcleo): `Nucleo::instancia` (nem a instância nasce),
  `instancia_da_sessao` (sessão aberta antes), `online::gerar::gerar` (a cada pedido e durante o fluxo),
  `Online::adicionar_modelo`, `alterar_config` (padrão online), `listar_modelos`, `padrao_efetivo`.
- A tela abre o diálogo quando a pessoa tenta adicionar/validar/testar um modelo online ou escolher um padrão
  online sem o aceite (o motor responde 412 com `motivo`, e a tela repete a ação depois do aceite).

## Provedores

Duas famílias de adaptador (`online/formato.rs`):

- **Anthropic Messages** (nativa): `POST /v1/messages`, `x-api-key`, `anthropic-version: 2026-10-21`.
- **Compatível com OpenAI** (Chat Completions): `POST /chat/completions`, `Authorization: Bearer`.

| Provedor | URL base padrão | Família | JSON por esquema | Raciocínio | Lista de modelos | Recomendados (sugestões; confira no provedor) |
|---|---|---|---|---|---|---|
| Anthropic | `api.anthropic.com/v1` | Anthropic | `output_config.format` (garantido) | `thinking: adaptive` + `output_config.effort` | sim | claude-opus-5-6, claude-sonnet-5-6, claude-haiku-5-5, claude-fable-5-2 |
| OpenAI | `api.openai.com/v1` | OpenAI | `response_format: json_schema` | `reasoning_effort` | sim | gpt-6.3-astra, gpt-6.2-sol, gpt-6.1-terra, gpt-6-luna |
| xAI | `api.grok.com/v1` (`api.x.ai/v1` também; troque a URL base se preciso) | OpenAI | `json_schema` | `reasoning_effort` (não nos `non-reasoning`) | sim | grok-4.7, grok-4.3, grok-4.20-0309-non-reasoning |
| NVIDIA | `integrate.api.nvidia.com/v1` | OpenAI | regra no system + extração | `chat_template_kwargs.enable_thinking` | sim | nemotron-3-ultra, nemotron-3.5-lightning, nemotron-3.5-super-vl (imagem) |
| Google (Gemini) | `generativelanguage.googleapis.com/v1beta/openai` | OpenAI | `json_schema` | `reasoning_effort` | sim | gemini-4-neon, gemini-3.8-flash, gemini-3.5-flash-lite, gemini-4-carbon |
| DeepSeek | `api.deepseek.com` | OpenAI | `json_object` + regra no system | `thinking: enabled/disabled` | sim | deepseek-flash, deepseek-v4-pro |
| MiniMax | `api.minimax.io/v1` | OpenAI | regra no system + extração | fixo (sempre pensa) | não (usa os recomendados) | MiniMax-M4, -M4-Highspeed, -M3.1-Flash |
| Z.ai (GLM) | `api.z.ai/api/paas/v4` | OpenAI | `json_object` + regra no system | `thinking: enabled/disabled` | não | glm-5.4, glm-5.3-flash, glm-5.2 |
| OpenRouter | `openrouter.ai/api/v1` | OpenAI | `json_schema` | `reasoning: {enabled}` | sim (com preço e modalidades) | openrouter/auto |

A tabela de cada provedor (campo de teto de tokens, o que aceita, reserva de tokens para o raciocínio) está em
`online/provedores.rs`. Os nomes de modelo, os preços e o contexto vêm das páginas oficiais dos provedores, lidas em
23/12/2026 — **não foram conferidos com chamada real**; a tela "Listar os do provedor" mostra os nomes atuais da
conta, e qualquer nome pode ser digitado.

### Preço e contexto no contrato (protocolo 8)

`Modelo.usd_milhao_entrada`, `usd_milhao_saida` e `contexto_max` só vêm quando há fonte: a tabela, com a página oficial de preços de cada
provedor, ou a lista do próprio provedor (OpenRouter). Sem fonte, ficam **ausentes** — quem controla gasto deve limitar por tokens.
É o caso da NVIDIA, que não publica preço, e de qualquer modelo fora da tabela.

- É o preço da faixa comum. A OpenAI cobra mais acima de 272 mil tokens de entrada, e a xAI a partir de 200 mil.
- Quando o preço varia no tempo, vale o maior: o DeepSeek no horário de pico e o Gemini 3.8 Flash a partir de 01/01/2027. Até lá, o
  custo estimado do Gemini 3.8 Flash sai pelo dobro do cobrado.
- O contexto do Gemini 3.8 Flash, do 3.5 Flash-Lite e do MiniMax-M4-Highspeed não está nas páginas lidas: fica ausente.

**Quem já escolheu um modelo antigo não perde nada:** os que saíram das sugestões (Opus 5.5, Sonnet 5.5, Nemotron 3 Super e Nano)
continuam funcionando, com o preço e o contexto deles. O Nemotron 3 Super 120B e o Nano 30B não aparecem mais na lista da API da NVIDIA.

**Claude Opus 5.6 e Sonnet 5.6** recusam a conversa quando algo antes de um bloco de raciocínio mudou, como o system de uma sessão
reaberta. O motor pede que o bloco seja descartado (`thinking-binding-controls-2026-08-01`), em vez de falhar.

### Histórico com chamadas de ferramenta (protocolo 8)

`Parte.chamada_ferramenta`, no papel `assistant`, refaz um histórico vindo de fora, em modelos locais e online. Os argumentos precisam
ser um objeto JSON. Cada resultado acha a chamada pelo id ou, sem id, pela ordem; o nome que faltar no resultado vem da chamada.

### Paridade com os modelos locais

| Recurso | Como |
|---|---|
| Streaming | SSE lido numa thread; cada pedaço vira `Delta` (texto ou raciocínio); `<think>…</think>` no texto também é separado |
| Imagens | JPEG em base64, reduzido pelo `orcamento_tokens` (70 → 448 px no lado maior … 1120 → 1568 px), com cache por imagem; os quadros ao vivo entram com o instante. Capacidade `imagem` pela tabela ou pela lista do provedor |
| JSON por esquema | garantido pelo provedor onde existe (Anthropic, OpenAI, xAI, Google, OpenRouter); nos outros, o esquema vai no system e o motor tira cercas/texto em volta |
| Ferramentas | as do cliente (`ChamadaFerramenta` com o id do provedor; o resultado volta com ele) e as internas do motor (calculadora, calendário, busca), no mesmo ciclo de até 4 rodadas |
| Raciocínio | `pensar` liga o do provedor; o resumo do raciocínio sai como `Delta` de pensamento. A resposta do assistente fica guardada **como o provedor mandou** (`Mensagem.bruto`) e volta igual no turno seguinte: os blocos de raciocínio da Anthropic com a assinatura; o `reasoning_content` de DeepSeek, MiniMax e Z.ai |
| Tokens e custo | `Metricas`: `tokens_prompt` (entrada, com cache), `tokens_reusados` (lidos do cache de prompt do provedor), `tokens_gerados`, TTFT, `provedor`, `custo_usd` (o que o OpenRouter informa, senão a tabela de preço; 0 = desconhecido) |
| Cancelamento | `Cancelar`, `substituir`, fechar a sessão ou o canal: a conexão é solta em até 100 ms |
| Tempo | conexão 15 s; 1º byte até 180 s (modelos que pensam); 180 s sem nenhuma linha nova = `tempo_esgotado` |
| Repetição | 429 (limite de taxa), 500/502/503/504/529 e falha de rede **antes** do 1º token: até 3 novas tentativas (1 s, 2 s, 4 s, ou o `retry-after` até 30 s). Cota e chave não se repetem |
| Parar em | `stop`/`stop_sequences` onde o provedor aceita; e sempre o corte local (segura o fim que pode virar o texto de parada) |
| Escolher (nível 2) | **não**: precisa da probabilidade de cada opção, que só o modelo local dá. Recusado com frase clara |
| Ao vivo (quadros) | não (`video: false`) |

### Erros

| Motivo (`Erro.motivo` / metadado gRPC `motivo`) | Código | Status gRPC | Quando |
|---|---|---|---|
| `consentimento_online` | `CONSENTIMENTO_ONLINE` | `FAILED_PRECONDITION` | sem o aceite (ou revogado) |
| `sem_chave` | `PROVEDOR_ONLINE` | `FAILED_PRECONDITION` | provedor sem chave configurada |
| `chave_invalida` | `PROVEDOR_ONLINE` | `PERMISSION_DENIED` | 401/403 |
| `cota` | `PROVEDOR_ONLINE` | `RESOURCE_EXHAUSTED` | 402, 429 de cota/crédito |
| `limite_taxa` | `PROVEDOR_ONLINE` | `RESOURCE_EXHAUSTED` | 429 depois das repetições |
| `modelo_inexistente` | `MODELO_INEXISTENTE` | `NOT_FOUND` | 404, ou o modelo fora da lista do provedor |
| `tempo_esgotado` | `PROVEDOR_ONLINE` | `DEADLINE_EXCEEDED` | 408/504 ou fluxo parado |
| `provedor_fora`, `rede`, `provedor`, `recusado` | `PROVEDOR_ONLINE` | `ABORTED` | 5xx/529, sem conexão, outros |
| `pedido_recusado` | `CONTEXTO_EXCEDIDO` ou `PEDIDO_INVALIDO` | `OUT_OF_RANGE` / `INVALID_ARGUMENT` | 400/413/422 |

Nunca `UNAVAILABLE`/`INTERNAL` para falha do provedor: os clientes leem esses como "o motor caiu". Toda mensagem
de erro passa por `http::limpar`, que tira a chave e qualquer coisa com cara de chave (`sk-…`, `xai-…`,
`nvapi-…`, `AIza…`).

## Medidas: só o que o provedor informou

`Metricas.online` (`MedidasOnline`, protocolo 4) traz tokens de entrada, saída, cache (lidos e gravados) e raciocínio,
1º token, tempo total, tokens/s, custo, repetições, código HTTP, modelo pedido e o que respondeu, id do pedido no
provedor e os limites restantes dos cabeçalhos. Regras:

- **O que o provedor não informa fica sem valor** ("não informado" na tela), nunca zero. Os campos antigos
  (`tokens_prompt`, `tokens_gerados`) continuam com a estimativa de 4 caracteres por token quando falta a contagem; a
  tela não os usa nos pedidos online.
- **Custo:** `informado` (o provedor mandou: OpenRouter) ou `estimado` (tokens informados × tabela, sem o desconto do
  cache). Sem contagem ou sem preço, não há custo.
- **Tokens/s:** saída ÷ tempo do 1º token ao fim. O raciocínio que não veio no fluxo é descontado; resposta que chega de
  uma vez só não tem velocidade.
- Com ferramentas internas, as chamadas do pedido são somadas; se uma delas não informou um número, a soma dele fica
  sem valor (meia soma pareceria o total).

Cada pedido, **local ou online**, vira uma linha em `dados\desempenho\<ano-mês>.jsonl` (90 dias, só números e nomes). É a
fonte da tela Desempenho (gráficos, comparação por modelo e provedor, histórico) e da lista da Depuração.

## Depuração: cada chamada ao provedor

`online/chamadas.rs` grava cada chamada em `dados\online\chamadas\`: `<id>.json` (tentativas, linha do tempo, cabeçalhos,
medidas, erro) e `<id>.conteudo.json` (o corpo do pedido, as imagens, a resposta, as ferramentas, os eventos do
streaming e os corpos de erro).

- **Linha do tempo:** DNS, TCP e TLS medidos separados (`tempos.rs`), pedido enviado, cabeçalhos da resposta, primeiro
  evento, primeiro token e fim. Conexão reaproveitada não tem os três primeiros, e a tela diz isso.
- **Chaves nunca aparecem.** Toda chave que o motor abre entra numa lista em memória, e `segredos.rs` a tira de tudo o
  que vai para o registro, para as chamadas gravadas, para as exportações e para o gRPC — mesmo que o provedor a devolva
  no erro, num cabeçalho ou na resposta. Os cabeçalhos de autorização e cookies viram `***` inteiros. Teste:
  `chave_devolvida_pelo_provedor_nao_vaza`.
- **O conteúdo fica só neste computador:** não passa pelo gRPC e não vai mais para `dados\registros\*.jsonl` (que não tem
  prazo). Retenção padrão: 7 dias, 500 chamadas, 200 MB. Dá para desligar (apaga o que havia) e limpar em Depuração ›
  *O que fica guardado*. Os `registros\*.jsonl` de antes desta versão não são alterados: podem ter pedidos online antigos.

## Contrato (`motorllm.v1`, versão 4 — só acréscimos)

A versão 4 acrescenta `Metricas.online`, os rpcs `Desempenho` e `ChamadasOnline` (sem o conteúdo) e os de 3D
(`docs/3D.md`). O que veio na 3:

```proto
rpc Online(Vazio) returns (EstadoOnline);                          // consentimento (com o texto) + provedores
rpc DecidirConsentimento(PedidoConsentimento) returns (EstadoOnline); // aceitar (com a versão) ou revogar

message Consentimento { bool aceito; int64 aceito_em_unix_ms; uint32 versao_texto; string titulo; string texto;
                        string aceito_por; int64 revogado_em_unix_ms; }
message ProvedorOnline { string id; string nome; bool chave_configurada; repeated string recomendados; }
message EstadoOnline { Consentimento consentimento; repeated ProvedorOnline provedores; }
message PedidoConsentimento { bool aceitar; uint32 versao_texto; string origem; }

BemVindo.online_aceito = 6;   Erro.motivo = 5;   Modelo.online = 15;   Modelo.provedor = 16;
Metricas.provedor = 13;   Metricas.custo_usd = 14;   Situacao.SITUACAO_ONLINE = 7;
CodigoErro.CODIGO_ERRO_CONSENTIMENTO_ONLINE = 12;   CodigoErro.CODIGO_ERRO_PROVEDOR_ONLINE = 13;
```

`VERSAO_PROTOCOLO` = 8 (a 5 trouxe `docs/FALA.md`; a 6, `docs/VOZ.md`; a 7, `docs/IMAGENS.md`; a 8, `docs/BAIXAR-E-RESERVAR.md` e `docs/SONS.md`). Um cliente v2 ou v3 continua funcionando (os campos novos são ignorados); um motor v2 responde
`UNIMPLEMENTED` ao `Online` (o cliente C# trata como "sem modelos online").

## API do painel

| Rota | |
|---|---|
| `GET /api/online` | consentimento (com o texto), provedores (chave **mascarada**, URL, recomendados com preço), modelos adicionados, padrão que vale |
| `POST /api/online/consentimento` `{aceitar, versao_texto}` | aceitar/revogar |
| `PUT/DELETE /api/online/chaves/{provedor}` `{chave}` | gravar/apagar a chave (resposta: só a máscara) |
| `POST /api/online/chaves/{provedor}/testar` | lista os modelos (ou um pedido mínimo com texto fixo, nos que não listam). 412 sem o aceite |
| `PUT /api/online/provedores/{provedor}/url` `{url}` | URL base (vazio = a padrão; só `https://`, ou `http://127.0.0.1`/`localhost`) |
| `GET /api/online/provedores/{provedor}/modelos?atualizar=` | a lista do provedor (10 min de cache). 412 sem o aceite |
| `GET /api/online/chamadas` · `GET …/{id}` · `DELETE` · `POST …/{id}/exportar` | as chamadas gravadas, uma com o conteúdo, apagar tudo, exportar uma |
| `GET/PUT /api/online/depuracao` `{conteudo, dias, max_chamadas, max_mb}` | a retenção |
| `GET/DELETE /api/desempenho?desde=&max=` | o histórico de medidas (locais e online) |
| `POST /api/online/modelos` `{id}` / `DELETE /api/online/modelos/{id}` | adicionar (412 sem o aceite) / remover |

## Como foi validado

Tudo **sem rede**: `nucleo/src/online/falso.rs` sobe um servidor HTTP em 127.0.0.1 que devolve respostas prontas
(SSE e erros) e guarda o que recebeu. As chaves dos testes são inventadas.

- `nucleo/src/online/testes.rs` (15 testes): consentimento (bloqueia, versão errada não vale, persiste ao
  reabrir, revoga); chave (cifrada no disco, máscara, ausente do `EstadoOnline` codificado, do `online.json` e
  das mensagens de erro); classificação dos erros HTTP; SSE, `<think>`, parada local, extração de JSON; o fluxo
  completo da Anthropic (raciocínio com assinatura, texto, `tool_use` em pedaços, uso com cache, custo; o 2º
  turno devolve os blocos com a assinatura e o `tool_result`; o registro tem o pedido e não tem a chave); JSON
  por esquema e imagem na Anthropic; o fluxo completo compatível com OpenAI (DeepSeek: `reasoning_content`,
  `tool_calls` em pedaços, uso no último pedaço); o pedido de cada família (Google `json_schema`, OpenAI
  `max_completion_tokens` sem `temperature`, NVIDIA regra no system + `chat_template_kwargs`, OpenRouter `cost` e
  `X-Title`); 429 → 503 → ok (3 pedidos); 401 sem repetir e sem a chave na mensagem; 404; cota; cancelar e
  revogar no meio do fluxo (para em < 2 s; depois de revogar, nada sai); a lista de modelos (Anthropic e
  OpenRouter, com preço e modalidades) e o `validar`.
- `nucleo/tests/online.rs`: **de ponta a ponta pelo gRPC** (o motor de verdade + o provedor falso), sem modelo
  local: estado sem consentimento; `Gerar` → `FAILED_PRECONDITION` com o metadado; `AbrirSessao` → `Erro` com
  o motivo; nada chega ao provedor; não vira padrão; aceite com versão errada recusado e com a certa aceito;
  `sem_chave`; o pedido com streaming e métricas; o modelo na lista como online; sessão com o histórico no 2º
  turno; padrão online; nenhuma chave no estado, na lista e no registro; revogar → padrão volta para a reserva
  local, `Gerar` e a sessão recusados e nada mais sai.
- **Ao vivo, opcional** (`#[ignore]`: rode com `-- --ignored`): `MOTORLLM_TESTE_<PROVEDOR>=<chave>` (ex.: `MOTORLLM_TESTE_ANTHROPIC`) roda uma pergunta
  curta no 1º recomendado de cada provedor com a variável (`MOTORLLM_TESTE_<PROVEDOR>_MODELO` troca o modelo).
  **Gasta crédito.** Sem `--ignored`, aparece como ignored. O prefixo próprio evita usar sem querer uma
  `ANTHROPIC_API_KEY` que já esteja no ambiente. **Não foi rodado** (nenhuma chave real foi usada).

**Não verificado de verdade:** nenhum provedor real foi chamado. Os formatos seguem as documentações (pesquisa
de 21/12/2026); diferenças finas de cada API (campos de uso, onde vem o raciocínio, se aceita `json_schema`,
nomes dos modelos) podem aparecer no 1º uso real — o teste ao vivo opcional é o caminho para conferir.

## Pendências

- Rodar o teste ao vivo com uma chave de cada provedor e ajustar o que divergir (principalmente NVIDIA, MiniMax
  e Z.ai, cujas documentações deixam dúvidas sobre uso no fluxo e JSON).
- Os preços da tabela são lidos à mão: quando um provedor mudar os dele, a tabela fica velha até a próxima versão.
- Gemini pela API nativa (hoje pela camada compatível com OpenAI).
- O motor informa o contexto dos modelos online, mas ainda não corta o histórico por ele: a conversa longa demais termina em
  `pedido_recusado`.
