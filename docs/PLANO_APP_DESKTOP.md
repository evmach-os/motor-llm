# Plano: motor-llm como app de PC, servidor gRPC e foco em velocidade de resposta

> **Aprovado pelo dono em 19/12/2026**, com as respostas Q1–Q8 e as decisões padrão P1–P10 (§11). As marcas
> **[Qn]** no texto apontam para a resposta que define aquele ponto. Andamento: a tabela de etapas (§8) é
> atualizada a cada etapa concluída.
>
> **✅ Concluído em 19/12/2026.**
> - As etapas E0–E9 estão entregues (§8, Andamento).
> - Todos os critérios da Verificação (§10) e todas as otimizações do §6 foram conferidos um a um, com a
>   evidência de cada um (§10.1).
> - Suíte final verde, rodada **depois** da remoção do legado, alvo por alvo:
>   - `motor`: unitários 5, `cuda` 4, `cuda_modelo` 2, `referencia` 1, `visao` 1;
>   - `nucleo`: unitários 13, `ao_vivo` 1 (+ o de 60 s com `--ignored`: 120 quadros em 60,0 s, sem descarte,
>     pior 477 ms, RAM +9,7 MiB, VRAM 0), `contrato` 1, `estruturado` 1, `imagem` 1, `reuso` 1;
>   - clippy `-D warnings`; build/lint do painel 5/5.
> - Validação do app: 22/22.
> - Cliente C# do modbridge: 14/14.
> - O legado que o plano substitui saiu, com cópia local; `docker/` e `cutile` ficam como histórico (§10.1).

## 1. O pedido, em quatro frentes

| # | Pedido | Como este plano entende |
|---|---|---|
| F1 | Conexão externa local por gRPC (chat, imagem, vídeo, áudio), tudo em streaming, conexão contínua, "sendo esse o mestre" | O motor-llm passa a ser o **servidor**. Outros programas da máquina (o modbridge, primeiro) abrem um **canal gRPC bidirecional de longa duração**. Mandam conteúdo e pedidos por ele e recebem tokens, estado dos modelos e métricas à medida que acontecem. Nesta rodada: **texto e imagem** (Gemma 4), com imagem avulsa e **quadros ao vivo**. O áudio e o vídeo nativo do Gemma (com marcação de tempo própria) ficam reservados no contrato para a próxima **[Q2, Q3]** |
| F2 | App de desktop no lugar da página no navegador, com a tecnologia do comunidade-desktop | `EvMachMotorLLM.exe` em Rust: **tao + wry (WebView2)**, janela sem moldura com barra própria, bandeja e painel **@evmach/ui** embutido (`rust-embed`), API local só em 127.0.0.1. Executável pronto em `portable\` |
| F3 | Responder o mais rápido possível: pré-carregar na RAM ou na VRAM, escolher onde, escolher CPU ou GPU | Residência e dispositivo **por modelo**, pré-carga ao abrir, cache de KV por sessão, prefill em lote na GPU e um caminho de produção sem a telemetria de depuração (§6) |
| F4 | Analisar o modbridge e, depois, escrever o guia de como montar lá um cliente rápido e opcional | Análise em §9. O guia (`INTEGRACAO_MODBRIDGE.md`) sai **depois** da implementação, com o código do cliente **compilado e testado** contra o motor de verdade |

## 2. O que existe hoje

| Peça | Situação |
|---|---|
| Motor (`motor/`) | Rust, carrega safetensors (bf16 na RAM). LFM3-1.7B, Qwen3.5-0.8B, Gemma 4 E2B (normal e QAT). **Só o decodificador de texto** |
| GPU | **cutile-rs, só Linux**: tudo roda em container Docker (CUDA 13.4, WSL2). Gemma: forward inteiro na placa + grafo CUDA, 42–43 tok/s de decode (59–60 com o clock da memória travado). LFM3/Qwen: linear a linear |
| Prompt na GPU | **token a token**, 52–64 tok/s. Um prompt de 500 tokens leva ~8–10 s até o 1º token |
| Conversa | Cada pedido manda a conversa inteira, que é **reprocessada do zero**. O KV não é reaproveitado entre turnos |
| gRPC | O motor é **cliente** e disca para o painel (`motor.v1.Painel/Conectar`, D11). O contrato é de depuração: eventos por camada, candidatos, precisão |
| Painel | Servidor axum + tonic no container, página HTML/JS pura (D12) aberta **no navegador** em :8090 |
| Modelos | No volume Docker `evmach-proto-modelos` (Gemma normal ≈ 10 GB) |
| Máquina | Xeon E5-2680 v4 (14 núcleos), 48 GB RAM, RTX 3080 Ti 12 GB (sm_86), GTX 1660 SUPER 6 GB (sm_75, **fora** do cutile), driver 617.42. No Windows: Rust 1.99 MSVC, `nvcuda.dll` presente, **sem** CUDA Toolkit (nvcc/nvrtc) |

## 3. Pendências e bloqueios encontrados

| # | Pendência | Efeito | Resolução proposta |
|---|---|---|---|
| B1 | **O cutile só roda em Linux.** Um `.exe` do Windows não tem GPU hoje | É o maior ponto do plano: o app de PC rodaria só na CPU, ou dependeria do Docker Desktop | **[Q1]** |
| B2 | O motor **não tem visão nem áudio**. Quem tem: Gemma 4 E2B (imagem, áudio, vídeo como quadros), Qwen3.5 (imagem, vídeo), LFM3 (só texto) | "O que tem compatibilidade hoje" = só texto. Imagem, áudio e vídeo exigem implementar as torres dos modelos | **[Q2]** |
| B3 | O crate `motor` depende do `cutile` sem condição, e ele não compila no Windows | Nenhum binário nativo sai hoje | Feature `cutile` (Linux/container), desligada no build do Windows |
| B4 | Os modelos estão dentro de um volume Docker | O app nativo não os enxerga | Pasta de modelos configurável no Windows; os modelos são **baixados de novo do Hugging Face, direto no Windows**, pelo app (o `xtask baixar` vira biblioteca; ele já é Rust puro). O volume Docker é ignorado |
| B5 | O prompt entra token a token e cada turno reprocessa a conversa inteira | É o tempo até o 1º token (TTFT), o que mais pesa para jogo | §6, itens D1 a D3 |
| B6 | ~~Confirmar o checkpoint e o template do Gemma~~ | **Resolvido** (lido direto do Hugging Face, 19/12): o `google/gemma-4-E2B-it` traz `vision_config` e `audio_config`; 280 tokens por imagem; `use_bidirectional_attention: null` (atenção **causal** também nos tokens de imagem); processador sem normalização (só ÷255); o `chat_template.jinja` aceita `tools` / `tool_calls` | — |
| B9 | **Sem Docker em nada** (decisão do dono, 19/12) | O Docker sai do app, do build, dos testes e da validação | Kernels compilados com o CUDA Toolkit **instalado no Windows** (só na máquina de desenvolvimento) e valores oficiais do `transformers` gerados num **venv Python nativo** (o Python 3.15 já está instalado). Os arquivos de Docker antigos ficam no repositório como histórico do estudo cutile, sem uso |
| B7 | Travar o clock da memória (42 → 60 tok/s) exige administrador | — | As tarefas agendadas do `rodar.ps1 -Acao placa-instalar` já resolvem. O app só as dispara, com um botão e o "?" explicando |
| B8 | O comunidade-desktop foi promovido. | — | Copiar os padrões da cópia deste workspace (`prototipos/comunidade-desktop`, `prototipos/gerenciador-downloads`) |

**Situação em 19/12/2026: todas resolvidas.**

| # | Resolvida por |
|---|---|
| B1 | E3: GPU nativa pelo driver, sem cutile |
| B2 | E5/E6: imagem e quadros no Gemma 4; áudio fica fora nesta rodada, Q2 |
| B3 | E0: feature `cutile` desligada |
| B4 | E0/E4: pasta de modelos configurável, download pelo app |
| B5 | D1–D3 |
| B6 | resolvida |
| B7 | E4: botão + tarefas agendadas; no nativo, sem ganho medido (§10.1, D8) |
| B8 | E4: padrões copiados do `gerenciador-downloads` |
| B9 | E0–E9: nada roda em Docker; `docker/` fica como histórico |

## 4. Arquitetura proposta

```
EvMachMotorLLM.exe  (Rust, Windows, portable\)                        ← O MESTRE
├─ janela sem moldura (tao) + barra própria ── painel @evmach/ui (wry/WebView2, embutido)
│     Conversa · Depuração · Modelos · Conexões · Desempenho · Configurações
├─ bandeja: abrir, modelos carregados, pausar a API, sair
├─ API local do painel  http://127.0.0.1:<livre>   (confere Host e Origin)
├─ gRPC EXTERNO  motorllm.v1.Motor   \\.\pipe\motor-llm + 127.0.0.1:47950 (configuráveis)   ← modbridge e outros
│     Canal (bidirecional, longa duração) · Gerar (atalho) · Modelos · Carregar · Saude
├─ núcleo
│   ├─ gerenciador de modelos: onde fica (disco | RAM | VRAM), onde roda (CPU | GPU 0 | GPU 1), pré-carga
│   ├─ agendador: fila por modelo, prioridade, cancelamento imediato
│   └─ sessões: conversa + KV vivo + mídia; reuso do prefixo entre turnos
├─ execução no próprio processo: CPU nativa · GPU nativa  [Q1]
```

- **Mestre** = o motor é o servidor e manda no estado: quais modelos estão carregados, a fila e as sessões.
  O cliente só se conecta, pede e escuta.
- Um processo só (núcleo + janela). Fechar a janela deixa na bandeja, e a API continua servindo.
  `--sem-janela` roda só o servidor (para testes e uso sem tela).
- O `painel` atual (container + navegador) e o `trabalhador` são **substituídos** pelo app. Tudo nativo,
  nada de Docker. O `rodar.ps1` ganha as ações nativas (`portable`, `testes`, `kernels`, `referencia`).

## 5. Contrato gRPC externo (`protocolo/proto/motorllm.proto`, pacote `motorllm.v1`)

Contrato novo e separado do `motor.proto` de depuração, para o cliente não depender de nada interno. Só
cresce por adição: campo novo ganha número novo e nada é renumerado. O `BemVindo` informa a versão.

```proto
service Motor {
  // O caminho principal: um canal por cliente, aberto durante o jogo inteiro.
  rpc Canal(stream DoCliente) returns (stream DoMotor);
  // Atalhos sem canal (scripts curtos, testes)
  rpc Gerar(PedidoGerar) returns (stream EventoGeracao);      // pergunta única, resposta em streaming
  rpc Modelos(Vazio) returns (ListaModelos);                   // o que existe, onde está, o que aceita
  rpc Carregar(PedidoCarregar) returns (stream ProgressoCarga);
  rpc Descarregar(PedidoDescarregar) returns (Vazio);
  rpc Saude(Vazio) returns (EstadoMotor);
}

