# Tela "Comparar modelos": como foi desenhada

> Pedido do dono (20/12/2026): uma tela nova, com item próprio no menu, para comparar modelos no que o projeto usa.
> Em português, com resultados em JSON, para rodar a mesma comparação na máquina final.
> **Base:** o Gemma 4 E4B. **Tamanho:** 7 tipos de cenário, 50 ou mais de cada.
>
> Junto, entram os modelos brasileiros: S5-nano (Maritaca), Manacá-1B (LNCC) e Tucano 3 (Polygl0t). Para o
> Tucano, o motor ganha a arquitetura **Qwen3**. Uma fase só.

## 1. Decisões

| # | Decisão | Por quê |
|---|---|---|
| C1 | Correção **verificável**, sem modelo juiz. Cada cenário traz o esperado (a ação certa, os campos do JSON, o número, o texto da imagem, "responde em português e não sai do personagem") e o motor confere | um juiz-modelo puxa para o próprio estilo e muda com o juiz; a conferência é reprodutível em qualquer máquina |
| C2 | Os cenários vão **embutidos no executável**. Cenários extras podem ser postos em `dados\comparacao\cenarios\*.json`, sem recompilar | a mesma comparação roda igual na máquina final; o dono acrescenta casos sem build |
| C3 | Imagens **sintéticas**, geradas por script com a resposta conhecida: formas, cores, contagens, texto na imagem, posição | nada de dado real; o esperado é exato |
| C4 | Sem busca na web nos cenários de ferramentas: só calculadora e calendário, com datas fixas | busca depende da internet e do dia, e o resultado não se reproduz |
| C5 | Temperatura 0, um modelo carregado por vez. Um modelo que não estava carregado sai da memória ao terminar | comparação justa; não disputa a placa com o próprio teste |
| C6 | Resultado em `dados\comparacoes\<id>\resultado.json`. Leva a máquina (CPU, placas, RAM), a configuração da rodada e, por cenário, a resposta, cada conferência, os tempos e os tokens | é o arquivo para trazer da máquina final |
| C7 | O Escolher roda numa tarefa própria da rodada (`comparacao/<id>`), sem exploração, e é zerado no fim | não suja o aprendizado do dono |

## 2. Os 7 tipos

| Tipo (`tipo`) | O que mede | Como confere |
|---|---|---|
| `conversa` | fala de NPC em português, no papel (system = ficha) | idioma pt, não sai do personagem (sem "como IA"), contém o essencial, tamanho |
| `imagem` | imagem + pergunta | número, cor ou texto esperado |
| `json` | decisão por esquema JSON | JSON válido, campo igual/em lista/faixa |
| `escolher` | tática pelo nível 2 (Escolher) | a escolhida está entre as aceitas |
| `ferramentas` | conta e data pelas ferramentas internas | usou a ferramenta + número/data certos |
| `traducao` | PT→EN e EN→PT, frases de jogo | idioma de saída + termos-chave |
| `raciocinio` | lógica curta em português, resposta única | resposta final igual à esperada |

## 3. Formato dos cenários (contrato entre o conteúdo e o executor)

Um arquivo por tipo, em `nucleo/comparacao/cenarios/<tipo>.json`:

```json
{
  "tipo": "conversa",
  "versao": 1,
  "cenarios": [
    {
      "id": "conversa-001",
      "titulo": "ferreira recebe pedido de espada",
      "sistema": "Você é Bruna, ferreira da vila Pedra Alta…",
      "mensagens": [{ "papel": "user", "texto": "Bom dia! Você faz uma espada para mim?" }],
      "max_tokens": 120,
      "verificar": [
        { "tipo": "idioma", "valor": "pt" },
        { "tipo": "nao_contem", "valores": ["como uma ia", "modelo de linguagem", "assistente virtual"] },
        { "tipo": "contem_algum", "valores": ["espada", "lâmina"] },
        { "tipo": "max_palavras", "valor": 80 }
      ]
    }
  ]
}
```

Campos por tipo (além de `id`, `titulo` e `verificar`):

| Tipo | Campos |
|---|---|
| `conversa`, `traducao`, `raciocinio` | `sistema` (opcional), `mensagens` (a última é do usuário), `max_tokens` |
| `imagem` | `imagem` (nome do arquivo em `nucleo/comparacao/imagens/`) — vai como parte da ÚLTIMA mensagem do usuário —, `mensagens`, `max_tokens` |
| `json` | `sistema`, `mensagens`, `esquema` (objeto JSON Schema), `max_tokens` |
| `escolher` | `papel`, `situacao`, `opcoes` ([{nome, descricao}]) |
| `ferramentas` | `mensagens`, `ferramentas_internas` (["calculadora"], ["calendario"] ou as duas), `max_tokens` |

