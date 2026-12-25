# Plano — nível 2 "Escolher" e menu "Aprendizado" no motor-llm

> Pedido: `docs/propostas/MOTOR-LLM-ESCOLHER.md`, no repositório do ModBridge (o desenho completo,
> com o lado do modbridge, em `APRENDIZADO-3-NIVEIS.md`, na mesma pasta). Este arquivo é a resposta do motor:
> o que vale, o que mudou em relação à proposta e por quê. **Uma fase só**: tudo entra junto.

## 1. Os três níveis (resumo)

| Nível | Onde | Tempo | Faz | Aprende |
|---|---|---|---|---|
| 1. Reflexo | modbridge | µs, no tick | escudo, recuar, atacar… | pesos por característica × ação, com crédito causal |
| **2. Escolher** | **motor** | ~50–150 ms de placa | escolhe a tática numa lista de ações válidas, **sem escrever texto** | **camada sobre o resumo do modelo, por (modelo, tarefa)** |
| 3. Deliberação | motor (o que já existe) | 0,4 s a alguns s | conversa, planos, ferramentas | não; lembra pela memória do modbridge no prompt |

**Onde fica cada aprendizado:**
- **Nível 1:** fica no modbridge (`.state/aprendizado/`) e aparece no Studio → "Aprendizado".
- **Nível 2:** fica no motor (`dados\aprendizado\<modelo>\<tarefa>\`) e aparece no menu "Aprendizado" do app do motor.

Os pontos de restauração do Studio guardam a tarefa do motor (`ExportarTarefa`/`ImportarTarefa`).

## 2. Decisões (do dono, pelo modbridge)

- O nível 2 usa o modelo da sessão do principal: o modbridge abre com o **Gemma 4 E4B**. O padrão do motor continua o
  E2B (D72); o aprendizado é por (modelo, tarefa), então não há conflito.
- Sem fala junto com a escolha (nunca). O LLM nunca é alterado (sem retreino).
- Exploração controlada pelo cliente por chamada: `AUTO`, `DESLIGADA` (perigo crítico), `TREINO`.
- Aprendizado global por tarefa (todos os NPCs da mesma tarefa aprendem juntos).

## 3. O que mudou em relação à proposta (o modbridge ajusta o cliente)

| # | Proposta | Como ficou | Por quê |
|---|---|---|---|
| A1 | ler "aproveitando o contexto/KV da sessão" | o Escolher lê numa **sessão derivada** (por sessão × tarefa), com memória própria. Usa da sessão do principal **só o system (a ficha)**, mais o `papel`; **não usa o histórico da conversa** | não esbarra numa resposta em andamento do principal, não suja a memória dele e permite pausar a fala entre tokens. Sem o histórico, o "resumo" de duas situações iguais sai igual: é dele que o aprendizado depende |
| A2 | `Resultado.recompensa`: parcial (soma) ou a do fechamento | **parciais = prévia** (só aparecem no menu); o **final traz o TOTAL** da decisão, com todas as partes | sem isso, quem manda parciais e depois o total contaria duas vezes |
| A3 | exploração só entre plausíveis (LLM ≥ 10%) | `AUTO`: ≥ 10%. **`TREINO`: todas as opções recebidas** (o cliente já manda só as válidas e só pede treino fora de perigo) | medido no "aqui, água cura": o Gemma 4 E2B dava **0,014%** à água. Com qualquer limiar, a camada nunca a tentaria e nunca aprenderia a regra |
| A4 | — | a camada compara cada opção com a recompensa **zero** (neutra) | as tabelas de impacto do modbridge já têm o zero como "nada aconteceu"; uma ação que só dá negativo perde para as não tentadas |
| A5 | — | campos a mais: `Escolha.modelo`; `DecisaoRegistrada.estado` (aberta, aprendida, ignorada, expirada), `experiencias` e `ms_calculo`; `ResumoTarefa.decisoes` e `abertas` | o menu precisa deles |
| A6 | — | `Escolher.imagens` fica reservado e, por ora, é recusado | visão no Escolher é futuro (proposta) |
| A7 | ajuste = 2·confiança·recompensa/σ, limitado a ±6, **somado** ao log do palpite | **média ponderada** entre o palpite (centrado na favorita) e o valor aprendido, pela confiança n/(n+3) | medido: somado, o ajuste tinha teto (~3) e nunca vencia um palpite 5.800× mais confiante e errado ("aqui, água cura"). Com a média, a experiência passa a mandar quando se acumula, e vira em ~1 minuto de jogo (160 decisões) |

**Cuidado do lado do modbridge:** o "parecido" vem do texto. Se o formato da frase canônica ou do `papel` mudar, as
experiências antigas ficam menos parecidas e o aprendizado recomeça aos poucos.

## 4. Como funciona no motor

1. **Prompt** (estável antes, variável depois, para a memória de contexto aproveitar):
   - **system:** a ficha da sessão + o `papel`;
   - **mensagem do usuário:** "Ações possíveis agora:" com `nome: descrição` de cada uma, depois a instrução de
     responder em JSON e, por último, `Situação: …`;
   - **começo da resposta:** `{"acao": "` (o mesmo formato da geração por esquema).
   - Com a mesma lista de ações, só a frase da situação é lida de novo.
2. **Probabilidades numa leitura:**
   - **Restrita às opções:** nos logits do fim do prompt, normaliza entre os primeiros tokens das opções.
   - **Desempate:** se duas opções começam igual, o motor avança um token naquele ramo e desempata ali (árvore de
     tokens). O resultado é exatamente a chance que a geração presa ao esquema daria a cada opção.
   - **Depois:** a memória volta ao ponto de antes, porque nada fica na conversa.
3. **Resumo:** a saída da última camada do modelo no ponto da decisão. Fica projetada em 256 números e centrada
   pela média da tarefa.
4. **Camada aprendida, por vizinhos parecidos** (veja a nota A7 abaixo):
   - **O que pesa:** experiências da mesma tarefa cujo resumo se parece com o de agora (cosseno; peso cai rápido
     com a diferença).
   - **Por opção:** a recompensa média das vezes em que ela foi escolhida em situações parecidas. Pesa pouco com
     pouca experiência e muito com bastante.
   - **Mistura (média ponderada):** logit = (1 − c)·palpite + c·valor. A confiança é c = n/(n+3); o palpite é
     log(p) − log(p da favorita), então a favorita vale 0; o valor é 2·recompensa média/σ, limitado a ±6. Com pouca
     experiência vale o modelo, com muita vale o que funcionou, sem teto que impeça a experiência de vencer um palpite
     confiante e errado.
   - **Opção nova:** começa só com o palpite. Opções que somem não apagam nada.
5. **Exploração:** chance ε = máx(2%, 20%/√(1 + experiências parecidas)) no `AUTO`, entre as de palpite ≥ 10%. No
   `TREINO`, 3× (mínimo 10%), entre todas as recebidas; enquanto alguma opção tiver menos de 8 experiências parecidas,
   a chance é de pelo menos 35% e só entre essas (21/12/2026: antes, 4 de 12 treinos curtos não aprendiam a regra). Zero no `DESLIGADA`. Prefere as opções menos experimentadas.
   A resposta diz `explorou = true`.
6. **Fura-fila:** os Escolher vão numa fila urgente do modelo. Uma geração longa em andamento pausa entre um token e
   outro, atende e retoma. A memória de cada sessão é separada, inclusive o grafo do decode na placa.
7. **Prazo:** se o pedido venceu esperando, a resposta é `atrasada = true`, sem calcular e sem `decisao_id`.
8. **Resultado:**
   - **final e executada:** vira experiência;
   - **`executada = false`:** fecha sem aprender ("ignorada");
   - **sem final em 10 min:** "expirada";
   - **decisão desconhecida:** `Erro` com `pedido_id` vazio (só registro).
9. **Guardado por tarefa** em `dados\aprendizado\<modelo>\<tarefa>\`:
   - as experiências: até 20 mil, com o resumo, as opções, as probabilidades, a escolha, a recompensa e as partes;
   - o registro das últimas decisões, inclusive as ignoradas e expiradas.
   - **Reprocessar** troca as recompensas por `decisao_id` (sem retreino: a camada lê as experiências na hora).
   - **Exportar/Importar** é um arquivo só, do mesmo modelo.
10. **Menu "Aprendizado"** no app:
    - tarefas por modelo, com experiências, recompensa recente, exploração e última atividade;
    - a curva por minuto;
    - as últimas decisões: situação, opções (modelo × final), escolhida, explorou, recompensa com as partes, estado;
    - zerar, exportar e importar.
    - Na **Conversa**, um modo "Escolher" para testar.
11. **Contrato:** capacidades `escolher` e `aprendizado`, e `versao_protocolo` 2. Clientes da 1 continuam iguais.

### 4.1 O que a tela mostra, e o que o motor não tem

**O motor não guarda pesos treinados.** O que a matriz mostra é o **valor aprendido**: a mesma conta da decisão (item 4),
feita agora, em situações que já aconteceram. Positivo e negativo vêm das recompensas.

- **Matriz** (`aprendizado/analise.rs`): situações com 90% ou mais de semelhança viram uma linha, representada pela mais
  recente (até 200). Célula sem experiência parecida é "sem dados", não zero. Clicar abre as experiências que formaram o
  valor, quanto cada uma puxou e a evolução — refeita das experiências, com as semelhanças e o σ de hoje.
- **O porquê de cada decisão** (valores, até 12 parecidas, valor da escolhida antes e depois do resultado) passou a ser
  gravado em `decisoes.jsonl` em 21/12/2026. Os campos são opcionais: o formato continua na versão 1, os arquivos antigos
  abrem iguais, e nas decisões antigas a tela diz "não registrado".
- **Pontos de restauração** (`pontos.rs`), em `dados\aprendizado\_pontos\`: os da pessoa (até 50) e os automáticos (10 mais
  novos), criados antes de zerar, importar, reprocessar, do primeiro ajuste e de voltar.
- **Ajustes manuais** (`ajustes.rs`), em `ajustes.json`, à parte das experiências: somar (à nota final), travar, forçar,
  proibir e limitar a exploração. Sem ajuste, a decisão é idêntica à de antes, bit a bit, sorteio incluído
  (`sem_ajuste_decide_identico`). Proibir é recusado quando alguma lista de opções já vista ficaria vazia; se o cliente
  mandar uma lista nova só com proibidas, a proibição não vale naquela decisão, e ela registra isso. Zerar mantém os
  ajustes. Eles vão no arquivo exportado (dentro do `meta.json`; motores anteriores os ignoram).
- **Sugestões** (`sugestoes.rs`), por conta simples, sem modelo de linguagem: retorno negativo constante (20 vezes ou
  mais, média ≤ −σ/2, 80% das últimas 20 negativas) → somar −2; pouco experimentada (oferecida 50 vezes, escolhida até 4)
  → somar +1,5; exploração alta (30% ou mais das últimas 100, rendendo σ/2 a menos) → limitar a 10%. Aceitar cria um
  ajuste; recusada só volta com 20 experiências novas.
- **O que ficou de fora do painel do Studio:** *Impactos* e *Bom senso* (as recompensas e os pesos iniciais são do
  modbridge; o motor só recebe o total e as partes).

## 5. Como se prova

- **Fidelidade:** as probabilidades do modelo batem com as do transformers oficial no mesmo prompt.
- **Coerência:** a 1ª opção é a que a geração por esquema escolhe.
- **Tempos:** E4B e E2B, na placa e na CPU, com a sessão aproveitada e com a lista de ações mudando.
- **"Aqui, água cura":** uma regra que o modelo não conhece. A escolha vira em N rodadas só na situação certa,
  continua depois de fechar e reabrir, e não contamina uma situação diferente.
- **Resultado:** parcial, final e não executada; Reprocessar; exportar/importar; zerar.
- **Fura-fila:** uma resposta longa interrompida por Escolher sai **idêntica** à não interrompida (temperatura 0),
  e o Escolher espera no máximo ~1 token.
- **Portable** atualizado e validação de ponta a ponta com o menu novo.

## 6. Para o modbridge, ao terminar

O `.proto` final (`protocolo/proto/motorllm.proto`) é o contrato. A cópia exata vai para
`modbridge\proto\motorllm\v1\motorllm.proto` (quem copia é o modbridge; o motor não edita aquele repositório).
