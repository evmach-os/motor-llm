using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// O consentimento dos modelos online, como o motor guarda (o motor é a fonte única: o Studio só mostra e
/// registra o aceite).
/// </summary>
/// <param name="Accepted">O usuário aceitou o envio de dados para fora (a versão atual do texto).</param>
/// <param name="AcceptedAt">Quando aceitou (null = não aceito).</param>
/// <param name="AcceptedBy">Onde aceitou: <c>painel</c> ou <c>grpc:&lt;origem&gt;</c>.</param>
/// <param name="RevokedAt">A última revogação (null = nunca revogou).</param>
/// <param name="TextVersion">A versão do texto: mande esta em <see cref="MotorLlmClient.AcceptOnlineConsentAsync"/>.</param>
/// <param name="Title">O título do diálogo.</param>
/// <param name="Text">O texto do diálogo (o mesmo da tela do motor; parágrafos separados por linha em branco).</param>
public sealed record LlmOnlineConsent(bool Accepted, DateTimeOffset? AcceptedAt, string AcceptedBy, DateTimeOffset? RevokedAt, uint TextVersion, string Title, string Text)
{
    internal static LlmOnlineConsent From(Consentimento? c) => c is null
        ? new(false, null, "", null, 0, "", "")
        : new(
            c.Aceito,
            c.AceitoEmUnixMs > 0 ? DateTimeOffset.FromUnixTimeMilliseconds(c.AceitoEmUnixMs) : null,
            c.AceitoPor,
            c.RevogadoEmUnixMs > 0 ? DateTimeOffset.FromUnixTimeMilliseconds(c.RevogadoEmUnixMs) : null,
            c.VersaoTexto,
            c.Titulo,
            c.Texto);
}

/// <summary>Um provedor online. A chave nunca sai do motor: só se há uma configurada.</summary>
/// <param name="Id">anthropic, openai, xai, nvidia, google, deepseek, minimax, zai, openrouter</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="HasKey">Há chave configurada no motor (tela Modelos › Online › Provedores).</param>
/// <param name="Recommended">Os modelos recomendados, já como <c>provedor:modelo</c>.</param>
public sealed record LlmOnlineProvider(string Id, string Name, bool HasKey, IReadOnlyList<string> Recommended);

/// <summary>O estado online do motor.</summary>
/// <param name="Supported">O motor conhece modelos online (protocolo v3). <c>false</c> num motor anterior.</param>
/// <param name="Consent">O consentimento.</param>
/// <param name="Providers">Os provedores (sem as chaves).</param>
public sealed record LlmOnlineStatus(bool Supported, LlmOnlineConsent Consent, IReadOnlyList<LlmOnlineProvider> Providers)
{
    internal static LlmOnlineStatus From(EstadoOnline e) => new(
        true,
        LlmOnlineConsent.From(e.Consentimento),
        e.Provedores.Select(p => new LlmOnlineProvider(p.Id, p.Nome, p.ChaveConfigurada, p.Recomendados.ToList())).ToList());

    internal static readonly LlmOnlineStatus NaoSuportado = new(false, LlmOnlineConsent.From(null), []);
}

public sealed partial class MotorLlmClient
{
    // ─── modelos online (protocolo v3) ─────────────────────────────────────────────────────────

    /// <summary>
    /// O consentimento dos modelos online (com o texto para o diálogo) e os provedores com chave. Num motor sem
    /// modelos online, <see cref="LlmOnlineStatus.Supported"/> = <c>false</c>.
    /// </summary>
    public async Task<LlmOnlineStatus> GetOnlineStatusAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            return LlmOnlineStatus.From(await grpc.OnlineAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false));
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return LlmOnlineStatus.NaoSuportado;
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    /// <summary>
    /// Registra no motor que o usuário ACEITOU o envio de dados para fora. Chame só depois de mostrar o texto de
    /// <see cref="GetOnlineStatusAsync"/> e a pessoa aceitar. Vale para sempre (até revogar), para todos os
    /// programas conectados.
    /// </summary>
    /// <param name="textVersion">A <see cref="LlmOnlineConsent.TextVersion"/> do texto mostrado (texto mudou = recusa).</param>
    /// <param name="origin">Quem registra (ex.: <c>studio</c>); o motor guarda como <c>grpc:&lt;origin&gt;</c>.</param>
    /// <param name="ct">Cancela a chamada.</param>
    public Task<LlmOnlineStatus> AcceptOnlineConsentAsync(uint textVersion, string origin = "", CancellationToken ct = default) =>
        DecidirAsync(new PedidoConsentimento { Aceitar = true, VersaoTexto = textVersion, Origem = origin }, ct);

    /// <summary>Revoga o consentimento: os modelos online param na hora e o padrão online volta para o local.</summary>
    public Task<LlmOnlineStatus> RevokeOnlineConsentAsync(string origin = "", CancellationToken ct = default) =>
        DecidirAsync(new PedidoConsentimento { Aceitar = false, Origem = origin }, ct);

    private async Task<LlmOnlineStatus> DecidirAsync(PedidoConsentimento p, CancellationToken ct)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            return LlmOnlineStatus.From(await grpc.DecidirConsentimentoAsync(p, cancellationToken: ct).ConfigureAwait(false));
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            throw new LlmException("Este motor-llm não tem modelos online (atualize o motor).", CodigoErro.Desconhecido, e);
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }
}