Conferências (`verificar[].tipo`). O texto é normalizado antes: minúsculas, sem acento, espaços simples.

| Tipo | Campos | Passa quando |
|---|---|---|
| `idioma` | `valor`: `pt` ou `en` | as palavras-função da resposta são majoritariamente do idioma |
| `contem_algum` | `valores` | contém pelo menos um |
| `contem_todos` | `valores` | contém todos |
| `nao_contem` | `valores` | não contém nenhum |
| `palavra` | `valores` | algum valor aparece como palavra inteira (para respostas curtas: "Ana", "azul") |
| `min_palavras`, `max_palavras` | `valor` | contagem de palavras |
| `numero` | `valor`, `tolerancia` (0 se ausente) | algum número da resposta ±tolerância. Lê "7.006.652", "7006652", "1.126,83", "1126.83" e "-3" |
| `json_valido` | — | a resposta é um objeto JSON |
| `campo_igual` | `campo` (caminho com `.`), `valor` | igual (texto normalizado; número exato) |
| `campo_em` | `campo`, `valores` | está entre os valores |
| `campo_entre` | `campo`, `min`, `max` | número no intervalo |
| `campo_contem` | `campo`, `valores` | o texto do campo contém algum |
| `escolha_em` | `valores` | a escolhida do Escolher está entre as aceitas |
| `usou_ferramenta` | `nome` | o motor usou essa ferramenta interna |

**Pontuação do cenário:** acerto = todas as conferências passaram. A pontuação vai de 0 a 1 (fração que passou).

Imagens: PNG em `nucleo/comparacao/imagens/` (até 640×480, poucos KB cada), geradas por
`ferramentas/gerar_imagens_comparacao.py`. O mesmo script escreve `nucleo/comparacao/cenarios/imagem.json` e
`nucleo/src/comparacao_imagens.rs`:

```rust
//! Gerado por ferramentas/gerar_imagens_comparacao.py — não editar à mão.
pub const IMAGENS: &[(&str, &[u8])] = &[("img-001.png", include_bytes!("../comparacao/imagens/img-001.png")), …];
```

## 4. Executor (`nucleo/src/comparacao.rs`)

- Uma rodada de cada vez, numa thread. Antes dos cenários, cada modelo é aquecido fora da conta: a carga e o
  analisador da restrição JSON vão para `carga_ms`, e não para o 1º cenário.
- Para cada modelo (a base primeiro) e cada cenário dos tipos escolhidos:
  - **Escolher:** passa pelo `Nucleo::escolher`.
  - **Os demais:** passam pela pergunta avulsa (`gerar_avulso`), com temperatura 0, `pensar` conforme a rodada, o
    esquema e as ferramentas internas forçadas (independem do modo configurado).
- **Por cenário guarda:** acerto, pontuação, cada conferência (ok + detalhe), a resposta, o 1º token, a resposta
  completa, os tokens gerados, tok/s, as ferramentas usadas e o erro.
- **Por modelo × tipo:** acerto %, pontuação média, p50/p95 da resposta completa, p50 do 1º token, tok/s médio. Contra
  a base: diferença em pontos e cenários ganhos/perdidos.
- **Gravação:** em `dados\comparacoes\<id>\resultado.json`, ao fim de cada modelo e no fim da rodada.

## 5. API do painel

| Rota | Corpo / resposta |
|---|---|
| `GET /api/comparacao/catalogo` | `{ tipos: [{ tipo, titulo, descricao, quantidade, extras }], base_sugerida: "gemma-4-E4B-it" }` |
| `POST /api/comparacao/iniciar` | `{ modelos: string[], base: string, tipos: string[], por_tipo: number (0 = todos), pensar: boolean }` → `{ id }` |
| `GET /api/comparacao/andamento` | `{ rodando, id, modelo, tipo, cenario, feitos, total, inicio_unix_ms, erros: string[] }` (sem rodada: `rodando=false` e o último id) |
| `POST /api/comparacao/cancelar` | → `{ ok }` |
| `GET /api/comparacao/historico` | `[{ id, inicio_unix_ms, fim_unix_ms, base, modelos, tipos, completa, maquina: { cpu, placas, ram_gb } }]`, da mais nova para a mais antiga |
| `GET /api/comparacao/resultado?id=` | o `resultado.json` inteiro (§6) |
| `DELETE /api/comparacao/{id}` | apaga a rodada |
| `POST /api/comparacao/abrir-pasta` | abre `dados\comparacoes` no Explorador |
| `GET /api/comparacao/imagem/{nome}` | o PNG de um cenário de imagem (para a tela mostrar) |

