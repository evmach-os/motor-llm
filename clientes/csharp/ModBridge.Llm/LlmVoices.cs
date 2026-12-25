using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>Uma voz salva no motor. Só leitura: criar a voz e declarar a autorização é na tela dele, por uma pessoa.</summary>
/// <param name="Id">O id da voz.</param>
/// <param name="Name">O nome, ex.: "Lucy".</param>
/// <param name="Language">Ex.: <c>pt-BR</c>.</param>
/// <param name="IsDefault">É a que fala quando o pedido não diz qual.</param>
public sealed record LlmVoice(string Id, string Name, string Language, bool IsDefault)
{
    /// <summary>As emoções com gravação própria.</summary>
    public IReadOnlyList<string> Emotions { get; init; } = [];

    /// <summary><c>masculino</c>, <c>feminino</c> ou <c>outros</c>; vazio = não informado.</summary>
    public string Gender { get; init; } = "";

    /// <summary><c>adolescente</c>, <c>jovem</c>, <c>adulto</c> ou <c>idoso</c>; vazio = não informada.</summary>
    public string AgeRange { get; init; } = "";

    /// <summary>
    /// De onde vieram as gravações, com o crédito (protocolo v8). Uma por item quando elas têm origens diferentes; vazia = sem
    /// gravações, ou motor anterior.
    /// </summary>
    public IReadOnlyList<string> Origins { get; init; } = [];

    /// <summary>As licenças das gravações, uma por item: valem todas ao mesmo tempo (protocolo v8).</summary>
    public IReadOnlyList<string> Licenses { get; init; } = [];

    /// <summary>
    /// Em todas as gravações, uma pessoa declarou que a voz é inventada ou autorizada (protocolo v8). É a palavra dela: o motor não
    /// tem como conferir. <c>false</c> = sem declaração, inclusive numa voz que só existe num provedor online.
    /// </summary>
    public bool IsAuthorized { get; init; }

    /// <summary>
    /// A pessoa disse se a voz é sintética ou inventada (<c>true</c>) ou de alguém real (<c>false</c>); <c>null</c> = não disse, ou motor
    /// anterior ao protocolo 8.
    /// </summary>
    public bool? IsSynthetic { get; init; }

    internal static LlmVoice From(VozSalva v) => new(v.Id, v.Nome, v.Idioma, v.Padrao)
    {
        Emotions = v.Emocoes.ToList(),
        Gender = v.Genero,
        AgeRange = v.Faixa,
        Origins = Linhas(v.Origem),
        Licenses = Linhas(v.Licenca),
        IsAuthorized = v.Autorizada,
        IsSynthetic = v.HasSintetica ? v.Sintetica : null,
    };

    private static string[] Linhas(string texto) => texto.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
}

public sealed partial class MotorLlmClient
{
    /// <summary>As vozes salvas no motor. Vazio num motor anterior ao protocolo 6.</summary>
    public async Task<IReadOnlyList<LlmVoice>> ListVoicesAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.VozAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Vozes.Select(LlmVoice.From).ToList();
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
