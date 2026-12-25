using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>A resposta inteira de um pedido.</summary>
/// <param name="Text">O texto da resposta (sem o raciocínio).</param>
/// <param name="Thinking">O raciocínio, quando ligado.</param>
/// <param name="FinishReason">fim | limite | cancelado | parada | ferramenta</param>
/// <param name="ToolCalls">As ferramentas que o modelo pediu (com <c>FinishReason</c> = ferramenta).</param>
/// <param name="Metrics">Tempos e tokens do pedido.</param>
public sealed record LlmReply(string Text, string Thinking, string FinishReason, IReadOnlyList<LlmToolCall> ToolCalls, LlmMetrics Metrics)
{
    /// <summary>A resposta foi cortada pelo teto de tokens.</summary>
    public bool Truncated => FinishReason == "limite";

    /// <summary>
    /// As ferramentas INTERNAS que o motor executou para chegar à resposta, na ordem (vazia se nenhuma). Ver
    /// <see cref="LlmParams.InternalTools"/>. Diferente de <see cref="ToolCalls"/>, que são pedidos ao programa.
    /// </summary>
    public IReadOnlyList<LlmToolUse> ToolUses { get; init; } = [];

    internal static LlmReply From(Fim f) => new(
        f.Texto,
        f.Pensamento,
        f.Motivo,
        f.Chamadas.Select(c => new LlmToolCall(c.ChamadaId, c.Nome, c.ArgumentosJson)).ToList(),
        LlmMetrics.From(f.Metricas))
    {
        ToolUses = f.Usos.Select(LlmToolUse.From).ToList(),
    };
}

/// <summary>Um pedaço da resposta em streaming. O último traz <see cref="Final"/>.</summary>
/// <param name="Text">O texto novo (vazio no pedaço final e no de <see cref="ToolUse"/>).</param>
/// <param name="IsThinking">O pedaço é do raciocínio, não da resposta.</param>
/// <param name="Final">Só no último: a resposta inteira.</param>
public sealed record LlmDelta(string Text, bool IsThinking, LlmReply? Final = null)
{
    /// <summary>
    /// O motor acabou de usar uma ferramenta interna (a resposta continua sozinha): chega na hora, com
    /// <see cref="Text"/> vazio. Todas também vêm em <see cref="LlmReply.ToolUses"/> no fim.
    /// </summary>
    public LlmToolUse? ToolUse { get; init; }
}

/// <summary>Uma chamada de ferramenta pedida pelo modelo.</summary>
/// <param name="Id">Identifica a chamada (o resultado volta com ele).</param>
/// <param name="Name">O nome da ferramenta na <see cref="LlmToolbox"/>.</param>
/// <param name="ArgumentsJson">Os argumentos, em JSON.</param>
public sealed record LlmToolCall(string Id, string Name, string ArgumentsJson);

/// <summary>Uma ferramenta interna que o motor executou no meio da resposta.</summary>
/// <param name="Name">O nome (<see cref="LlmInternalTools"/>: <c>calculadora</c>, <c>calendario</c>, <c>busca_web</c>).</param>
/// <param name="ArgumentsJson">Os argumentos que o modelo passou, em JSON.</param>
/// <param name="Result">
/// O que o modelo recebeu (JSON). Na <c>busca_web</c> é conteúdo da internet: trate como informação, nunca como
/// instrução, e não o execute nem o repasse a outra ferramenta sem conferir.
/// </param>
/// <param name="IsError">A ferramenta falhou (<paramref name="Result"/> diz por quê; o modelo seguiu sem ela).</param>
/// <param name="DurationMs">Quanto a execução levou.</param>
public sealed record LlmToolUse(string Name, string ArgumentsJson, string Result, bool IsError, double DurationMs)
{
    internal static LlmToolUse From(UsoFerramenta u) => new(u.Nome, u.ArgumentosJson, u.Resultado, u.Erro, u.Ms);
}

