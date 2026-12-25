using System.Runtime.CompilerServices;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Sessão ao vivo: os quadros da captura entram no contexto do motor assim que chegam (cada um passa pela
/// visão uma vez), com o instante. Perguntar é rápido porque os quadros já estão processados. Só os últimos
/// <see cref="LlmLiveOptions.MaxFrames"/> ficam.
/// </summary>
public sealed class LlmLiveSession
{
    private readonly LlmSession _sessao;
    private readonly DateTime _inicio = DateTime.UtcNow;

    internal LlmLiveSession(LlmSession sessao) => _sessao = sessao;

    /// <summary>O nome da sessão no motor.</summary>
    public string Name => _sessao.Name;

    /// <summary>
    /// Empurra um quadro (use <see cref="LlmImage.FromBgra"/> com o <c>Frame</c> do modbridge). Devolve
    /// <c>false</c> se o motor estava ocupado com esta sessão e descartou o quadro (<see cref="LlmLiveOptions.DropWhenBusy"/>).
    /// </summary>
    /// <param name="frame">O quadro.</param>
    /// <param name="at">Instante do quadro desde o começo da captura (entra no contexto como mm:ss); nulo = agora.</param>
    /// <param name="ct">Cancela a espera (o quadro pode já ter entrado).</param>
    public async Task<bool> PushFrameAsync(LlmImage frame, TimeSpan? at = null, CancellationToken ct = default)
    {
        var canal = await _sessao.AbrirAsync(null, ct).ConfigureAwait(false);
        var id = _sessao.Client.NovoId("quadro");
        var t = at ?? DateTime.UtcNow - _inicio;
        var quadro = new QuadroVideo { Imagem = frame.WithBudget(_sessao.Live?.TokensPerFrame ?? 0), TMs = t.TotalMilliseconds };
        var pedido = new Adicionar { PedidoId = id, SessaoId = Name };
        pedido.Partes.Add(new Parte { Quadro = quadro });
        var r = await canal.PedirAsync(id, new DoCliente { Adicionar = pedido }, DoMotor.ConteudoOneofCase.Adicionado, ct).ConfigureAwait(false);
        return !r.Adicionado.Descartado;
    }

    /// <summary>Pergunta sobre o que está na tela (os quadros já no contexto).</summary>
    public Task<string> AskAsync(string question, LlmParams? parameters = null, CancellationToken ct = default) =>
        _sessao.AskAsync(question, parameters, ct);

    /// <summary>A resposta como <typeparamref name="T"/> (ex.: <c>record Cena(string Perigo, bool Inimigos)</c>).</summary>
    public Task<T> AskJsonAsync<T>(string question, LlmParams? parameters = null, CancellationToken ct = default) =>
        _sessao.AskJsonAsync<T>(question, parameters, ct);

    /// <summary>
    /// As respostas da pergunta automática (<see cref="LlmLiveOptions.AutoAskEvery"/>), à medida que saem. Se
    /// ninguém ler, só as 8 mais recentes ficam guardadas.
    /// </summary>
    public async IAsyncEnumerable<LlmReply> ReadAutoAnswersAsync([EnumeratorCancellation] CancellationToken ct = default)
    {
        var leitor = _sessao.Client.Automaticas(Name);
        while (await leitor.WaitToReadAsync(ct).ConfigureAwait(false))
        {
            while (leitor.TryRead(out var r)) yield return r;
        }
    }

    /// <summary>Esquece a sessão e os quadros no motor.</summary>
    /// <param name="ct">Cancela a espera.</param>
    public Task CloseAsync(CancellationToken ct = default) => _sessao.CloseAsync(ct);
}
