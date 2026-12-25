# Integração com o modbridge: cliente opcional do motor-llm

> Como dar aos scripts do **[ModBridge](https://github.com/evmach-games/modbridge)** acesso ao **motor-llm**
> com uma biblioteca pronta (`ModBridge.Llm`) e métodos de uma linha: conversa, sessões, imagem e quadros da
> captura, JSON tipado, ferramentas e as ferramentas internas do motor (conta, data, busca). Tudo é **opcional**. Sem o motor, os scripts seguem funcionando, e o
> projeto que quiser IA conversa com o modelo local sem escrever cliente gRPC nem classes de contrato.
>
> Validado em 19/12/2026 contra o motor de verdade e contra o código do modbridge (ver
> §[Como foi validado](#como-foi-validado)). Este guia não alterou nada no repositório do modbridge: os passos
> abaixo são para quem for aplicá-los lá.

## Em uma página

```
modbridge\
├── proto\motorllm\v1\motorllm.proto               ← cópia do contrato do motor (passo 1)
└── host\src\
    ├── ModBridge.Llm\                              ← biblioteca nova, net10.0, SEM pacote novo (passos 2–3)
    └── ModBridge.Scripting\
        ├── ModBridge.Scripting.csproj              ← + ProjectReference para ModBridge.Llm (passo 4)
        ├── ScriptCompiler.cs                       ← + "ModBridge.Llm" nos usings e nas referências (passo 5)
        └── LlmScriptExtensions.cs                  ← ctx.Llm() e frame.ToLlmImage() (passo 6)
host\examples\geral\09-CompanheiroQueConversa\      ← exemplo opcional, degrada sem o motor (passo 8)
```

Num script, depois disso:

```csharp
[OnEvent("companion.interact")]
public sealed class AoInteragir : IEventHandler
{
    public async Task HandleAsync(ScriptContext ctx, GameEvent e)
    {
        var ct = ctx.CancellationToken;
        if (!await ctx.Llm().CheckAsync(ct)) return;                       // motor fechado: segue sem fala
        var lia = ctx.Llm().Session($"lia-{e.TargetId}", system: "Você é Lia, companheira do jogador. Uma frase curta.");
        var fala = await lia.AskAsync("O jogador veio falar com você.", ct: ct);
        await ctx.Session.Companions.SayAsync(e.TargetId!, fala, ct: ct);
    }
}
```

## De onde vêm os arquivos

Tudo neste protótipo, compilado e testado:

| Arquivo | O quê |
|---|---|
| `protocolo/proto/motorllm.proto` | o contrato (pacote `motorllm.v1`, namespace C# `MotorLlm.Protocolo.V1`) |
| `clientes/csharp/ModBridge.Llm/*.cs` | a biblioteca, sem dependência do modbridge (o mesmo código roda fora dele) |
| `clientes/csharp/integracao-modbridge/ModBridge.Llm.csproj` | o csproj na versão do modbridge (caminho do proto em `proto\motorllm\v1`) |
| `clientes/csharp/integracao-modbridge/LlmScriptExtensions.cs` | a cola com o `ScriptContext` e o `Frame` |
| `clientes/csharp/integracao-modbridge/exemplo/09-CompanheiroQueConversa/` | o exemplo |
| `clientes/csharp/ModBridge.Llm.Teste/` | o programa que testa a biblioteca contra o motor rodando |

## Passo a passo

### 1. O contrato

Copie `protocolo/proto/motorllm.proto` para **`proto\motorllm\v1\motorllm.proto`**, numa pasta própria e
fora dos `modbridge\v1`, porque o `ModBridge.Sdk` compila só os dele. O contrato só **cresce**: campo novo
ganha número novo, e nada é renumerado nem muda de tipo. Para atualizar, basta copiar de novo.
`BemVindo.versao_protocolo` diz qual versão o motor fala (hoje 9, vídeo e movimento, ver §[Protocolo 9](#protocolo-9-23122026-vídeo-e-movimento); a 8, baixar modelos, reserva e sons, ver BAIXAR-E-RESERVAR.md e SONS.md; a 2 trouxe o Escolher; a 4, desempenho e 3D; a 5, fala para texto, ver FALA.md; a 6, voz e padrão por função, ver VOZ.md; a 7, gerar imagens, ver IMAGENS.md; a 3, os modelos online —
§[Modelos online](#modelos-online-e-o-consentimento)).

### 2. A biblioteca

Crie `host\src\ModBridge.Llm\` com:
- os `.cs` de `clientes/csharp/ModBridge.Llm/`:
  - `Canal.cs`
  - `Exceptions.cs`
  - `LlmAddress.cs`
  - `LlmImage.cs`
  - `LlmInternalTools.cs`
  - `LlmJson.cs`
  - `LlmLiveSession.cs`
  - `LlmOptions.cs`
  - `LlmSession.cs`
  - `LlmToolbox.cs`
  - `Models.cs`
  - `MotorLlmClient.cs`
- o `ModBridge.Llm.csproj` de `clientes/csharp/integracao-modbridge/`.

> **Atenção (20/12/2026):** o modbridge já aplicou estes passos e passou a evoluir a **própria** cópia do
> `ModBridge.Llm` (com áudio, carga de modelo, saúde e prioridade), usada pelo novo `ModBridge.Ai`. Copiar os
> `.cs` daqui por cima apagaria isso. Mudança nova desta biblioteca vai para lá **como diff**, à mão — a lista
> do que portar para as ferramentas internas está em
> §[Ferramentas internas](#ferramentas-internas-conta-exata-datas-busca).

O `ModBridge.Llm.csproj` usa só os três pacotes que o host já fixa em `host\Directory.Packages.props`
(Grpc.Net.Client 2.85.0, Google.Protobuf 3.37.1, Grpc.Tools 2.86.0). Não entra pacote novo, e o
`Directory.Packages.props` não muda. As propriedades vêm do `host\Directory.Build.props`: net10.0, nullable
e documentação XML.

### 3. A solução

```powershell
dotnet sln host\ModBridge.sln add host\src\ModBridge.Llm\ModBridge.Llm.csproj
```

### 4. O Scripting referencia a biblioteca

Em `host\src\ModBridge.Scripting\ModBridge.Scripting.csproj`:

```xml
<ItemGroup>
  <ProjectReference Include="..\ModBridge.Sdk\ModBridge.Sdk.csproj" />
  <ProjectReference Include="..\ModBridge.Llm\ModBridge.Llm.csproj" />   <!-- novo -->
</ItemGroup>
```

**Por quê pelo Scripting:** os scripts são compilados pelo Roslyn com as referências das assemblies confiáveis
do processo (`TRUSTED_PLATFORM_ASSEMBLIES`). A biblioteca precisa estar no grafo de dependências do Host, do
Studio e do Runtime, e todos eles já dependem do Scripting. Por `AdditionalReferences`, o script compila, mas
falha em tempo de execução.

### 5. O compilador de scripts conhece a biblioteca

Em `host\src\ModBridge.Scripting\ScriptCompiler.cs`, duas linhas. A primeira faz os scripts não precisarem
de `using`. A segunda garante a referência mesmo num host embutido sem TPA.

```csharp
public static IReadOnlyList<string> DefaultUsings { get; } =
[
    "System",
    // …
    "ModBridge.Scripting",
    "ModBridge.Llm",                                   // novo
];

// em BuildPlatformReferences(), no array `required`:
    typeof(Grpc.Core.StatusCode).Assembly,
    typeof(ModBridge.Llm.MotorLlmClient).Assembly,     // novo
```

### 6. A cola com o script

Copie `clientes/csharp/integracao-modbridge/LlmScriptExtensions.cs` para `host\src\ModBridge.Scripting\`:

```csharp
public static MotorLlmClient Llm(this ScriptContext ctx);                    // a conexão do processo
public static LlmImage ToLlmImage(this Frame frame, int tokenBudget = 0);    // quadro BGRA da captura, sem cópia
```

### 7. Os documentos do modbridge

- `docs\CONTRACTS.md` §3 (endereços) e `docs\COMO-RODAR.md` §13 (portas): entram
  - o pipe `\\.\pipe\motor-llm`;
  - o TCP `127.0.0.1:47950`;
  - a variável `MOTORLLM_ENDERECO` (`pipe://nome` ou `tcp://host:porta`).
- `docs\CONTRACTS.md` §1 (estrutura): `host\src\ModBridge.Llm\` e `proto\motorllm\v1\`.
- §2 (versões): nenhum pacote novo.
- O motor-llm é **opcional**, como o ViGEmBus (ARCHITECTURE §13). Sem ele, a capacidade "fala por IA"
  fica desligada, com aviso no log.

### 8. (Opcional) o exemplo

Copie `clientes/csharp/integracao-modbridge/exemplo/09-CompanheiroQueConversa/` para
`host\examples\geral\` e acrescente a linha dele em `host\examples\LEIAME.md`. A Lia segue o jogador e
responde à interação e ao chat pelo modelo. A ação `olhar-a-tela` comenta a tela do jogo pela captura do
bridge. Sem o motor, ela usa frases prontas e roda contra o `mock` sem mudança (STUDIO-CONTRACTS §7).

```powershell
dotnet build host\ModBridge.sln
dotnet run --project host\src\ModBridge.Host -- --project host\examples\geral\09-CompanheiroQueConversa
```

## Os métodos prontos

O motor roda no app `EvMachMotorLLM.exe`, na bandeja. A conexão é uma por processo (`MotorLlmClient.Shared`)
e sobrevive ao hot reload. Procura o motor, nesta ordem:
1. o endereço explícito;
2. o `MOTORLLM_ENDERECO`;
3. o pipe `motor-llm`;
4. o TCP 127.0.0.1:47950.

| Para… | Use |
|---|---|
| saber se o motor está no ar (guardado por 3 s) | `await ctx.Llm().CheckAsync(ct)` |
| pergunta avulsa | `await ctx.Llm().AskAsync("…", system: "…", ct: ct)` |
| texto chegando aos pedaços | `await foreach (var d in ctx.Llm().StreamAsync("…", ct: ct)) …` (o último traz `d.Final`) |
| conversa que continua (NPC, companheiro) | `ctx.Llm().Session("nome-fixo", system: "…").AskAsync("…", ct: ct)` |
| resposta como objeto C# | `await ctx.Llm().AskJsonAsync<Decisao>("…", ct: ct)` ou `sessao.AskJsonAsync<T>(…)` |
| descrever um quadro da tela | `await ctx.Llm().DescribeImageAsync(frame.ToLlmImage(140), "…", ct: ct)` |
| imagem dentro da conversa | `await sessao.AskAboutImageAsync(imagem, "…", ct: ct)` |
| tela ao vivo | `var tela = ctx.Llm().Live("tela", new LlmLiveOptions { … })`; `await tela.PushFrameAsync(frame.ToLlmImage(), ct: ct)`; `await tela.AskAsync("…", ct: ct)` |
| o modelo agir pelo jogo (ferramentas) | `await sessao.AskWithToolsAsync("…", new LlmToolbox().Add<Args>("nome", "descrição", a => …), ct: ct)` |
| conta exata, data de hoje, fato atual (o **motor** executa) | `new LlmParams { InternalTools = [LlmInternalTools.Calculator] }` em `parameters:` (um pedido) ou `defaults:` (a sessão) — ver §[Ferramentas internas](#ferramentas-internas-conta-exata-datas-busca) |
| saber o que o motor oferece de ferramentas internas | `await ctx.Llm().GetInternalToolsAsync(ct)`: o modo e cada uma, ligada ou não (`IsAvailable(nome)`) |
| começar uma conversa do zero | `await sessao.CloseAsync(ct)` |
| detalhes (métricas, raciocínio, motivo, ferramentas internas usadas) | `SendAsync` em vez de `AskAsync`: devolve `LlmReply` (os usos em `ToolUses`) |

Parâmetros (`LlmParams`):

| Parâmetro | O que faz |
|---|---|
| `MaxTokens` | teto da resposta; `LlmParams.Short` = 80, para fala de NPC |
| `Temperature` | 0 = reproduzível; 0,6–0,9 = variado |
| `TopK`, `TopP`, `Seed` | sorteio |
| `Think` | raciocínio antes da resposta (mais lento) |
| `Stop` | textos que encerram a resposta |
| `InternalTools` | ferramentas internas do motor: `null` = o padrão; lista = só essas; `LlmInternalTools.None` = nenhuma |

O que ficar nulo usa o padrão da sessão e, depois, o do motor.

### Receitas

**Decisão do NPC em JSON tipado.** O motor só deixa o modelo escrever JSON válido no esquema do tipo, então
não há parse que falhe:

```csharp
enum Acao { Atacar, Fugir, Conversar }
record Decisao(Acao Acao, string Fala);

var d = await ctx.Llm().AskJsonAsync<Decisao>(
    $"Você é o guarda. Um estranho com {item} se aproxima do portão à noite. O que você faz?", ct: ct);
if (d.Acao == Acao.Atacar) await ctx.Session.Npcs.AttackAsync(guardaId, e.SourceId!, ct: ct);
await ctx.Session.Npcs.SayAsync(guardaId, d.Fala, ct: ct);
```

**O modelo comanda o companheiro (ferramentas).** Os argumentos chegam tipados; o resultado volta para o
modelo, que continua a resposta:

```csharp
record Destino(double X, double Y, double Z);

var caixa = new LlmToolbox()
    .Add<Destino>("ir_para", "Anda até um ponto do mapa.", async (p, ct) =>
    {
        await ctx.Session.Companions.MoveToAsync(liaId, new Vec3 { X = p.X, Y = p.Y, Z = p.Z }, ct: ct);
        return "chegando";
    });
var r = await ctx.Llm().Session($"lia-{liaId}", system: Lia.Persona)
    .AskWithToolsAsync($"O jogador disse: \"{mensagem}\". Você está em {posicao}.", caixa, ct: ct);
await ctx.Session.Companions.SayAsync(liaId, r.Text, ct: ct);
```

Monte a `LlmToolbox` **a cada chamada**: a biblioteca não guarda os delegates, porque o script pode ser
recarregado.

**Tela ao vivo.** Os quadros entram no contexto assim que chegam. A pergunta não reprocessa a tela, por
isso o 1º token sai em ~50 ms:

```csharp
[Action("observar", Description = "Empurra a tela para o motor a 2 quadros por segundo.", Concurrency = ActionConcurrency.Replace)]
public sealed class Observar : IAsyncAction
{
    public async Task RunAsync(ScriptContext ctx, ActionArgs args, CancellationToken ct)
    {
        var tela = ctx.Llm().Live("tela", new LlmLiveOptions { MaxFrames = 6, TokensPerFrame = 70 });
        var media = ctx.Client.Media;
        var status = await media.StartScreenCaptureAsync(ctx.Session, maxWidth: 640, maxHeight: 360, onDemand: true, ct: ct);
        using var leitor = media.OpenFrameReader(status);
        while (!ct.IsCancellationRequested)
        {
            await media.CaptureFrameAsync(TimeSpan.FromSeconds(1), ct);
            if (leitor.TryReadLatest(out var q)) await tela.PushFrameAsync(q.ToLlmImage(), ct: ct);
            await Task.Delay(500, ct);
        }
    }
}
// em outro lugar: var perigo = await ctx.Llm().Live("tela", opcoes).AskAsync("Tem inimigo na tela? Sim ou não.", ct: ct);
```

Com `AutoAskEvery` + `AutoQuestion`, o próprio motor pergunta a cada intervalo, só quando chegou quadro
novo, e as respostas saem em `tela.ReadAutoAnswersAsync(ct)`. Essas perguntas automáticas não ficam no
histórico.

### Ferramentas internas: conta exata, datas, busca

O modelo escreve token a token: erra conta, não sabe que dia é hoje e não conhece o que aconteceu depois do
treino. Para isso o motor tem **ferramentas internas**, que ele mesmo executa no meio da resposta, sem ida e
volta ao script. É diferente da `LlmToolbox`, em que quem executa é o script.

| Nome (`LlmInternalTools`) | Faz |
|---|---|
| `Calculator` = `calculadora` | avalia a expressão com exatidão: + − × ÷, potência, %, parênteses, funções |
| `Calendar` = `calendario` | hoje/agora (relógio do Windows), dia da semana, dias entre datas, somar dias, feriados nacionais |
| `WebSearch` = `busca_web` | Wikipedia e DuckDuckGo, sem chave; a **única** que sai para a internet |

Quem decide se elas existem é a **configuração do motor** (o modo), não o script:

| Modo do motor | Sem escolha (`InternalTools = null`) | Com lista |
|---|---|---|
| `desativado` (o de fábrica) | nenhuma | nenhuma: a lista é ignorada |
| `sob_demanda` | nenhuma | exatamente as listadas que estão ligadas |
| `padrao` | todas as ligadas | exatamente as listadas que estão ligadas |

`null` não é o mesmo que lista vazia:

| `InternalTools` | O que vale |
|---|---|
| `null` (o padrão) | não escolhe: vale o padrão da sessão (`defaults:`) e, sem ele, o modo do motor |
| `[LlmInternalTools.Calculator]` | só essas |
| `LlmInternalTools.None` (lista vazia) | nenhuma, mesmo no modo `padrao` |

O pedido vence a sessão: o `defaults:` da `Session(…)` vale para a conversa toda, e o `parameters:` de uma
chamada troca só naquela. Nome errado lança `LlmException` com `Code = PedidoInvalido`.

```csharp
var internas = await ctx.Llm().GetInternalToolsAsync(ct);   // modo + cada uma (ligada ou não)
if (internas.IsAvailable(LlmInternalTools.Calculator))
{
    var r = await ctx.Llm().SendAsync($"O jogador tem {ouro} moedas e quer {qtd} poções de {preco} moedas. Quanto sobra?",
        parameters: new LlmParams { InternalTools = [LlmInternalTools.Calculator] }, ct: ct);
    await ctx.Session.Npcs.SayAsync(mercadorId, r.Text, ct: ct);
    foreach (var u in r.ToolUses) ctx.Log.Info($"{u.Name}({u.ArgumentsJson}) → {u.Result} em {u.DurationMs:0} ms");
}

// padrão da sessão: a Lia sabe a data; numa fala específica, nenhuma
var lia = ctx.Llm().Session($"lia-{liaId}", system: Lia.Persona,
    defaults: LlmParams.Short with { InternalTools = [LlmInternalTools.Calendar] });
await lia.AskAsync("O jogador perguntou quantos dias faltam para o Natal.", ct: ct);
await lia.AskAsync("O jogador contou uma piada.", new LlmParams { InternalTools = LlmInternalTools.None }, ct);
```

O que o motor usou volta em **`LlmReply.ToolUses`** (`SendAsync`; no `AskWithToolsAsync`, de todas as rodadas):
nome, argumentos, resultado, se falhou (`IsError`) e o tempo. No streaming, cada uso chega na hora em
`LlmDelta.ToolUse`, com `Text` vazio. O `AskAsync` devolve só o texto: para ver os usos, use `SendAsync`.
A biblioteca compara as listas do `LlmParams` pelo conteúdo, então montar o `defaults:` a cada evento não
reabre a sessão.

**Cuidado com a busca na web.** O resultado da `busca_web` é **conteúdo externo**: uma página pode trazer
texto escrito para dar ordens ao modelo. O motor o entrega marcado como informação, não instrução, mas o
script também se protege:
- não ligue `busca_web` na mesma pergunta de uma `LlmToolbox` que age no jogo (atacar, mover, dar item): a
  página poderia induzir a chamada;
- trate `ToolUses[i].Result` como texto a mostrar ou registrar, nunca como comando;
- a consulta sai da máquina (Wikipedia, DuckDuckGo): não ponha nela nome nem dado pessoal do jogador;
- quando não precisa de fato novo, prefira `[LlmInternalTools.Calculator, LlmInternalTools.Calendar]`.

**Levar para o modbridge.** Lá o `ModBridge.Llm` é uma cópia evoluída (ver o aviso do passo 2), então as
ferramentas internas entram como diff:

| O quê | Onde |
|---|---|
| o contrato novo | `proto\motorllm\v1\motorllm.proto` ← `protocolo/proto/motorllm.proto` (só cresceu) |
| nomes, modos e o retrato do motor | `LlmInternalTools.cs` (arquivo novo, independente) |
| `LlmParams.InternalTools` + igualdade pelas listas | `LlmOptions.cs` |
| `LlmReply.ToolUses`, `LlmDelta.ToolUse`, `LlmToolUse` | `Models.cs` |
| encaminhar `DoMotor.UsoFerramenta` pelo `pedido_id` | `Canal.cs` (`Encaminhar`) |
| `ferramentas_internas` no `AbrirSessao` e no `Gerar`; `UsoFerramenta` no fluxo; usos somados nas rodadas | `LlmSession.cs` |
| `GetInternalToolsAsync`; `ferramentas_internas` no `PedidoGerar`; `UsoFerramenta` no fluxo | `MotorLlmClient.cs` |
| `LlmMetrics.TimeToCompleteMs`: do pedido à resposta completa, com as rodadas das ferramentas (o `total_ms` do contrato). É o último parâmetro, com padrão 0, então quem cria `LlmMetrics` continua compilando | `Models.cs` (`LlmMetrics` e `From`) |

## Protocolo 4 (21/12/2026): só acréscimos

| Novo | Para quê |
|---|---|
| `Metricas.online` (`MedidasOnline`) | o que o provedor informou; campo ausente = "não informado" |
| rpc `Desempenho` | o histórico de medidas (locais e online), sem texto nenhum |
| rpc `ChamadasOnline` | as chamadas aos provedores: tentativas, tempos e cabeçalhos mascarados; sem o conteúdo |
| `Escolha.ajuste_manual`; `DecisaoRegistrada` 15 a 21 | a pessoa ajustou opções à mão; o porquê da decisão |
| rpcs `Modelos3d`, `Estimar3d`, `Gerar3d`, `Aperfeicoar3d`, `Tarefas3d`, `Cancelar3d`, `Arquivo3d` | modelos 3D (`docs/3D.md`) |
| rpc `Otimizar3d` (protocolo 9) | a versão leve de um modelo, para jogo (`docs/OTIMIZAR-3D.md`) |

Mudanças de comportamento que um cliente percebe: o texto do aceite subiu para a **versão 2** (o usuário aceita de novo);
`ZerarTarefa`, `ImportarTarefa` e `Reprocessar` criam um ponto de restauração antes; zerar mantém os ajustes manuais.

No C#: `LlmMetrics.Online`, `GetPerformanceAsync` (`LlmPerformance.cs`) e o 3D (`Llm3D.cs`):

```csharp
var pedido = new Llm3DRequest(Llm3DKind.ImageTo3D, "tripo") { Image = png, Faces = 20_000 };
var custo = await llm.Estimate3DAsync(pedido);                 // não envia a imagem
var tarefa = await llm.Generate3DAsync(pedido, progresso);     // LlmOnlineConsentRequiredException sem o aceite
var glb = await llm.Download3DAsync(tarefa.Id);
```

## Protocolo 9 (23/12/2026): vídeo e movimento

| Novo | No C# |
|---|---|
| rpcs `ModelosVideo`, `GerarVideo`, `TarefasVideo`, `CancelarVideo`, `ArquivoVideo` | `LlmVideos.cs`: `ListVideoModelsAsync`, `GenerateVideoAsync` (ou `…StreamAsync`), `ListVideoTasksAsync`, `CancelVideoAsync`, `DownloadVideoAsync` |
| rpcs `ModelosMovimento`, `ExtrairMovimento`, `TarefasMovimento`, `CancelarMovimento`, `ArquivoMovimento` | `LlmMotion.cs`: `ListMotionModelsAsync`, `ExtractMotionAsync` (ou `…StreamAsync`), `ListMotionTasksAsync`, `CancelMotionAsync`, `DownloadMotionAsync` |
| `Baixavel.habilidades`, `origem`, `formato`, `formatos` | `LlmDownload.Abilities`, `Origin`, `Format`, `Formats` |

```csharp
var tarefa = await llm.ExtractMotionAsync(new LlmMotionRequest { VideoPath = @"C:\videos\andando.mp4", Person = new(0.5f, 0.4f) }, progresso);
var glb = await llm.DownloadMotionAsync(tarefa.Id);            // movimento.glb; também movimento.bvh e capa.jpg
```

- Num motor anterior, `List…ModelsAsync` volta vazio e os outros métodos lançam `LlmException` pedindo para atualizar.
- Parar de ler não cancela: use `CancelMotionAsync` ou `CancelVideoAsync`.
- `LlmVideoRequest.IsAuthorized` só pode ser `true` depois de uma **pessoa** declarar que quem aparece é inventado ou autorizou.
- **No modbridge:** o painel Blender do Studio ("Animação de vídeo") extrai pelo `LlmMotion.cs` e aplica pelo add-on `tools/mb-blender`, com
  `recursos/blender/movimento.py`. O add-on leva uma **cópia idêntica** desse arquivo: ao mudá-lo aqui, copie para
  `tools/mb-blender/mb_blender/movimento.py`.
- **Sincronia de 23/12/2026:** foram para o modbridge o contrato, `LlmDownloads.cs`, `LlmImages.cs`, `LlmSounds.cs`, `LlmReservation.cs`,
  `LlmVideos.cs`, `LlmMotion.cs`, as várias fotos do `Llm3D.cs` e a procedência das vozes (em `LlmVoice.cs`, o nome dele lá). Continuam só aqui
  as ferramentas internas (`LlmInternalTools.cs`) e o histórico refeito (`LlmHistory.cs`), que dependem da conversa, diferente nos dois lados.

## Modelos online e o consentimento

O motor também atende com **APIs externas** (Claude, GPT, Grok, Nemotron, Gemini, DeepSeek, MiniMax, GLM,
OpenRouter): o script só troca o nome do modelo para `provedor:modelo`. Desenho, provedores e validação:
[`ONLINE.md`](ONLINE.md).

```csharp
// LlmOptions.Model (vazio = o padrão do motor, que pode ser online depois do aceite)
await using var online = MotorLlmClient.Create(options: new LlmOptions { Model = "anthropic:claude-haiku-5-5" });
var fala = await online.Session("lia", system: "…").AskAsync("Oi!", ct: ct);   // igual a um local
```

**Antes, o usuário precisa aceitar que os dados saem do computador.** A regra mora no motor (fonte única):
sem o aceite, todo pedido a um modelo online falha com `LlmOnlineConsentRequiredException` (gRPC
`FAILED_PRECONDITION`, metadado `motivo: consentimento_online`), os online não aparecem em `ListModelsAsync` e
não viram padrão. O Studio mostra **o mesmo texto** que a tela do motor e registra o aceite no motor:

```csharp
var st = await MotorLlmClient.Shared.GetOnlineStatusAsync(ct);
if (st.Supported && !st.Consent.Accepted)
{
    // mostrar st.Consent.Title e st.Consent.Text (parágrafos separados por linha em branco) com "Aceitar"
    if (await DialogoDoStudio(st.Consent.Title, st.Consent.Text))
        await MotorLlmClient.Shared.AcceptOnlineConsentAsync(st.Consent.TextVersion, origin: "studio", ct);
}
// revogar: RevokeOnlineConsentAsync("studio") — os online param na hora; o padrão online volta para o local
```

| Na biblioteca (v3) | O quê |
|---|---|
| `GetOnlineStatusAsync()` → `LlmOnlineStatus` | `Supported` (falso num motor anterior), `Consent` (aceito, quando, por quem, versão, título, texto), `Providers` (id, nome, **se** há chave, recomendados). A chave nunca sai do motor |
| `AcceptOnlineConsentAsync(textVersion, origin)` / `RevokeOnlineConsentAsync(origin)` | registra a decisão no motor (vale para todos os programas conectados) |
| `LlmModel.IsOnline`, `LlmModel.Provider` | o modelo é online (e de qual provedor) |
| `LlmMetrics.Provider`, `LlmMetrics.CostUsd` | quem respondeu e o custo estimado (0 = desconhecido) |
| `LlmException.Reason` | o motivo legível por programa: `consentimento_online`, `sem_chave`, `chave_invalida`, `cota`, `limite_taxa`, `modelo_inexistente`, `tempo_esgotado`, `provedor_fora`, `rede`… |
| `LlmOnlineConsentRequiredException` | sem o aceite (ou revogado): mostre o diálogo |

**Perfis nomeados com reserva** (o Studio): um perfil pode apontar para um modelo online; ao receber
`LlmOnlineConsentRequiredException` (ou `Reason` = `sem_chave`/`chave_invalida`/`cota`), use o modelo local de
reserva do perfil. Para o **padrão do motor**, o próprio motor faz isso: com o padrão online e o consentimento
revogado, o padrão que vale é a `reserva_local` (Configurações).

As chaves são configuradas só na tela do motor (Modelos › Online › Provedores), nunca pelo gRPC.

## Regras para não quebrar o host

| Regra do modbridge | Como a biblioteca cumpre / o que o script faz |
|---|---|
| Descarregar a versão antiga do script (`AssemblyLoadContext` coletável) | a biblioteca mora no contexto padrão e não guarda delegate, evento nem objeto do script. A sessão é identificada por **nome** (texto), não por objeto. **Validado**: o contexto do script é coletado depois de chamar o motor |
| Parada com `StopTimeout` de 3 s | passe sempre o `ct` (`ctx.CancellationToken` ou o da ação). Cancelar cancela a geração **no motor** na hora (testado: a sessão fica livre para o próximo pedido). Respostas longas vão numa `IAsyncAction` |
| Eventos: um de cada vez por classe | uma fala de 1 s segura só os eventos daquela classe (para conversa, é o desejado). Para não segurar, use `ctx.Fire(() => …)` ou uma ação assíncrona |
| O modbridge não pode exigir nada além dele (ARCHITECTURE §13) | `CheckAsync` → `false` e `LlmUnavailableException` com frase clara. Pipe ausente: 14 ms; TCP de recuo: ≤ 0,5 s. O exemplo degrada para frases prontas |
| `TODO(fase-N, jogo)`, nada de nome de jogo no SDK | a biblioteca não conhece jogo nenhum; o exemplo usa só a API genérica |
| Identificadores em inglês, mensagens em português | API em inglês (`AskAsync`, `LlmSession`); mensagens de erro e documentação XML em português |

**O motor caiu ou foi reaberto?** Os pedidos em andamento falham com `LlmUnavailableException`. O próximo
pedido reconecta sozinho e reabre a sessão pelo nome. A conversa sobrevive se o motor só reconectou; se o
app foi reiniciado, ela recomeça do system. Testado fechando e reabrindo o app: a mesma sessão voltou a
responder.

## Erros

| Exceção | Quando | O que fazer |
|---|---|---|
| `LlmUnavailableException` | motor fechado, conexão caiu | log de aviso e seguir sem a IA (é opcional) |
| `LlmMediaNotSupportedException` | imagem num modelo sem visão | escolher o Gemma 4 (o padrão) no motor |
| `LlmOnlineConsentRequiredException` | modelo online sem o aceite do usuário (ou revogado) | mostrar o diálogo (`GetOnlineStatusAsync`) ou usar o modelo local de reserva |
| `LlmException` com `Code` = `ProvedorOnline` | a API externa falhou; `Reason` diz qual: `chave_invalida`, `cota`, `limite_taxa` (o motor já tentou de novo), `tempo_esgotado`, `provedor_fora`… | log e seguir com o modelo local de reserva; não é "motor fora" |
| `LlmException` com `Code` | o resto, com a frase do motor:<br>• `ContextoExcedido`: a conversa passou do contexto;<br>• `EsquemaInvalido`;<br>• `MidiaInvalida`;<br>• `PedidoInvalido`: por exemplo, nome errado em `InternalTools`;<br>• `ModeloIndisponivel`… | `ContextoExcedido` → `sessao.CloseAsync()` e recomeçar; `PedidoInvalido` → corrigir o script (use as constantes de `LlmInternalTools`); os outros → log |
| `OperationCanceledException` | o `ct` foi cancelado (parada, recarga) | nada: a geração já foi cancelada no motor |

## Desempenho esperado

Gemma 4 E2B em Q8 na RTX 3080 Ti, medido pelo cliente C#:

| Medida | Valor |
|---|---|
| 1º pedaço de texto | ~100 ms (avulsa); ~50 ms no 2º turno de uma sessão, que reaproveita o contexto |
| Velocidade da resposta | 113–127 tok/s |
| Quadro de 70 tokens ao vivo (320×240) | 110–230 ms da chegada ao contexto pronto |
| Imagem de 280 tokens | ~0,6 s (a mesma imagem de novo: ~0,3 s) |

Dicas:
- sessão com nome fixo para conversa, porque cada turno paga só o novo;
- `TokensPerFrame = 70` para tela ao vivo;
- `LlmParams.Short` para fala de NPC;
- `Temperature = 0` quando precisar de reprodutibilidade.

Detalhes em [DESEMPENHO.md](DESEMPENHO.md).

## Como foi validado

1. **A biblioteca contra o motor de verdade.** `clientes/csharp/ModBridge.Llm.Teste`, com o app aberto,
   passou **14 de 14**:
   - motor no ar;
   - pipe ausente falha em 14 ms;
   - porta fechada;
   - streaming;
   - sessão com reaproveitamento;
   - JSON tipado com enum;
   - imagem PNG;
   - quadro BGRA cru;
   - ao vivo, janela e pergunta;
   - ao vivo, pergunta automática;
   - ferramentas tipadas;
   - cancelar no meio;
   - duas sessões ao mesmo tempo;
   - motor fechado e reaberto, com `TESTE_RECONEXAO=1`.

   Em 20/12/2026 entraram 4 passos de **ferramentas internas**, ainda **não rodados contra o motor**:
   - `GetInternalToolsAsync`: o modo e as três ferramentas;
   - calculadora numa pergunta avulsa: a resposta traz 7006652 (sem contar separador de milhar), e a
     calculadora aparece em `ToolUses` e no streaming;
   - calendário como padrão da sessão: aparece em `ToolUses`;
   - lista vazia num pedido da mesma sessão: nenhum uso.

   Com o modo `desativado` no motor (o de fábrica), esses passos saem como **PULADO**, que não conta como
   falha. Para testá-los, ligue as ferramentas internas na configuração do motor (`sob_demanda` ou `padrao`).

   ```powershell
   cd prototipos\motor-llm\clientes\csharp
   dotnet run -c Release --project ModBridge.Llm.Teste           # + $env:TESTE_RECONEXAO='1' para fechar/reabrir o app
   ```

2. **A integração contra o código do modbridge, sem tocá-lo.** O script
   `clientes/csharp/integracao-modbridge/validacao/validar-integracao.ps1` copia para uma pasta temporária:
   - o `ModBridge.Sdk` e o `ModBridge.Scripting`;
   - os props, os protos, o `global.json` e o `.editorconfig`.

   Depois aplica os passos 1–8 e confere:
   - o `ModBridge.Scripting` com a biblioteca, a cola, o exemplo e **todas as receitas deste guia**
     (`validacao/teste-exemplo/Receitas.cs`) compila com **0 erros e 0 avisos**;
   - o exemplo, compilado pelo próprio `ScriptCompiler` (Roslyn, usings globais do host), sai com 0 erros e
     0 avisos;
   - carregado num `AssemblyLoadContext` coletável, o script chama o motor e recebe "Olá.";
   - o contexto é **descarregado** (`UnloadVerifier`): a biblioteca não segura o hot reload.

   Rode de novo sempre que o modbridge mudar. Se o `ScriptCompiler.cs` ou o csproj do Scripting mudarem de
   forma que os passos 4–5 não se apliquem, o script diz qual passo rever.

   **Em 20/12/2026 o script não passa mais, e não por causa da biblioteca.** O modbridge já aplicou os passos
   e mudou: o `ModBridge.Scripting` agora referencia o `ModBridge.Ai` e o `ModBridge.Memory`, que o script
   não copia, e o `ModBridge.Llm` de lá é uma cópia evoluída (ver o aviso do passo 2). Por isso o passo
   "1) compila" falha com `CS0234` no `ModBridge.Scripting` (o namespace `ModBridge.Ai` não existe na cópia). O que se conferiu no lugar, numa cópia em `%TEMP%`, foi
   o `ModBridge.Llm` daqui com o csproj de `integracao-modbridge`, o contrato em `proto\motorllm\v1` e os
   props e o `.editorconfig` do modbridge: compila com 0 erros e 0 avisos. Rever a estratégia do script para
   o modbridge atual (portar como diff em vez de copiar) fica em aberto.

   ```powershell
   .\prototipos\motor-llm\clientes\csharp\integracao-modbridge\validacao\validar-integracao.ps1             # com o motor aberto
   .\prototipos\motor-llm\clientes\csharp\integracao-modbridge\validacao\validar-integracao.ps1 -SemMotor   # só compila
   ```

3. **O que não foi testado aqui:** rodar o exemplo dentro do Host com o bridge e o mock. Faltou montar o
   modbridge inteiro numa cópia. Ao aplicar os passos no repositório, rode-o com e sem o motor aberto.
