using Google.Protobuf;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>Um modelo de fala → texto do motor (Whisper, só na CPU).</summary>
/// <param name="Name">Ex.: <c>whisper-small</c>.</param>
/// <param name="Description">Texto em pt-BR para a tela.</param>
/// <param name="Bytes">Tamanho do download.</param>
/// <param name="Downloaded">Está no disco.</param>
/// <param name="Downloading">Baixando agora.</param>
/// <param name="DownloadedBytes">Quanto já veio.</param>
/// <param name="Error">Por que o último download falhou (vazio = não falhou).</param>
/// <param name="Loaded">Está na memória agora.</param>
/// <param name="Recommended">O que o motor sugere (e o usado quando nenhum é pedido).</param>
public sealed record LlmSpeechModel(
    string Name, string Description, long Bytes, bool Downloaded, bool Downloading, long DownloadedBytes, string Error, bool Loaded, bool Recommended);

/// <summary>Estado da fala → texto no motor.</summary>
/// <param name="Supported">O processador roda (precisa de AVX2).</param>
/// <param name="Models">Os modelos conhecidos.</param>
public sealed record LlmSpeechStatus(bool Supported, IReadOnlyList<LlmSpeechModel> Models)
{
    /// <summary>O modelo pedido (vazio = o recomendado); nulo se não existe.</summary>
    public LlmSpeechModel? Find(string? model) =>
        string.IsNullOrEmpty(model) ? Models.FirstOrDefault(m => m.Recommended) : Models.FirstOrDefault(m => m.Name == model);

    internal static LlmSpeechStatus From(EstadoFala e) => new(
        e.Disponivel,
        e.Modelos.Select(m => new LlmSpeechModel(m.Nome, m.Descricao, (long)m.Bytes, m.Baixado, m.Baixando, (long)m.BytesBaixados, m.Erro, m.Carregado, m.Recomendado)).ToList());
}

/// <summary>Uma transcrição.</summary>
/// <param name="Text">O que foi dito.</param>
/// <param name="Confidence">0 a 1.</param>
/// <param name="NoSpeech">Probabilidade de o trecho não ter fala, 0 a 1.</param>
/// <param name="Language">Código do idioma.</param>
/// <param name="Rejected">Por que o texto não deve ser usado: <c>vazia</c>, <c>sem_fala</c>, <c>inventada</c>, <c>confianca_baixa</c>; vazio = usar.</param>
/// <param name="AudioDuration">Duração do trecho.</param>
/// <param name="Elapsed">Quanto a transcrição levou.</param>
public sealed record LlmTranscription(string Text, float Confidence, float NoSpeech, string Language, string Rejected, TimeSpan AudioDuration, TimeSpan Elapsed);

public sealed partial class MotorLlmClient
{
    /// <summary>O <see cref="LlmException.Reason"/> de quem pede uma transcrição sem o modelo baixado.</summary>
    public const string SpeechModelMissing = "modelo_ausente";

    /// <summary>Os modelos de fala → texto e o que já foi baixado. Nulo num motor anterior ao protocolo 5.</summary>
    public async Task<LlmSpeechStatus?> GetSpeechAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            return LlmSpeechStatus.From(await grpc.FalaAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false));
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return null;
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    /// <summary>Começa a baixar um modelo de fala (volta na hora; acompanhe por <see cref="GetSpeechAsync"/>).</summary>
    public async Task<LlmSpeechStatus> DownloadSpeechModelAsync(string model, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            return LlmSpeechStatus.From(await grpc.BaixarFalaAsync(new PedidoFala { Modelo = model }, cancellationToken: ct).ConfigureAwait(false));
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    /// <summary>Tira o modelo de fala da memória do motor.</summary>
    public async Task UnloadSpeechModelAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.DescarregarFalaAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    /// <summary>
    /// Transcreve um trecho (até 29 s) nesta máquina, na CPU. Sem o modelo no disco lança <see cref="LlmException"/>
    /// com <see cref="LlmException.Reason"/> = <see cref="SpeechModelMissing"/>.
    /// </summary>
    /// <param name="pcm">PCM s16le, 16 kHz, mono.</param>
    /// <param name="model">Vazio = o recomendado.</param>
    /// <param name="language"><c>pt</c>, <c>en</c>… ou <c>auto</c>.</param>
    /// <param name="vocabulary">Nomes e palavras prováveis.</param>
    /// <param name="ct">Interrompe a transcrição no motor.</param>
    public async Task<LlmTranscription> TranscribeAsync(ReadOnlyMemory<byte> pcm, string model = "", string language = "pt", string vocabulary = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        var pedido = new PedidoTranscrever
        {
            Audio = new Audio { Pcm = new Pcm { Taxa = 16_000, Canais = 1, Formato = FormatoAmostra.S16Le, Dados = ByteString.CopyFrom(pcm.Span) } },
            Modelo = model,
            Idioma = language,
            Vocabulario = vocabulary,
        };
        try
        {
            var r = await grpc.TranscreverAsync(pedido, cancellationToken: ct).ConfigureAwait(false);
            return new LlmTranscription(
                r.Texto, r.Confianca, r.SemFala, r.Idioma, r.Descartada, TimeSpan.FromMilliseconds(r.DuracaoMs), TimeSpan.FromMilliseconds(r.Ms));
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }
}
