using System.Runtime.CompilerServices;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>O que a licença deixa fazer num produto.</summary>
public enum LlmCommercialUse
{
    /// <summary>O motor não sabe: leia a licença.</summary>
    Unknown,

    /// <summary>Livre, inclusive comercial.</summary>
    Free,

    /// <summary>Permitido com um limite, dito em <see cref="LlmDownload.Restriction"/>.</summary>
    Limited,

    /// <summary>Uso comercial proibido.</summary>
    Forbidden,
}

/// <summary>Um modelo que o motor sabe baixar, e em que pé está o download dele.</summary>
/// <param name="Function"><c>texto</c>, <c>transcricao</c>, <c>voz</c>, <c>3d</c>, <c>imagem</c>, <c>musica</c>, <c>efeito</c>, <c>video</c> ou <c>movimento</c>.</param>
/// <param name="Id">O que vai em <see cref="MotorLlmClient.DownloadModelStreamAsync"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="Description">Para que serve.</param>
/// <param name="Bytes">Tamanho do download.</param>
/// <param name="State"><c>ausente</c>, <c>na_fila</c>, <c>baixando</c>, <c>conferindo</c>, <c>pronto</c>, <c>erro</c> ou <c>cancelado</c>.</param>
public sealed record LlmDownload(string Function, string Id, string Name, string Description, long Bytes, string State)
{
    /// <summary>Quanto já veio.</summary>
    public long DownloadedBytes { get; init; }

    /// <summary>O erro.</summary>
    public string Error { get; init; } = "";

    /// <summary>O motivo legível por programa (<c>sem_disco</c>, <c>download</c>…).</summary>
    public string Reason { get; init; } = "";

    /// <summary>A licença em uma linha.</summary>
    public string License { get; init; } = "";

    /// <summary>Onde ler a licença inteira.</summary>
    public string LicenseUrl { get; init; } = "";

    /// <summary>A versão que a pessoa aceita. Muda quando o texto muda; vazia = não pede aceite.</summary>
    public string LicenseVersion { get; init; } = "";

    /// <summary>A versão de agora já foi aceita neste computador.</summary>
    public bool LicenseAccepted { get; init; }

    /// <summary>O que se pode fazer num produto.</summary>
    public LlmCommercialUse CommercialUse { get; init; }

    /// <summary>O limite, em uma frase; vazio = nenhum.</summary>
    public string Restriction { get; init; } = "";

    /// <summary>O recomendado da função.</summary>
    public bool IsRecommended { get; init; }

    /// <summary>
    /// O que o modelo faz (protocolo v9), uma ou mais: <c>texto</c>, <c>visao</c>, <c>audicao</c>, <c>imagem</c>, <c>voz</c>, <c>musica</c>,
    /// <c>efeito</c>, <c>3d</c>, <c>video</c>, <c>video_edicao</c>, <c>video_troca</c>, <c>movimento</c>. Vazia num motor anterior.
    /// </summary>
    public IReadOnlyList<string> Abilities { get; init; } = [];

    /// <summary><c>catalogo</c>, <c>huggingface</c> ou <c>local</c> (os arquivos são da pessoa); vazio num motor anterior ao protocolo 9.</summary>
    public string Origin { get; init; } = "";

    /// <summary>O formato em uso, ex.: <c>bf16</c>, <c>q8</c> (protocolo v9).</summary>
    public string Format { get; init; } = "";

    /// <summary>Os formatos que dá para escolher na tela do motor (protocolo v9).</summary>
    public IReadOnlyList<string> Formats { get; init; } = [];

    /// <summary>Uma pessoa ainda precisa ler e aceitar a licença antes de baixar.</summary>
    public bool NeedsLicense => LicenseVersion.Length > 0 && !LicenseAccepted;

    /// <summary>Já dá para usar.</summary>
    public bool IsReady => State == "pronto";

    /// <summary>0 a 1.</summary>
    public double Progress => IsReady ? 1 : Bytes > 0 ? Math.Min(1.0, (double)DownloadedBytes / Bytes) : 0;