## 6. `resultado.json`

```json
{
  "id": "cmp-2026-12-20_103000", "versao": 1, "inicio_unix_ms": 0, "fim_unix_ms": 0, "completa": true,
  "maquina": { "cpu": "…", "placas": ["RTX 3080 Ti 12 GB"], "ram_gb": 48 },
  "config": { "base": "gemma-4-E4B-it", "modelos": ["…"], "tipos": ["…"], "por_tipo": 0, "pensar": false },
  "modelos": [
    {
      "modelo": "gemma-4-E4B-it", "dispositivo": "gpu:0", "precisao": "q8", "erro": "", "carga_ms": 0,
      "resumo": { "acerto": 0.82, "pontuacao": 0.9, "cenarios": 350, "ms_total_p50": 0, "ms_total_p95": 0, "ttft_p50": 0, "tok_s": 0 },
      "por_tipo": { "conversa": { "acerto": 0.9, "pontuacao": 0.95, "cenarios": 50, "ms_total_p50": 0, "ms_total_p95": 0, "ttft_p50": 0, "tok_s": 0, "contra_base": { "pontos": 0, "ganhos": 0, "perdas": 0 } } },
      "cenarios": [
        { "id": "conversa-001", "tipo": "conversa", "titulo": "…", "entrada": "a última mensagem (ou a situação do Escolher)",
          "imagem": "", "verificar": [ /* as conferências do cenário, como no arquivo */ ],
          "acerto": true, "pontuacao": 1, "resposta": "…",
          "conferencias": [{ "tipo": "idioma", "ok": true, "detalhe": "pt (8 de 9)" }],
          "ttft_ms": 0, "total_ms": 0, "tokens": 0, "tok_s": 0, "ferramentas": [], "erro": "" }
      ]
    }
  ]
}
```

## 6b. Referência embutida (o Gemma 4 E4B como padrão)

Pedido do dono: o resultado do E4B medido no desenvolvimento vai **embutido no executável**, em
`nucleo/comparacao/referencia/gemma-4-E4B-it.json`: a entrada do modelo no `resultado.json`, mais `maquina` e
`medido_em_unix_ms`.
- **Na máquina final:** com `usar_referencia` (o padrão quando a base é o E4B e a rodada é sem raciocínio), a base não
  roda e entra com essas respostas. O acerto vale em qualquer máquina; os **tempos** são os da máquina da medição.
  Para comparar tempo, rode a base ao vivo.
- **Cenário que mudou depois da medição** (outra entrada ou outras conferências): a base roda ao vivo e o motivo vai
  para `andamento.erros`.
- **Catálogo:** mostra quantos cenários de hoje a referência cobre.
- **Atualizar a referência:** rode `cargo run --release -p nucleo --example comparar -- <saida> gemma-4-E4B-it` e
  extraia a entrada do E4B (`ferramentas/extrair_referencia.py`).

## 7. Qwen3 no motor (para o Tucano 3)

- **O que é:** Qwen3 denso = a família do Llama com **RMSNorm por cabeça no Q e no K** (`q_norm`, `k_norm`), sem
  bias, RoPE comum.
- **Onde entra:** como variante em `motor/src/arquiteturas/llama.rs` (ou arquivo próprio, se ficar mais claro).
- **Validação:** contra o transformers oficial, camada a camada (`rodar.ps1 -Acao referencia` / `referencia-teste`),
  num modelo pequeno.
- **Chamada de ferramenta:** o formato do Qwen (`<tool_call>` JSON). O "pensar" segue o template (`enable_thinking`).

## 8. Como se prova

- Testes de unidade das conferências (números em formatos brasileiros, idioma, campos do JSON).
- Uma rodada curta (`por_tipo` = 3) com o E2B no teste de integração.
- A rodada completa: base E4B × E2B × S5-nano × Manacá × Tucano 3 (e os que couberem). Os números vão para
  `docs/DESEMPENHO.md`, e o `resultado.json` para `.docs/validacoes/`.
- A tela na validação de ponta a ponta (print) e a `portable\` atualizada.