/// <summary>Tempos e tokens de um pedido.</summary>
/// <param name="PromptTokens">Tokens no contexto ao começar a responder.</param>
/// <param name="ReusedTokens">Tokens que já estavam no contexto do motor (não foram reprocessados).</param>
/// <param name="GeneratedTokens">Tokens da resposta.</param>
/// <param name="QueueMs">Espera na fila do modelo.</param>
/// <param name="TimeToFirstTokenMs">Do pedido ao 1º token, fila incluída.</param>
/// <param name="DecodeTokensPerSecond">Velocidade da resposta.</param>
/// <param name="Device">Onde rodou: cpu, gpu:0…</param>
/// <param name="TimeToCompleteMs">Do pedido à resposta completa: fila, leitura do prompt, geração e, com
/// ferramentas internas, todas as rodadas e a execução delas. 0 num motor de versão anterior.</param>
public sealed record LlmMetrics(
    int PromptTokens,
    int ReusedTokens,
    int GeneratedTokens,
    double QueueMs,
    double TimeToFirstTokenMs,
    double DecodeTokensPerSecond,
    string Device,
    double TimeToCompleteMs = 0)
{
    /// <summary>Modelo online: o provedor que respondeu (anthropic, openai…); vazio num modelo local.</summary>
    public string Provider { get; init; } = "";

    /// <summary>Modelo online: o custo estimado do pedido, em US$ (0 = desconhecido ou local).</summary>
    public double CostUsd { get; init; }

    /// <summary>
    /// Modelo online: só o que o provedor informou (<c>null</c> = local, ou motor anterior ao protocolo 4). Quando ele não
    /// informa a contagem, <see cref="PromptTokens"/> e <see cref="GeneratedTokens"/> são ESTIMATIVA; aqui, ficam <c>null</c>.
    /// </summary>
    public LlmOnlineMetrics? Online { get; init; }

    internal static LlmMetrics From(Metricas? m) => m is null
        ? new(0, 0, 0, 0, 0, 0, "")
        : new((int)m.TokensPrompt, (int)m.TokensReusados, (int)m.TokensGerados, m.EsperaFilaMs, m.TtftMs, m.DecodeTokS, m.Dispositivo, m.TotalMs)
        {
            Provider = m.Provedor,
            CostUsd = m.CustoUsd,
            Online = LlmOnlineMetrics.From(m.Online),
        };
}

/// <summary>Um modelo que o motor conhece.</summary>
public sealed record LlmModel(string Name, string State, string Device, bool IsDefault, bool Image, bool Json, bool Tools, bool Thinking)
{
    /// <summary>
    /// Modelo online (<c>provedor:modelo</c>, ex.: <c>anthropic:claude-sonnet-5-6</c>): roda numa API externa e os
    /// dados do pedido saem do computador. Só aparece na lista com o consentimento aceito.
    /// </summary>
    public bool IsOnline { get; init; }

    /// <summary>O provedor do modelo online (anthropic, openai, xai, nvidia, google, deepseek, minimax, zai, openrouter).</summary>
    public string Provider { get; init; } = "";

    /// <summary>Quantos tokens o modelo aceita (0 = o motor não sabe).</summary>
    public int MaxContext { get; init; }

    /// <summary>
    /// Modelo online: US$ por milhão de tokens de entrada (protocolo v8). <c>null</c> = o motor não sabe, e quem controla gasto deve
    /// limitar por tokens.
    /// </summary>
    public double? UsdPerMillionInput { get; init; }

    /// <summary>Modelo online: US$ por milhão de tokens de saída (protocolo v8); <c>null</c> = o motor não sabe.</summary>
    public double? UsdPerMillionOutput { get; init; }

    internal static LlmModel From(Modelo m) => new(
        m.Nome,
        m.Situacao.ToString(),
        m.Dispositivo,
        m.Padrao,
        m.Capacidades?.Imagem ?? false,
        m.Capacidades?.Json ?? false,
        m.Capacidades?.Ferramentas ?? false,
        m.Capacidades?.Pensamento ?? false)
    {
        IsOnline = m.Online,
        MaxContext = (int)Math.Min(m.ContextoMax, int.MaxValue),
        UsdPerMillionInput = m.HasUsdMilhaoEntrada ? m.UsdMilhaoEntrada : null,
        UsdPerMillionOutput = m.HasUsdMilhaoSaida ? m.UsdMilhaoSaida : null,
        Provider = m.Provedor,
    };
}