    internal static LlmDownload From(Baixavel b) => new(b.Funcao, b.Id, b.Nome, b.Descricao, (long)b.Bytes, b.Estado)
    {
        DownloadedBytes = (long)b.BytesBaixados,
        Error = b.Erro,
        Reason = b.Motivo,
        License = b.Licenca,
        LicenseUrl = b.LicencaUrl,
        LicenseVersion = b.VersaoLicenca,
        LicenseAccepted = b.LicencaJaAceita,
        CommercialUse = b.UsoComercial switch
        {
            "livre" => LlmCommercialUse.Free,
            "com_limite" => LlmCommercialUse.Limited,
            "proibido" => LlmCommercialUse.Forbidden,
            _ => LlmCommercialUse.Unknown,
        },
        Restriction = b.Restricao,
        IsRecommended = b.Recomendado,
        Abilities = b.Habilidades.ToList(),
        Origin = b.Origem,
        Format = b.Formato,
        Formats = b.Formatos.ToList(),
    };
}

/// <summary>O que há para baixar e o espaço livre no disco dos modelos.</summary>
/// <param name="Models">Os modelos.</param>
/// <param name="FreeDiskBytes">Bytes livres (0 = o motor não soube medir).</param>
public sealed record LlmDownloadList(IReadOnlyList<LlmDownload> Models, long FreeDiskBytes);

public sealed partial class MotorLlmClient
{
    // ─── baixar modelos (protocolo v8) ─────────────────────────────────────────────────────────

    /// <summary>Os modelos que dá para baixar, os prontos incluídos. Vazio num motor anterior ao protocolo 8.</summary>
    /// <param name="function">A função (<c>texto</c>, <c>imagem</c>, <c>musica</c>…); vazia = todas.</param>
    /// <param name="ct">Cancela a consulta.</param>
    public async Task<LlmDownloadList> ListDownloadsAsync(string function = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.BaixaveisAsync(new PedidoBaixaveis { Funcao = function }, cancellationToken: ct).ConfigureAwait(false);
            return new LlmDownloadList(r.Modelos.Select(LlmDownload.From).ToList(), (long)r.DiscoLivre);
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return new LlmDownloadList([], 0);
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, "não baixa modelos pelo contrato");
        }
    }

    /// <summary>
    /// Começa, ou continua de onde parou, e acompanha até o fim. Parar de ler NÃO cancela: use <see cref="CancelDownloadAsync"/>.
    /// Sem o aceite, <see cref="LlmException.Reason"/> é <c>licenca_nao_aceita</c>; sem espaço, <c>sem_disco</c>.
    /// </summary>
    /// <param name="function">A função do modelo.</param>
    /// <param name="id">O id dele.</param>
    /// <param name="acceptedLicense">
    /// O <see cref="LlmDownload.LicenseVersion"/> que uma PESSOA leu e aceitou nesta tela. Um agente de IA não pode aceitar por ela.
    /// </param>
    /// <param name="ct">Para de acompanhar (o download continua).</param>
    public async IAsyncEnumerable<LlmDownload> DownloadModelStreamAsync(string function, string id, string acceptedLicense = "", [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.Baixar(new PedidoBaixar { Funcao = function, Id = id, LicencaAceita = acceptedLicense, Origem = _opcoes.ClientName }, cancellationToken: ct);
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw TraduzirV8(e, "não baixa modelos pelo contrato");
            }
            if (!tem) yield break;
            yield return LlmDownload.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Baixa e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    public async Task<LlmDownload> DownloadModelAsync(string function, string id, string acceptedLicense = "", IProgress<LlmDownload>? progress = null, CancellationToken ct = default)
    {
        LlmDownload? ultimo = null;
        await foreach (var d in DownloadModelStreamAsync(function, id, acceptedLicense, ct).ConfigureAwait(false))
        {
            ultimo = d;
            progress?.Report(d);
        }
        if (ultimo is { IsReady: true }) return ultimo;
        throw new LlmException(
            ultimo is { Error.Length: > 0 } ? ultimo.Error : "O motor encerrou o download sem terminar.",
            ultimo?.State == "cancelado" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultimo?.Reason ?? "");
    }

    /// <summary>Para o download; o que já veio fica para continuar depois.</summary>
    /// <returns><c>false</c> = não estava baixando.</returns>
    public async Task<bool> CancelDownloadAsync(string function, string id, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.CancelarBaixarAsync(new PedidoBaixavel { Funcao = function, Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, "não baixa modelos pelo contrato");
        }
    }

    private LlmException TraduzirV8(RpcException e, string oQue) => e.StatusCode == StatusCode.Unimplemented
        ? new LlmException($"Este motor-llm {oQue} (atualize o motor).", CodigoErro.Desconhecido, e)
        : Traduzir(e);
}
