using System.Runtime.CompilerServices;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>O que gerar.</summary>
public enum LlmSoundKind
{
    /// <summary>Música, instrumental ou cantada.</summary>
    Music,

    /// <summary>Um efeito sonoro ou um ambiente.</summary>
    Effect,
}

/// <summary>Um pedido de som. Roda sempre no computador do motor: nada sai dele.</summary>
/// <param name="Kind">Música ou efeito.</param>
/// <param name="Prompt">Estilo, instrumentos e clima; ou o som pedido (o modelo de efeitos só entende inglês e chinês).</param>
public sealed record LlmSoundRequest(LlmSoundKind Kind, string Prompt)
{
    /// <summary>O id do modelo (vazio = o padrão da função).</summary>
    public string Model { get; init; } = "";

    /// <summary>Só na música; vazia = instrumental.</summary>
    public string Lyrics { get; init; } = "";

    /// <summary>Duração em segundos (0 = o padrão do modelo).</summary>
    public float Seconds { get; init; }

    /// <summary>Batidas por minuto, só na música (0 = livre).</summary>
    public int Bpm { get; init; }

    /// <summary>O tom, só na música, ex.: <c>Am</c>, <c>F#</c> (vazio = livre).</summary>
    public string Key { get; init; } = "";

    /// <summary>
    /// Emenda o fim no começo, para tocar sem parar. Com <see cref="Bpm"/>, a duração é acertada para compassos inteiros de 4
    /// tempos (veja <see cref="LlmSoundTask.Seconds"/>).
    /// </summary>
    public bool Loop { get; init; }

    /// <summary>A semente (<c>null</c> = sorteada, e devolvida em <see cref="LlmSoundTask.Seed"/>).</summary>
    public int? Seed { get; init; }

    /// <summary>Quantos sons (1 a 8).</summary>
    public int Count { get; init; } = 1;

    /// <summary>Maior sai antes na fila.</summary>
    public int Priority { get; init; }

    internal PedidoSom ToProto()
    {
        var p = new PedidoSom
        {
            Modelo = Model,
            Tipo = LlmSoundTask.Nome(Kind),
            Prompt = Prompt,
            Letra = Lyrics,
            Segundos = Seconds,
            Bpm = (uint)Math.Max(0, Bpm),
            Tom = Key,
            Repetir = Loop,
            Quantidade = (uint)Math.Max(0, Count),
            Prioridade = Priority,
        };
        if (Seed is { } s) p.Semente = (uint)Math.Max(0, s);
        return p;
    }
}

/// <summary>Um modelo de som do motor.</summary>
/// <param name="Id">O que vai em <see cref="LlmSoundRequest.Model"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="Description">Para que serve.</param>
/// <param name="IsReady">Já está baixado (senão, <see cref="MotorLlmClient.DownloadModelAsync"/>).</param>
/// <param name="License">A licença em uma linha, para mostrar à pessoa.</param>
public sealed record LlmSoundModel(string Id, string Name, string Description, bool IsReady, string License)
{
    /// <summary>Faz música.</summary>
    public bool Music { get; init; }

    /// <summary>Faz efeitos.</summary>
    public bool Effects { get; init; }

    /// <summary>Canta a letra dada.</summary>
    public bool Lyrics { get; init; }

    /// <summary>Faz trechos que emendam.</summary>
    public bool Loops { get; init; }

    /// <summary>A duração máxima, em segundos.</summary>
    public float MaxSeconds { get; init; }

    internal static LlmSoundModel From(ModeloSom m) => new(m.Id, m.Nome, m.Descricao, m.Pronto, m.Licenca)
    {
        Music = m.Musica,
        Effects = m.Efeito,
        Lyrics = m.Letra,
        Loops = m.Repetir,
        MaxSeconds = m.SegundosMax,
    };
}

/// <summary>Uma tarefa de som: continua no motor mesmo que o programa saia.</summary>
/// <param name="Id">O id da tarefa.</param>
/// <param name="State"><c>na_fila</c>, <c>gerando</c>, <c>pronta</c>, <c>erro</c>, <c>cancelada</c> ou <c>interrompida</c>.</param>
/// <param name="Progress">0 a 1.</param>
/// <param name="Step">O que está acontecendo, para a tela.</param>
/// <param name="Error">O erro.</param>
/// <param name="Reason">O motivo legível por programa (<c>modelo_ausente</c>, <c>sem_memoria</c>, <c>conteudo_recusado</c>…).</param>
/// <param name="Files">Os nomes para <see cref="MotorLlmClient.DownloadSoundAsync"/> (WAV PCM de 16 bits).</param>
public sealed record LlmSoundTask(string Id, string State, float Progress, string Step, string Error, string Reason, IReadOnlyList<string> Files)
{
    /// <summary>Música ou efeito.</summary>
    public LlmSoundKind Kind { get; init; }