// cliente → motor
DoCliente  { oneof { Ola · AbrirSessao · Adicionar · Gerar · Cancelar · FecharSessao · Ping } }
// motor → cliente
DoMotor    { oneof { BemVindo · SessaoAberta · Delta · Fim · Erro · EstadoModelo · PosicaoFila · Pong } }

Parte      { oneof { texto · Imagem · Audio · QuadroVideo } }
Imagem     { oneof { bytes codificada /* png | jpeg | webp */ · Pixels { largura, altura, passo, formato
             /* RGBA8 | BGRA8 | RGB8 */, dados } } ; orcamento_tokens /* 70 | 140 | 280 | 560 | 1120 */ }
Audio      { oneof { bytes wav · Pcm { taxa, canais, formato /* f32le | s16le */, dados } } }
QuadroVideo{ Imagem imagem ; double t_ms ; string video_id }
Parametros { max_tokens, temperatura, top_k, top_p, semente, pensar /* liga o <think> */, parar_em[],
             detalhe /* NENHUM | BASICO | DEPURACAO */, esquema_json /* resposta só pode ser JSON válido nele */,
             ferramentas[] /* Ferramenta { nome, descricao, parametros_json /* esquema */ } */ }
Delta      { pedido_id, texto, pensamento /* bool */, indice_token }
ChamadaFerramenta { pedido_id, chamada_id, nome, argumentos_json }   // motor → cliente: o modelo pediu
ResultadoFerramenta { chamada_id, conteudo }                          // cliente → motor (em Adicionar)
Fim        { motivo /* fim | limite | cancelado | parada */, tokens_prompt, tokens_reusados, tokens_gerados,
             ttft_ms, prefill_tok_s, decode_tok_s, texto_completo }
Erro       { codigo /* MODELO_INEXISTENTE | SEM_SUPORTE_A_MIDIA | SEM_MEMORIA | CONTEXTO_EXCEDIDO | ... */,
             mensagem /* frase que o usuário entende */, pedido_id? }
