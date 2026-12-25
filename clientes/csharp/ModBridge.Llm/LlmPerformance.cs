using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// O que o provedor INFORMOU de um pedido online (protocolo 4). <c>null</c> = não informado: nunca zero no lugar de
/// desconhecido, e nada aqui é estimado — menos o custo quando <see cref="CostSource"/> é <c>estimado</c>.
/// </summary>
/// <param name="InputTokens">Tokens de entrada (com os do cache).</param>
/// <param name="OutputTokens">Tokens de saída (com os de raciocínio).</param>
/// <param name="CachedTokens">Lidos do cache de prompt do provedor.</param>
/// <param name="ReasoningTokens">De raciocínio.</param>
/// <param name="TimeToFirstTokenMs">Do envio ao 1º token, sem a fila do motor.</param>
/// <param name="TotalMs">Do envio ao fim da resposta.</param>
/// <param name="TokensPerSecond">Saída ÷ tempo do 1º token ao fim.</param>
/// <param name="CostUsd">O custo em dólares.</param>
/// <param name="CostSource"><c>informado</c>, <c>estimado</c> ou vazio.</param>
/// <param name="Retries">Novas tentativas além da primeira.</param>
/// <param name="HttpStatus">O código da última tentativa.</param>
/// <param name="RequestedModel">O modelo pedido.</param>
/// <param name="RespondedModel">O modelo que respondeu.</param>
/// <param name="ProviderRequestId">O id do pedido no provedor.</param>
/// <param name="Limits">Os limites restantes, como vieram nos cabeçalhos.</param>
public sealed record LlmOnlineMetrics(
    int? InputTokens,
    int? OutputTokens,
    int? CachedTokens,
    int? ReasoningTokens,
    double? TimeToFirstTokenMs,
    double TotalMs,
    double? TokensPerSecond,
    double? CostUsd,
    string CostSource,
    int Retries,
    int? HttpStatus,
    string RequestedModel,
    string? RespondedModel,
    string? ProviderRequestId,
    IReadOnlyDictionary<string, string> Limits)
{
    internal static LlmOnlineMetrics? From(MedidasOnline? m) => m is null
        ? null
        : new(
            m.HasTokensEntrada ? (int)m.TokensEntrada : null,
            m.HasTokensSaida ? (int)m.TokensSaida : null,
            m.HasTokensCache ? (int)m.TokensCache : null,
            m.HasTokensRaciocinio ? (int)m.TokensRaciocinio : null,
            m.HasTtftMs ? m.TtftMs : null,
            m.TotalMs,
            m.HasTokensPorSegundo ? m.TokensPorSegundo : null,
            m.HasCustoUsd ? m.CustoUsd : null,
            m.CustoOrigem,
            (int)m.Repeticoes,
            m.HasStatusHttp ? (int)m.StatusHttp : null,
            m.ModeloPedido,
            m.HasModeloRespondeu ? m.ModeloRespondeu : null,
            m.HasIdNoProvedor ? m.IdNoProvedor : null,
            m.Limites.GroupBy(l => l.Nome, StringComparer.OrdinalIgnoreCase).ToDictionary(g => g.Key, g => g.Last().Valor, StringComparer.OrdinalIgnoreCase));
}

/// <summary>Um pedido no histórico de desempenho do motor (de qualquer programa, local ou online).</summary>
/// <param name="StartedAt">Quando foi pedido.</param>
/// <param name="RequestId">O id do pedido.</param>
/// <param name="Origin">Quem pediu: <c>painel</c>, <c>grpc:&lt;cliente&gt;</c>…</param>
/// <param name="Model">O modelo.</param>
/// <param name="Device">Onde rodou: cpu, gpu:0, online (vazio = recusado antes de rodar).</param>
/// <param name="Result"><c>ok</c>, <c>erro</c>, <c>cancelada</c>, <c>tempo_esgotado</c>, <c>limite_provedor</c> ou <c>sem_aceite</c>.</param>
/// <param name="Reason">O motivo do erro (vazio = deu certo).</param>
/// <param name="Metrics">Os números (<c>null</c> = falhou antes de medir).</param>
public sealed record LlmPerformanceEntry(DateTimeOffset StartedAt, string RequestId, string Origin, string Model, string Device, string Result, string Reason, LlmMetrics? Metrics);

public sealed partial class MotorLlmClient
{
    /// <summary>
    /// O histórico de desempenho, do mais novo para o mais antigo: só números e nomes, nunca o texto dos pedidos.
    /// Vazio num motor anterior ao protocolo 4.
    /// </summary>
    /// <param name="since">Só a partir deste instante.</param>
    /// <param name="max">Quantos (0 = 1000).</param>
    /// <param name="ct">Cancela a consulta.</param>
    public async Task<IReadOnlyList<LlmPerformanceEntry>> GetPerformanceAsync(DateTimeOffset? since = null, int max = 0, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var p = new PedidoDesempenho { DesdeUnixMs = since?.ToUnixTimeMilliseconds() ?? 0, Max = (uint)Math.Max(0, max) };
            var r = await grpc.DesempenhoAsync(p, cancellationToken: ct).ConfigureAwait(false);
            return r.Medidas
                .Select(m => new LlmPerformanceEntry(
                    DateTimeOffset.FromUnixTimeMilliseconds(m.InicioUnixMs), m.PedidoId, m.Origem, m.Modelo, m.Dispositivo, m.Resultado, m.Motivo, m.Metricas is null ? null : LlmMetrics.From(m.Metricas)))
                .ToList();
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return [];
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }
}