    /// <summary>O modelo usado.</summary>
    public string Model { get; init; } = "";

    /// <summary>A descrição pedida.</summary>
    public string Prompt { get; init; } = "";

    /// <summary>A duração de fato.</summary>
    public float Seconds { get; init; }

    /// <summary>A semente do primeiro som; o N usa esta + N − 1.</summary>
    public int Seed { get; init; }

    /// <summary>Amostras por segundo (0 até o primeiro som ficar pronto).</summary>
    public int SampleRate { get; init; }

    /// <summary>1 = mono, 2 = estéreo.</summary>
    public int Channels { get; init; }

    /// <summary>Terminou bem.</summary>
    public bool IsReady => State == "pronta";

    /// <summary>Terminou (bem ou não).</summary>
    public bool IsFinished => State is "pronta" or "erro" or "cancelada" or "interrompida";

    internal static string Nome(LlmSoundKind k) => k == LlmSoundKind.Effect ? "efeito" : "musica";

    internal static LlmSoundTask From(TarefaSom t) => new(t.Id, t.Estado, t.Progresso, t.Etapa, t.Erro, t.Motivo, t.Arquivos.ToList())
    {
        Kind = t.Tipo == "efeito" ? LlmSoundKind.Effect : LlmSoundKind.Music,
        Model = t.Modelo,
        Prompt = t.Prompt,
        Seconds = t.Segundos,
        Seed = (int)t.Semente,
        SampleRate = (int)t.TaxaHz,
        Channels = (int)t.Canais,
    };
}

public sealed partial class MotorLlmClient
{
    // ─── música e efeitos (protocolo v8) ───────────────────────────────────────────────────────

    private const string SemSom = "não gera música nem efeitos";

    /// <summary>Os modelos de som do motor. Vazio num motor anterior ao protocolo 8.</summary>
    public async Task<IReadOnlyList<LlmSoundModel>> ListSoundModelsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.ModelosSomAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Modelos.Select(LlmSoundModel.From).ToList();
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

    /// <summary>
    /// Cria a tarefa e acompanha até o fim. Parar de ler (ou cancelar <paramref name="ct"/>) NÃO cancela a geração: use
    /// <see cref="CancelSoundAsync"/>.
    /// </summary>
    public async IAsyncEnumerable<LlmSoundTask> GenerateSoundStreamAsync(LlmSoundRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.GerarSom(request.ToProto(), cancellationToken: ct);
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw TraduzirV8(e, SemSom);
            }
            if (!tem) yield break;
            yield return LlmSoundTask.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Gera e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    /// <param name="request">O pedido.</param>
    /// <param name="progress">Recebe cada mudança.</param>
    /// <param name="ct">Para de esperar (a tarefa continua no motor).</param>
    public async Task<LlmSoundTask> GenerateSoundAsync(LlmSoundRequest request, IProgress<LlmSoundTask>? progress = null, CancellationToken ct = default)
    {
        LlmSoundTask? ultima = null;
        await foreach (var t in GenerateSoundStreamAsync(request, ct).ConfigureAwait(false))
        {
            ultima = t;
            progress?.Report(t);
        }
        if (ultima is { IsReady: true }) return ultima;
        throw new LlmException(
            ultima is { Error.Length: > 0 } ? ultima.Error : "O motor encerrou a tarefa sem som.",
            ultima?.State == "cancelada" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultima?.Reason ?? "");
    }

    /// <summary>As tarefas de som do motor, da mais nova para a mais antiga (as de todos os programas).</summary>
    public async Task<IReadOnlyList<LlmSoundTask>> ListSoundTasksAsync(string id = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.TarefasSomAsync(new PedidoTarefasSom { Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return r.Tarefas.Select(LlmSoundTask.From).ToList();
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemSom);
        }
    }

    /// <summary>Cancela: a geração para e a memória é solta.</summary>
    /// <returns><c>false</c> = a tarefa não existe ou já terminou.</returns>
    public async Task<bool> CancelSoundAsync(string taskId, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.CancelarSomAsync(new PedidoTarefasSom { Id = taskId }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemSom);
        }
    }

    /// <summary>Um som pronto (WAV).</summary>
    public async Task<byte[]> DownloadSoundAsync(string taskId, string file = "som-1.wav", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.ArquivoSom(new PedidoArquivoSom { Id = taskId, Nome = file }, cancellationToken: ct);
        using var saida = new MemoryStream();
        try
        {
            while (await call.ResponseStream.MoveNext(ct).ConfigureAwait(false)) call.ResponseStream.Current.Dados.WriteTo(saida);
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemSom);
        }
        return saida.ToArray();
    }
}