```

- **Transporte**: named pipe `\\.\pipe\motor-llm` (preferido) e TCP `127.0.0.1:47950` com nodelay, o mesmo
  par que o modbridge usa no Control API (`\\.\pipe\modbridge-control` + 47900). O lado servidor copia o
  `transport.rs` do `mb-server`: tonic sobre `NamedPipeServer`. A ordem de resolução também é a do modbridge:
  endereço explícito → variável `MOTORLLM_ENDERECO` → pipe → TCP.
- **Sessão** = system + histórico + mídia + KV vivo no motor. O cliente manda só o que é **novo**
  (`Adicionar`) e pede `Gerar`. Não reenvia a conversa.
- **Sessão com nome fixo, que sobrevive ao cliente**: `AbrirSessao{ id: "companheiro", reaproveitar: true }`
  devolve a sessão que já existe, com o KV. Um script do modbridge recarregado a quente (hot reload)
  reencontra a conversa sem reprocessar nada. As sessões expiram por inatividade (configurável).
- **Cancelar ao cair**: se o canal fecha ou a chamada é cancelada do lado do cliente, a geração em curso
  para. O modbridge cancela as ações em 3 s ao recarregar um script, e o motor não pode continuar gerando para
  ninguém.
- `AbrirSessao` já processa o system prompt. O primeiro `Gerar` paga só a mensagem do usuário.
- `Delta` sai **por token**, sem buffer, com o texto destokenizado de forma incremental (acentos e emoji
  inteiros, sem caractere cortado).
- `EstadoModelo` é **empurrado** a todos os canais quando algo muda (carregando 40%, pronto na GPU 0,
  descarregado). O cliente não precisa perguntar.
- **Mídia no formato que o modbridge já tem**: quadro BGRA8 cru (é o que a memória compartilhada
  `Local\ModBridge.Frames` entrega, até 1280×720, 3,7 MB) e áudio PCM f32le/s16le em qualquer taxa e nº de
  canais (o modbridge não reamostra). O **motor** converte, redimensiona e reamostra para 16 kHz mono; o
  cliente não precisa de codificador de imagem nem de reamostrador.
- Limites: mensagem de até 64 MB (o padrão do tonic é 4 MB, e o quadro de 1280×720 fica logo abaixo disso).
- Sem autenticação, só 127.0.0.1 e o pipe local, como a D14. **[Q7]**
- `Audio` já existe no contrato, mas nesta rodada responde `SEM_SUPORTE_A_MIDIA` com mensagem clara. Quando o
  áudio entrar, nenhum cliente muda. **[Q2]**
- **Quadros ao vivo** **[Q3]**: `Adicionar` com `QuadroVideo` numa sessão aberta com `ao_vivo { max_quadros,
  orcamento_tokens_por_quadro, gerar_a_cada_ms? }`. Cada quadro passa pela torre de visão assim que chega e
  entra no KV com o instante em texto ("[00:12]"). Passou do limite, os quadros mais antigos saem e o contexto
  é refeito a partir do system e do texto.
- **JSON por esquema** **[Q8]**: a amostragem aplica, a cada token, a máscara dos tokens que mantêm o JSON
  válido para o esquema. A máscara (262 mil bits = 32 KB) sobe para a placa e é aplicada antes do
  argmax/top-k (D7). Proposta: o crate `llguidance` (Rust, MIT, da Microsoft), que monta a máscara em
  ~50 µs por token a partir do `tokenizer.json`. Fazer do zero também é possível, mas sai mais lento e
  com menos cobertura de esquema.
- **Chamada de ferramentas** **[Q8]**: as `ferramentas` entram no template do próprio modelo (o
  `chat_template.jinja` recebe `tools`). A saída no formato do modelo é reconhecida e vira
  `ChamadaFerramenta`. Os argumentos saem restritos ao esquema da ferramenta pela mesma máscara. O cliente
  responde com `ResultadoFerramenta` e pede `Gerar` de novo. O template do Gemma 4 aceita `tools` (B6).

## 6. Desempenho: o que entra e o que se espera

Números marcados com ~ são estimativas e serão medidos antes e depois, com tabela em `docs/DESEMPENHO.md`.

| # | Otimização | Ataca | Ganho esperado |
|---|---|---|---|
| D1 | **Prefill em lote na GPU** (gemm + atenção causal de vários tokens, gravando no KV da placa), que é a etapa 2d pendente | TTFT de prompt longo, imagem e áudio | prompt de 52–64 tok/s → ~1.000+ tok/s; 500 tokens de ~8 s → < 1 s |
| D2 | **Reuso do KV por sessão**: o turno novo processa só o que mudou. O maior prefixo comum é calculado, e o KV é cortado nele nos modelos só de atenção (Gemma); nos recorrentes (LFM3 conv, Qwen DeltaNet), volta ao instantâneo mais próximo | TTFT a partir do 2º turno | prefill do turno: da conversa inteira → só a mensagem nova |
| D3 | **System prompt pré-processado** ao abrir a sessão, com instantâneo guardado para recomeçar barato | TTFT do 1º turno | — |
| D4 | **Residência configurável**: VRAM (pesos na placa, aquecida, grafo gravado), RAM (pesos travados na memória, `VirtualLock`, sobem para a placa em ~1 s) ou disco (sob demanda). Pré-carga ao abrir o app | tempo de "acordar" o modelo | disco → VRAM ~10–35 s; RAM → VRAM ~1–2 s; VRAM → 0 |
| D5 | **Dispositivo por modelo**: CPU (nº de threads), GPU 0 ou GPU 1. Dá para ter um modelo em cada GPU, ou o mesmo modelo nas duas **[Q1]** | — | — |
| D6 | **Caminho de produção sem telemetria**: `detalhe = NENHUM` não emite camada, não calcula candidatos nem entropia (softmax de 262 mil a cada token), nem rastro de tokenização | custo por token | ~1–3 ms por token |
| D7 | **Amostragem na placa** (argmax / top-k na GPU): desce o id e não os 262 mil logits | custo por token | ~0,2–0,5 ms por token |
| D8 | **Manter a placa acordada**: trava de clock da memória pelo app (B7) e, com sessão ativa, opção de não deixar a placa cair para P5 entre pedidos | os primeiros ~10 tokens, mais lentos | 42 → 60 tok/s com a trava |
| D9 | **CPU nativa**: sai do Docker (6 núcleos) para os 14 núcleos; gemv bf16 com AVX2/FMA; pool fixo de threads; prioridade alta durante a geração | quem escolher CPU | ~2–4× no decode em CPU |
| D10 | **gRPC sem atraso**: `TCP_NODELAY`, janela HTTP/2 adaptativa, sem compressão, envio a cada token | latência de cada `Delta` | < 0,2 ms por mensagem |
| D11 | **Cancelamento imediato**, também no meio do prefill (entre blocos). O pedido novo da mesma sessão pode substituir o antigo | o jogo mudou de assunto | — |
| D12 | Cache em disco dos kernels (driver ou JIT) | 2ª abertura | aquecimento ~35 → ~10 s |

**Fora deste plano:** decodificação especulativa (não há modelo rascunho do mesmo tokenizador) e lote
contínuo de várias gerações no mesmo forward **[Q4]**.

## 7. O app de PC

Mesma casca do comunidade-desktop: janela sem moldura, barra própria (marca `branca` no fundo escuro, selo
"Protótipo", estado do modelo, "API: 2 clientes"), bandeja, uma instância por pasta de dados, "iniciar com o
Windows" (opcional, já na bandeja). Dados em `portable\dados\`, com recuo para `%LOCALAPPDATA%`.

| Tela | Conteúdo |
|---|---|
| **Conversa** | chat com streaming; anexar imagens **[Q2]**; pensamento recolhível; escolher modelo e parâmetros, esquema JSON e ferramentas de teste |
| **Depuração** | o que o painel atual tem (linha do tempo, tokens e candidatos, camadas, precisão), para qualquer pedido, inclusive os que vieram do gRPC com `detalhe = DEPURACAO` |
| **Modelos** | os suportados, baixados ou não; baixar do Hugging Face (com progresso e retomada); para cada um: dispositivo, residência, pré-carregar ao abrir, carregar ou descarregar; memória RAM e VRAM livre × necessária (não deixa carregar o que não cabe) |
| **Conexões** | endereço do gRPC, clientes conectados, sessões abertas, fila; exemplo de conexão copiável |
| **Desempenho** | TTFT, prefill e decode por pedido, em gráfico; trava de clock; estado da placa (P-state, clock) |
| **Configurações** | porta, pasta de modelos, threads, telemetria padrão, iniciar com o Windows. **Toda opção com o "?"** (para que serve, como configurar, exemplo), no modelo de `ajuda.tsx` |

A página HTML/JS atual (D12) vira um front **React + @evmach/ui** a partir do `templates/parcel`, como o
comunidade-desktop. As abas de depuração são reescritas como componentes (`DataTable`, `Tabs`...).

## 8. Etapas

| Etapa | Entrega | Depende de | Tamanho |
|---|---|---|---|
| **E0** Base nativa | feature `cutile` (desligada); o `motor` compila e roda na CPU do Windows; pasta de modelos + download nativo do Gemma 4 E2B; CUDA Toolkit e venv Python instalados (B9); linha de base de TTFT/tok/s na CPU nativa (comparada com os números do container já registrados no `PROTOTIPO.md`) | — | P |
| **E1** Núcleo mestre | crate `nucleo`: gerenciador de modelos, agendador, sessões; `motorllm.v1` só com texto; cliente de teste em Rust; testes de contrato | E0 | M |
| **E2** Velocidade, texto | D2, D3, D6, D9, D10, D11; destokenização incremental | E1 | M |
| **E3** GPU nativa **[Q1]** | backend CUDA pelo driver: os 16 kernels (12 do residente + 4 do linear a linear) portados, grafo CUDA, D7; testes kernel × CPU e modelo × CPU (os mesmos de hoje); depois **D1** (prefill em lote) | E0 | **G** |
| **E4** App | `app/` (tao/wry, bandeja, barra, instância única), front React embutido, API local, telas da §7, D4/D5/D8 na tela, `rodar.ps1 -Acao portable` → `portable\EvMachMotorLLM.exe` + `LEIA-ME.txt` | E1 | M–G |
| **E5** Imagem **[Q2]** | Gemma 4 E2B: pré-processamento igual ao oficial (BGRA/RGBA/PNG/JPEG → RGB, redimensionar para o orçamento de tokens 70–1120, normalizar, recortar em patches de 16), torre de visão (16 camadas, hidden 768, RoPE 2D axial, pooler 3×3), projeção para o espaço do texto, tokens de imagem no template (`boi`/`eoi`), PLE dos tokens de mídia pelo `pad_token_id`, atenção causal como no texto (o checkpoint usa `use_bidirectional_attention: null`). Primeiro na CPU, validado contra o `transformers` (`referencia.py` ampliado, rodando no venv nativo, com o `image_processing_gemma4.py` oficial copiado para `referencias-modelos/`); depois na GPU com os kernels em lote da E3 | E2, E3 | **G** |
| **E6** Quadros ao vivo **[Q3]** | sessão `ao_vivo`: cada quadro empurrado passa pela visão assim que chega e entra no KV com o instante; geração quando pedida ou a cada N ms; limite de quadros com descarte do mais antigo e reconstrução do contexto; quadro novo durante uma geração espera ou é descartado (configurável) | E5 | M |
| **E7** JSON e ferramentas **[Q8]** | máscara de JSON por esquema (`llguidance`), aplicada na CPU e na placa; ferramentas pelo template de cada modelo, reconhecimento da chamada na saída, `ChamadaFerramenta`/`ResultadoFerramenta`; testes: 100 gerações com temperatura > 0, todas JSON válido no esquema; ciclo completo de uma ferramenta | E2 (E3 para a máscara na placa) | M |
| **E8** Fechamento | validação de ponta a ponta (app rodando + cliente gRPC externo + painel pela depuração remota do WebView2), prints em `.docs/validacoes/`, `PROTOTIPO.md` (escopo, decisões, como usar), `docs/` atualizados, `portable\` regerada | todas | M |
| **E9** Guia modbridge | `prototipos/motor-llm/docs/INTEGRACAO_MODBRIDGE.md` **[Q5]**, com o cliente C# compilado e rodado de verdade contra o motor (num projeto descartável fora do repositório do modbridge) | E8 | M |

### Andamento

| Etapa | Situação | Resultado |
|---|---|---|
| E0 | ✅ 19/12 | `motor` nativo no Windows (feature `cutile` desligada); Gemma 4 E2B e Qwen3.5 baixados direto no Windows; venv nativo (torch 2.16 CPU, transformers 5.22.1); referência oficial nativa: Gemma pior camada 3,3e-6, Qwen 1,7e-6, gerações idênticas. Linha de base na CPU nativa: Gemma carrega em 11,5 s, prefill 24 tok/s, decode **1,65 tok/s** |
| E1 | ✅ 19/12 | crate `nucleo`: instâncias (uma thread cada, fila com prioridade), sessões com KV, `motorllm.v1` no pipe `\\.\pipe\motor-llm` + TCP 47950, API HTTP do painel (Host/Origin), registro JSONL, download com retomada, servidor sem janela (`motor-llm-servidor`). Teste de contrato de ponta a ponta verde (`nucleo/tests/contrato.rs`, 12 cenários) |
| E2 | ✅ 19/12 (CPU) | reuso de KV (corte nos modelos de atenção; **instantâneo** no fim do histórico nos recorrentes), system processado na abertura, `DETALHE_NENHUM` sem softmax, deltas sem cortar caractere, textos de parada, cancelamento entre blocos do prefill, prioridade alta. CPU: kernels AVX2+FMA (escolhidos em tempo de execução) e linear sem alocação por linha — Gemma decode **1,65 → 6,36 tok/s**, prefill 22 → 31 tok/s; Qwen decode 14,4 tok/s. D7/D8/D12 vão com a GPU (E3) e a tela (E4) |

| Q8 (pedido do dono, 19/12) | ✅ | pesos em **Q8 por padrão** (blocos de 32 int8 + escala f16, convertidos na carga), bf16 como opção por modelo. Perda medida (`examples/qualidade_q8.rs`, 5 prompts, teacher forcing): Gemma 4 E2B — token guloso igual em **202/202 posições**, KL médio 1,3e-3 bit; Qwen3.5 — 239/240 (99,6%), KL 8,6e-4 bit. CPU: Gemma decode 6,0 → 9,6 tok/s |
| E3 | ✅ 19/12 | GPU **nativa** (`motor/src/cuda.rs` + `kernels/motor.cu` → fatbin sm_75…sm_120 + PTX), driver carregado em tempo de execução (cudarc), sem Toolkit/Docker no destino. Gemma 4 residente (`gemma4_cuda.rs`): decode num grafo CUDA (com a cabeça), **prefill em lote** (gemm + atenção causal), RoPE na placa. RTX 3080 Ti: Gemma decode **111 tok/s (bf16) / 148 tok/s (Q8)** — antes 42–43 (cutile) —, prefill **1.684 tok/s** com 1.456 tokens (antes 52–64), aquecimento 1,9 s (antes 10–35 s), sem travar clock. GTX 1660 SUPER (sm_75, fora do cutile): 52,9 tok/s. Qwen/LFM3 pela linear a linear: Qwen 42,5 tok/s. Validação: kernels × CPU (≤ 2e-6), Gemma GPU × oficial (pior camada 6,9e-6, geração idêntica), GPU × CPU passo a passo com 600 tokens + 20 de decode (2,4e-6, mesmos tokens), corte do KV na placa (erro 0), contrato gRPC inteiro com o Gemma na GPU (TTFT 48 ms) |

| E4 | ✅ 19/12 | `portable\EvMachMotorLLM.exe` (crate `app`): janela sem moldura com barra própria (React), bandeja, instância única por pasta de dados, telas embutidas, `--na-bandeja`/`--sem-janela`/`--depuracao-remota`, saída limpa por `POST /api/janela/sair`. Telas: Conversa (sessão com KV vivo, raciocínio, métricas por resposta, parâmetros com ajuda, registro nenhum/básico/depuração), Depuração (linha do tempo, tokens, camadas, precisão, JSON), Modelos (onde roda/onde fica/formato/pré-carga, baixar com progresso, RAM e VRAM livres), Conexões (acessos, autoteste do gRPC, clientes, sessões, exemplo C#), Desempenho (TTFT e decode por pedido, placas, clock da memória com instalação por UAC), Configurações (todas com ajuda; inclui iniciar com o Windows). `rodar.ps1` nativo (sem Docker). Validação `ferramentas/validar-app.mjs`: 13/13 (prints em `.docs/validacoes/motor-llm-app-2026-12-19/`); autoteste do gRPC 0,64 ms (pipe) / 0,92 ms (TCP) por chamada |

| E5 | ✅ 19/12 | imagem no Gemma 4: pré-processamento oficial com o **bicúbico do Pillow reproduzido bit a bit** (`motor/src/imagem.rs`), torre de visão (`gemma4_visao.rs`: lineares com recorte, RoPE 2D axial, atenção bidirecional, pooling 3×3, projeção) **residente na GPU**, entrada mista token/vetor no modelo (`forward_entradas`), PLE das posições de imagem pelo token de preenchimento. Validação contra o oficial (`ferramentas/referencia_imagem.py`, `motor/tests/visao.rs`): pré-processamento com diferença **zero**, torre 1,7e-6 (GPU) / 2,8e-6 (CPU), logits 7e-7, **geração gulosa idêntica**. Torre na RTX 3080 Ti: 65 ms (70 tokens), 187 ms (140), 652 ms (280). No contrato: PNG/JPEG/WebP/BMP/GIF e pixels crus BGRA/RGBA/RGB (BGRA = PNG, mesma resposta), KV reaproveitado com a imagem dentro (2º turno: TTFT 54 ms), cache das imagens já codificadas (mesma imagem de novo: TTFT 868 → 286 ms) — `nucleo/tests/imagem.rs` |
| E6 | ✅ 19/12 | sessão ao vivo: quadros no formato oficial de vídeo do Gemma 4 (`mm:ss <\|image>` + `<\|video\|>`×N + `<image\|>`, separados por espaço), quadros seguidos na mesma fala, janela de `max_quadros` (os mais antigos saem), orçamento por quadro (70 padrão), processamento na chegada (quadro de 320×240: ~170–300 ms, contexto pronto para a pergunta: TTFT 53 ms), `descartar_se_ocupado` respondido na hora e **geração automática efêmera** (`gerar_a_cada_ms` + `pergunta`: só roda com quadro novo, `pedido_id` `<sessão>-auto-<n>`, pergunta/resposta fora do histórico). A configuração ao vivo é lida sem esperar a sessão (o `Adicionar` não trava o servidor durante uma geração) — `nucleo/tests/ao_vivo.rs` |
| E7 | ✅ 19/12 | **JSON por esquema** com `llguidance` 1.11 (máscara de tokens a cada passo; separadores fixos `", "`/`": "` — com espaço livre o modelo, amostrando, enchia a resposta de quebras de linha até o `max_tokens`; sem raciocínio quando há esquema; analisador do vocabulário pré-montado em segundo plano na carga): **100/100 respostas válidas** com temperatura 1 e sementes diferentes, decode 136 tok/s; esquema inválido → `ESQUEMA_INVALIDO`. **Chamada de ferramenta**: intérprete do formato nativo do Gemma 4 (`call:NOME{…}` com `<\|"\|>`), do XML do Qwen 3.5 (tipos pelo esquema da ferramenta) e do JSON Hermes; ciclo completo (pedido → `ChamadaFerramenta` + `Fim` motivo `ferramenta` → `ResultadoFerramenta` → resposta que usa o resultado). De brinde, o **amostrador** deixou de ordenar o vocabulário inteiro a cada token: decode com temperatura > 0 foi de 31 para 111 tok/s (distribuição exata, testada contra o softmax) — `nucleo/tests/estruturado.rs`, `ferramentas::testes`, `geracao::testes` |
| E8 | ✅ 19/12 | validação de ponta a ponta do app (`.\rodar.ps1 -Acao validar`) **22/22**:<br>• telas;<br>• conversa com imagem, ferramenta e JSON pela tela;<br>• autoteste do gRPC;<br>• um **cliente gRPC externo** de verdade (`nucleo/examples/cliente_externo.rs`, outro processo, pelo pipe: texto, imagem, JSON, ferramenta e ao vivo).<br>Prints em `.docs/validacoes/motor-llm-app-2026-12-19/`. Tela Conversa ganhou as **ferramentas de teste** (declarar, ver a chamada, devolver o resultado). Medidos no nativo:<br>• "manter a placa acordada" e "travar o clock" sem ganho (a placa fica em P2 com o modelo residente; padrão de "acordada" passou a desligado);<br>• "iniciar com o Windows" grava e remove o registro;<br>• `--na-bandeja` abre sem janela.<br>`PROTOTIPO.md` reescrito; `docs/DESEMPENHO.md` novo; `GPU.md` e `PAINEL.md` atualizados; `portable\` regerada |
| E9 | ✅ 19/12 | [`docs/INTEGRACAO_MODBRIDGE.md`](INTEGRACAO_MODBRIDGE.md) + a biblioteca **`ModBridge.Llm`** (`clientes/csharp/`, net10.0, sem pacote novo).<br>**14/14 contra o motor de verdade** (`ModBridge.Llm.Teste`):<br>• streaming, sessão com reaproveitamento;<br>• JSON tipado de `record`/`enum`;<br>• imagem e quadro BGRA cru;<br>• ao vivo com pergunta automática;<br>• ferramentas tipadas;<br>• cancelamento, duas sessões;<br>• motor fora do ar em 14 ms;<br>• motor fechado e reaberto com a sessão voltando sozinha.<br>Integração conferida contra o **código atual do modbridge** numa cópia temporária (`validar-integracao.ps1`):<br>• Scripting + biblioteca + cola + exemplo `09-CompanheiroQueConversa` + receitas do guia: 0 erros/0 avisos;<br>• exemplo compilado pelo `ScriptCompiler` e rodado num `AssemblyLoadContext` coletável chamando o motor;<br>• contexto descarregado.<br>O repositório do modbridge não foi tocado |

Ordem: E0 → E1 → E2 → E3 → E4 → E5 → E6 → E7 → E8 → E9 — **todas entregues em 19/12/2026**. A E4 pode correr em paralelo com a E3, porque o
app funciona na CPU enquanto a GPU nativa não fica pronta. A E7 só depende da E2.

### A GPU nativa (Q1)

- **Kernels** em `motor/kernels/*.cu`: os 12 do residente (gemv bf16 nas variantes 8/16 com split-K, rmsnorm,
  norma+RoPE, atenção de 1 token com softmax online, GELU·u, softcap…) e os 4 do linear a linear, mais os novos
  do prefill em lote (gemm bf16 em tiles e atenção causal de vários tokens).
- **Compilação**: `nvcc -ptx` para `compute_75`, com o CUDA Toolkit instalado **no Windows**
  (`rodar.ps1 -Acao kernels`). O PTX gerado fica versionado em `motor/kernels/ptx/`. Assim, quem só compila o
  Rust não precisa do toolkit, e a máquina de destino precisa só do driver NVIDIA: ele compila o PTX para a
  placa no primeiro uso e guarda no cache dele (D12).
- **Execução**: crate `cudarc` (só a API do driver: módulo, stream, memória, grafo CUDA). O desenho é o mesmo
  do `residente.rs` (ponteiros, uma fila, posição lida da placa, grafo regravado quando o KV cresce).
- **Duas placas**: a RTX 3080 Ti (sm_86, com bf16 nos tensor cores) e a GTX 1660 SUPER (sm_75, sem tensor
  cores: o mesmo PTX, pelo caminho FMA). Cabe o Gemma normal (~4,4 GB) em cada uma.
- **Validação**: os mesmos testes de hoje (kernel × CPU, modelo × CPU, modelo × oficial), agora rodando no
  Windows.
- **Risco**: é a etapa mais longa, e o ganho depende de afinar os kernels como foi feito com o cutile
  (`gemv_bancada`). Enquanto isso, o app funciona na CPU nativa.

## 9. O modbridge (análise para o guia)

[ModBridge](https://github.com/evmach-games/modbridge): a API única para controlar jogos por mod. Tem um bridge em Rust
(sidecar), shims dentro de cada jogo e o host em C# (.NET 10) que roda scripts com recarga a quente.
Só leitura daqui.

### 9.1 O que importa para a integração

| Ponto | O que o modbridge tem | Consequência para o motor e para o guia |
|---|---|---|
| Onde a lógica mora | "O jogo só traduz; toda a lógica de mod fica nos scripts C#" (ARCHITECTURE §1.2) | o cliente do LLM é uma biblioteca **.NET do host**. Bridge e shim não mudam |
| Pacotes | gestão central em `host\Directory.Packages.props`: Grpc.Net.Client 2.85.0, Google.Protobuf 3.37.1, Grpc.Tools 2.86.0 | o cliente **não traz pacote novo**: usa os três que já estão lá |
| Geração do gRPC | `ModBridge.Sdk.csproj` gera só `proto\modbridge\v1\*.proto` | o contrato do motor vai para `proto\motorllm\v1\` com um item `Protobuf` próprio na biblioteca nova, sem misturar com o `modbridge.v1` |
| Transporte | pipe `\\.\pipe\modbridge-control` + TCP 47900, com o mesmo código em .NET (`ConnectCallback` + `NamedPipeClientStream`) e em Rust (tonic + `NamedPipeServer`) | o motor oferece o mesmo par (§5). O guia reaproveita o padrão do `ModBridgeClient.CreateChannel` |
| Portas em uso | 47800 (Game Link), 47900 (Control), sem registro formal (CONTRACTS §3, COMO-RODAR §13) | motor em **47950** + pipe `motor-llm`, que entram nas duas tabelas |
| Estilo da API | identificadores em inglês (`ModBridgeClient`, `SayAsync`), métodos `...Async` com `ct` por último, argumentos nomeados, streaming como `IAsyncEnumerable`, exceções `ModBridgeException`, texto de log e docs em português | a fachada segue o mesmo estilo **[Q6]** |
| Scripts | `IModScript` / `ScriptContext` (`Client`, `Session`, `State`, `Log`, `Commands`, `Fire`…); modo projeto com `[OnEvent]`, `[Action]`, `IAsyncAction.RunAsync(ctx, args, ct)` | os métodos prontos recebem o `ctx`/`ct` e devolvem `Task`/`IAsyncEnumerable` |
| Carga dos scripts | Roslyn + `AssemblyLoadContext` coletável por versão; as referências vêm das assemblies já carregadas no processo (`TRUSTED_PLATFORM_ASSEMBLIES`); não há `Resolving` | a biblioteca precisa estar no grafo de dependências do **Host, do Studio e do Runtime**. Caminho: `ModBridge.Scripting` → `ModBridge.Llm`. Por `AdditionalReferences` compila mas falha em tempo de execução |
| Descarregar a versão antiga | um contexto só é coletado se nada o segura; a biblioteca carrega no contexto padrão (não coletável) | a biblioteca **não guarda delegate, evento nem objeto do script**. A conexão é um singleton do processo, que sobrevive às recargas, o que também é o mais rápido |
| Parada | `StopTimeout` de 3 s; as ações assíncronas são canceladas antes | chamada longa ao LLM vai em `IAsyncAction` com `ct`; o cancelamento chega ao motor (§5, "cancelar ao cair") |
| Quadros | BGRA8 compacto (`stride = largura·4`), até 1280×720 por padrão, 30 fps, sob demanda (`CaptureFrameAsync`), `Frame.Data` é `byte[]` | `AnalyzeFrameAsync(Frame, pergunta)` manda o quadro **cru**; o motor converte |
| Áudio | loopback f32le (ou s16le 48 kHz), 1–2 canais, na taxa do dispositivo, anel de ~4 s; **sem reamostragem** | `AudioReader.ReadSamples` → o motor reamostra |
| IA hoje | nenhuma menção a LLM nos docs. O "IA" de lá é a IA de jogo (`GoalSelector`) | encaixes naturais: o companheiro (`companion.interact`, `player.chat` → LLM → `Companions.SayAsync`), a percepção (`GetPerception`, `sound.played`) como contexto do prompt, e **visão** nos jogos sem shim (BG3, Witcher 3, Cyberpunk), onde o quadro é o único jeito de ler o estado |
| Opcional | "o ModBridge não pode exigir que o usuário instale nada além dele" (ARCHITECTURE §13); o precedente é o ViGEmBus, que, se falta, só desliga a capacidade e registra o porquê | motor fora do ar ⇒ `IsAvailable = false`, exceção própria e mensagem clara, sem derrubar o script |
| Exemplos | STUDIO-CONTRACTS §7: todo exemplo roda **contra o mock** sem alteração | um exemplo com LLM precisa funcionar (degradado) sem o motor |
| Regras | `TODO(fase-N, jogo): …` ou o CI recusa; nada de nome de jogo no SDK; pacote novo entra no `Directory.Packages.props` e na tabela da CONTRACTS §2 | o guia segue as três |
| Árvore de trabalho | estava sendo editada durante a análise (Studio, modo projeto: `ProjectHost.cs`, `BridgeService.cs`, `ProjectAgent.cs`) | o guia cita só a API estável e é **reconferido** contra o repositório na E8 |

### 9.2 O que o guia vai ensinar a montar (proposta, opcional para o modbridge)

```
modbridge\
├── proto\motorllm\v1\motorllm.proto          ← cópia do contrato do motor (fonte: este protótipo)
└── host\src\ModBridge.Llm\                   ← biblioteca nova, net10.0, sem pacote novo
    ├── MotorLlmClient.cs        conexão (pipe → TCP, MOTORLLM_ENDERECO), singleton do processo,
    │                            reconexão com recuo, IsAvailable, modelos e capacidades do BemVindo
    ├── LlmSession.cs            sessão com nome fixo (sobrevive ao hot reload): Send/Ask, histórico
    ├── LlmStream.cs             IAsyncEnumerable<LlmDelta> (texto, pensamento, fim com métricas)
    ├── Media.cs                 Frame (BGRA do modbridge) → Parte do contrato, sem cópia extra
    ├── LiveVision.cs            sessão ao vivo: empurra quadros do FrameReader a N fps e pergunta quando quiser
    ├── Tools.cs                 ferramentas: [LlmTool] em métodos C#, despacho automático da ChamadaFerramenta
    ├── LlmOptions.cs · Exceptions.cs (LlmUnavailableException, LlmMediaNotSupportedException…)
    └── Presets.cs               métodos prontos: ChatAsync, AskAsync, AskJsonAsync<T> (esquema gerado do
                                 tipo C#), DescribeFrameAsync, WatchAsync (ao vivo), AskWithToolsAsync
host\src\ModBridge.Scripting\  → ProjectReference para ModBridge.Llm + extensão ctx.Llm()
host\examples\09-CompanheiroQueConversa\   (opcional) exemplo que degrada sem o motor
```

Uso pretendido num script (ilustrativo; os nomes finais saem da implementação):

```csharp
public override async Task OnEvent(ScriptContext ctx, GameEvent e)
{
    if (!e.Is(EventTypes.CompanionInteract)) return;
    var llm = ctx.Llm();                                   // conexão do processo, já aberta
    if (!llm.IsAvailable) { ctx.Log.Warn("motor-llm fora do ar; companheiro sem fala"); return; }
    var conversa = llm.Session("companheiro", system: "Você é o companheiro do jogador…");
    var fala = await conversa.AskAsync("O jogador falou com você.", ct: ctx.CancellationToken);
    await ctx.Session.Companions.SayAsync(companheiroId, fala, ct: ctx.CancellationToken);
}
```

## 10. Verificação (o que prova que ficou pronto)

| O quê | Como |
|---|---|
| Correção não regrediu | `tests/referencia.rs` (CPU × oficial) e `residente_modelo.rs`: os mesmos limites de hoje |
| GPU nativa | cada kernel × CPU (como `tests/residente.rs`); Gemma na GPU nativa × oficial: pior camada ~1e-6, geração gulosa idêntica |
| Prefill em lote | logits do lote × token a token ≤ 1e-5; mesma geração gulosa |
| Reuso de KV | conversa de 5 turnos com e sem reuso: **mesmos tokens** (temperatura 0) e TTFT menor |
| Imagem | pré-processamento e torre de visão × `transformers`, camada a camada; resposta a imagens sintéticas fixas (formas e cores, texto desenhado); quadro BGRA cru × o mesmo quadro em PNG: mesmos embeddings |
| Quadros ao vivo | 60 s empurrando quadros a 2 fps: memória estável, descarte do mais antigo, pergunta respondida sobre o último quadro |
| JSON e ferramentas | 100 gerações com temperatura > 0: todas JSON válido no esquema; ciclo de ferramenta completo (pede → resultado → resposta final) |
| Contrato gRPC | cliente Rust: canal, sessão, streaming, cancelamento no meio, dois clientes ao mesmo tempo, mídia grande, erro legível |
| App | `cargo test` + `clippy -D warnings`; `build` + `lint` do front; cenários de tela pela depuração remota; print do fluxo principal |
| Desempenho | `docs/DESEMPENHO.md`: TTFT e tok/s, antes × depois, por modelo e dispositivo |

### 10.1 Conferência de fechamento (19/12/2026)

Cada critério acima, com a evidência:

| Critério do §10 | Situação | Evidência |
|---|---|---|
| Correção não regrediu | ✅ | `motor/tests/referencia.rs`: Gemma 2,2e-6 e Qwen 1,4e-6 por camada, geração idêntica. O `residente_modelo.rs` (cutile) foi substituído por `cuda_modelo.rs` |
| GPU nativa | ✅ | `motor/tests/cuda.rs` (cada kernel × CPU, ≤ 2e-6); Gemma na GPU × oficial: pior camada 6,9e-6, geração idêntica |
| Prefill em lote | ✅ | `cuda_modelo.rs`: 600 tokens em dois blocos + 20 de decode × CPU passo a passo (2,4e-6, mesmos tokens); o corte do KV dá o mesmo que recomeçar (< 1e-5) |
| Reuso de KV | ✅ | `nucleo/tests/reuso.rs`: 5 turnos pela sessão × do zero a cada turno, **mesmas respostas** nos 5; 1º token médio dos turnos 2–5: 49 ms × 110 ms |
| Imagem | ✅ | **Contra o oficial** (`motor/tests/visao.rs`): pré-processamento com diferença 0, torre 1,7e-6, geração idêntica.<br>**Imagens sintéticas** (`nucleo/tests/imagem.rs`): a casa (formas e cores) é descrita certo, e o texto desenhado na placa é lido ("PADARIA 42").<br>**BGRA cru × PNG**: mesmos pixels e mesma identidade, logo os mesmos embeddings pelo cache, e a mesma resposta |
| Quadros ao vivo | ✅ | `nucleo/tests/ao_vivo.rs` (`--ignored`): 60,0 s a 2 fps, 120 quadros diferentes, sem descarte; RAM −19 MiB, VRAM 0, contexto parado em 582 tokens; a pergunta acerta o último quadro. Os antigos saem em bloco de ⌈max/3⌉ (com descarte de um em um, ~600 ms por quadro não acompanhava 2 fps) |
| JSON e ferramentas | ✅ | `nucleo/tests/estruturado.rs`: 100/100 JSON válidos com temperatura 1; ciclo de ferramenta completo |
| Contrato gRPC | ✅ | `nucleo/tests/contrato.rs`: canal, sessão, streaming, cancelamento no meio, dois clientes, erro com código e frase, pipe. `imagem.rs`: mídia grande (1280×720 BGRA, 3,7 MB) |
| App | ✅ | `rodar.ps1 -Acao testes` (cargo test + clippy `-D warnings` + build/lint do front); `rodar.ps1 -Acao validar` **22/22** pela depuração remota, com prints |
| Desempenho | ✅ | `docs/DESEMPENHO.md`: antes × depois, por modelo e dispositivo |

E cada otimização do §6:

| # | Situação | Evidência |
|---|---|---|
| D1 prefill em lote | ✅ | 1.684 tok/s (antes 52–64) |
| D2 reuso do KV | ✅ | `reuso.rs`; recorrentes pelo instantâneo (`contrato.rs` no Qwen) |
| D3 system na abertura | ✅ | `contrato.rs` passo 2 |
| D4 residência configurável | ✅ | VRAM/RAM/disco por modelo; RAM → VRAM em 2,1 s; **memória travada** (mínimo duro do working set, 8,0 GB no app, `/api/placa`) |
| D5 dispositivo por modelo | ✅ | `cpu`, `gpu:0`, `gpu:1` (GTX 1660: 52,9 tok/s) |
| D6 sem telemetria no `NENHUM` | ✅ | o detalhe `nenhum` é o padrão do gRPC |
| D7 amostragem na placa | ✅ | argmax na GPU, desce só o id: 146–148 → **166–174 tok/s**, mesmos tokens (`cuda_modelo.rs`) |
| D8 placa acordada | ✅ medido | sem ganho no nativo: a placa fica em P2 com o modelo residente. O padrão passou a desligado; as duas opções seguem disponíveis |
| D9 CPU nativa | ✅ | 1,3 → 9,6 tok/s |
| D10 gRPC sem atraso | ✅ | `tcp_nodelay` + janela adaptativa; `Saude` em 0,64/0,92 ms |
| D11 cancelamento imediato | ✅ | entre blocos do prefill; `contrato.rs` passo 7; o cliente C# cancela no meio e a sessão fica livre |
| D12 cache dos kernels | ✅ não se aplica | os kernels vêm pré-compilados no fatbin (sm_75–sm_120): não há JIT; o aquecimento é de 1,9 s |

Legado da fase de estudo, como o plano manda:
- **Saíram** o painel antigo (`painel/`: servidor + página HTML/JS), o `trabalhador` (o motor como cliente
  dele) e o `ferramentas/validar-painel.ps1`. É o que dizem o §4 ("substituídos pelo app") e o P1 ("a página
  HTML/JS da D12 sai"). As dependências que só o `trabalhador` usava saíram do crate `motor`.
- A pasta não está em git, então antes de remover foi guardada uma cópia em
  `.backup/legado-fase-estudo-2026-12-19.zip` (local, fora do git, com os caminhos originais).
- **Ficam** `docker/` e a feature `cutile`, desligada, como histórico do estudo (Q1/B9).
- O workspace compila e o clippy segue limpo.

## 11. Decisões do dono (19/12/2026)

| # | Pergunta | Resposta |
|---|---|---|
| Q1 | GPU no app do Windows (o cutile só roda em Linux) | **GPU nativa**: backend CUDA próprio pelo driver, kernels em CUDA C → PTX embutido no .exe, sem Docker, nas duas placas. O cutile e o Docker ficam só como histórico do estudo (B9) |
| Q2 | Mídia | **Só imagem agora** (Gemma 4 E2B). Áudio e vídeo nativo depois; o contrato já os reserva |
| Q3 | Streaming da mídia | **Clipe e ao vivo**. Como a mídia desta rodada é só imagem, "ao vivo" = **quadros** empurrados continuamente numa sessão (E6). Áudio ao vivo entra junto com o áudio |
| Q4 | Vários pedidos ao mesmo tempo | **Fila por modelo**, com prioridade e cancelamento; uma cópia do modelo em cada placa atende dois em paralelo |
| Q5 | Onde fica o guia | **`prototipos/motor-llm/docs/INTEGRACAO_MODBRIDGE.md`**; nada é escrito no repositório do modbridge |
| Q6 | Idioma | **Contrato em português; fachada C# em inglês**, como o `ModBridge.Sdk` |
| Q7 | Segurança | **Sem chave**: só 127.0.0.1 e o pipe local |
| Q8 | Extras | **JSON por esquema** e **chamada de ferramentas** (E7) |

### Decisões que tomei por padrão (diga se discorda)

| # | Decisão | Por quê |
|---|---|---|
| P1 | Painel em **React + @evmach/ui** a partir do `templates/parcel`, embutido no .exe; a página HTML/JS da D12 sai | é o padrão de programa do workspace e do comunidade-desktop; a tela ganha o "?" em toda configuração |
| P2 | Executável `EvMachMotorLLM.exe`; dados em `portable\dados\` (recuo `%LOCALAPPDATA%`); **pasta de modelos configurável**, padrão `portable\dados\modelos` | regra de programa. Os modelos têm ~2–10 GB cada, por isso a pasta é configurável (outro disco, por exemplo) |
| P3 | Os modelos são **baixados de novo, direto no Windows**, pelo app; o volume Docker é ignorado | sem Docker (B9) |
| P5 | Iniciar com o Windows: **desligado** de fábrica; fechar a janela: vai para a bandeja | o motor segura RAM/VRAM; ligar no boot é escolha consciente |
| P6 | `detalhe` padrão do gRPC externo = `NENHUM` (o mais rápido); o painel usa `DEPURACAO` | a telemetria de depuração custa por token |
| P7 | Padrão de residência ao abrir: o **modelo padrão (Gemma 4 E2B) na VRAM da RTX 3080 Ti**, aquecido; os outros no disco | é o que o jogo vai chamar; a 1ª resposta não paga a carga |
| P8 | JSON por esquema com o crate **`llguidance`** | máscara em ~50 µs por token e cobertura ampla de JSON Schema; fazer do zero sairia mais lento |
| P9 | Backend nativo com o crate **`cudarc`** (só a API do driver) | grafo, stream, memória e módulo PTX sem CUDA Toolkit na máquina de destino |
| P10 | Transporte: pipe `\\.\pipe\motor-llm` + TCP `127.0.0.1:47950`, com a variável `MOTORLLM_ENDERECO` | o mesmo par e a mesma ordem de resolução do Control API do modbridge; a porta não colide com 47800/47900 |
