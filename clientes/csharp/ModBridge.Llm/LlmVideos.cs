using System.Runtime.CompilerServices;
using Google.Protobuf;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>O que fazer num pedido de vídeo.</summary>
public enum LlmVideoMode
{
    /// <summary>Só do texto.</summary>
    Text,

    /// <summary>Parte da primeira imagem; com duas, a segunda é o último quadro.</summary>
    FromImage,

    /// <summary>Muda o vídeo de entrada pelo texto.</summary>
    Edit,

    /// <summary>A pessoa do vídeo vira a da imagem. Exige <see cref="LlmVideoRequest.IsAuthorized"/>.</summary>
    SwapPerson,

    /// <summary>O vídeo de entrada e mais <see cref="LlmVideoRequest.ExtraSeconds"/>, a partir do último quadro dele.</summary>
    Continue,

    /// <summary>O mesmo vídeo com <see cref="LlmVideoRequest.Fps"/> quadros por segundo. Não usa o texto.</summary>
    IncreaseFps,
}

/// <summary>Um ponto da imagem, de 0 a 1.</summary>
/// <param name="X">Da esquerda para a direita.</param>
/// <param name="Y">De cima para baixo.</param>
public readonly record struct LlmPoint(float X, float Y)
{
    internal Ponto2 ToProto() => new() { X = Math.Clamp(X, 0, 1), Y = Math.Clamp(Y, 0, 1) };
}

/// <summary>Um pedido de vídeo. Roda sempre no computador do motor: nada sai dele. O resultado vem marcado como feito por IA.</summary>
/// <param name="Prompt">O que deve aparecer.</param>
public sealed record LlmVideoRequest(string Prompt)
{
    /// <summary>O id do modelo (vazio = o padrão da função).</summary>
    public string Model { get; init; } = "";

    /// <summary>O que fazer.</summary>
    public LlmVideoMode Mode { get; init; }

    /// <summary>O que evitar.</summary>
    public string NegativePrompt { get; init; } = "";

    /// <summary>PNG, JPEG ou WebP.</summary>
    public IReadOnlyList<ReadOnlyMemory<byte>> Images { get; init; } = [];

    /// <summary>O vídeo de entrada, MP4 ou WebM de até 60 MB. Maior que isso: <see cref="VideoPath"/>.</summary>
    public ReadOnlyMemory<byte> Video { get; init; }

    /// <summary>O caminho completo do vídeo de entrada neste computador, sem limite de tamanho.</summary>
    public string VideoPath { get; init; } = "";

    /// <summary>Onde o trecho começa, em segundos.</summary>
    public float StartSeconds { get; init; }

    /// <summary>A duração (0 = até o fim, ou o padrão do modelo quando não há vídeo).</summary>
    public float Seconds { get; init; }

    /// <summary>Só em <see cref="LlmVideoMode.Continue"/>: quantos segundos acrescentar, até 60 (0 = o padrão do modelo).</summary>
    public float ExtraSeconds { get; init; }

    /// <summary>Largura em pixels (0 = o padrão do modelo, aqui e nos campos abaixo).</summary>
    public int Width { get; init; }

    /// <summary>Altura em pixels.</summary>
    public int Height { get; init; }

    /// <summary>Quadros por segundo.</summary>
    public int Fps { get; init; }

    /// <summary>Passos.</summary>
    public int Steps { get; init; }

    /// <summary>O quanto o vídeo obedece ao texto (CFG).</summary>
    public float Guidance { get; init; }

    /// <summary>Só em <see cref="LlmVideoMode.Edit"/>: 0 a 1, quanto se afasta do original.</summary>
    public float Strength { get; init; }

    /// <summary>A semente (nula = sorteada, e devolvida na tarefa).</summary>
    public int? Seed { get; init; }

    /// <summary>Só em <see cref="LlmVideoMode.SwapPerson"/>: um ponto sobre quem trocar, no início do trecho (nulo = a maior pessoa).</summary>
    public LlmPoint? Person { get; init; }

    /// <summary>Copia o som do vídeo de entrada.</summary>
    public bool KeepSound { get; init; }

    /// <summary>
    /// Uma PESSOA declarou que quem aparece é personagem inventado ou autorizou. Obrigatório em <see cref="LlmVideoMode.SwapPerson"/>.
    /// Pergunte antes de mandar; um agente de IA não pode declarar por ela.
    /// </summary>
    public bool IsAuthorized { get; init; }

    /// <summary>Maior sai antes na fila.</summary>
    public int Priority { get; init; }

    internal PedidoVideo ToProto()
    {
        var p = new PedidoVideo
        {
            Modelo = Model,
            Modo = Mode switch { LlmVideoMode.FromImage => "imagem", LlmVideoMode.Edit => "editar", LlmVideoMode.SwapPerson => "trocar_pessoa", LlmVideoMode.Continue => "continuar", LlmVideoMode.IncreaseFps => "aumentar_quadros", _ => "texto" },
            Positivo = Prompt,
            Negativo = NegativePrompt,
            Video = ByteString.CopyFrom(Video.Span),
            VideoCaminho = VideoPath,
            InicioS = Math.Max(0, StartSeconds),
            DuracaoS = Math.Max(0, Seconds),
            MaisS = Math.Max(0, ExtraSeconds),
            Largura = (uint)Math.Max(0, Width),
            Altura = (uint)Math.Max(0, Height),
            Fps = (uint)Math.Max(0, Fps),
            Passos = (uint)Math.Max(0, Steps),
            Guia = Guidance,
            Forca = Strength,
            ManterSom = KeepSound,
            Autorizado = IsAuthorized,
            Prioridade = Priority,
        };
        p.Imagens.AddRange(Images.Select(i => ByteString.CopyFrom(i.Span)));
        if (Seed is { } s) p.Semente = (uint)Math.Max(0, s);
        if (Person is { } ponto) p.Pessoa = ponto.ToProto();
        return p;
    }
}

/// <summary>Um modelo de vídeo do motor. Baixar: na tela dele ou por <see cref="MotorLlmClient.DownloadModelAsync"/>.</summary>
/// <param name="Id">O que vai em <see cref="LlmVideoRequest.Model"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="Description">Para que serve.</param>
/// <param name="IsReady">Já está baixado.</param>
/// <param name="License">A licença em uma linha, para mostrar à pessoa.</param>
public sealed record LlmVideoModel(string Id, string Name, string Description, bool IsReady, string License)
{
    /// <summary>O que ele faz.</summary>
    public IReadOnlyList<LlmVideoMode> Modes { get; init; } = [];

    /// <summary>Usa o prompt negativo.</summary>
    public bool UsesNegative { get; init; }

    /// <summary>Gera som junto.</summary>
    public bool MakesSound { get; init; }

    /// <summary>O tamanho em que o modelo trabalha melhor.</summary>
    public (int Width, int Height) DefaultSize { get; init; }

    /// <summary>Quadros por segundo.</summary>
    public int Fps { get; init; }

    /// <summary>Quadros, o padrão.</summary>
    public int DefaultFrames { get; init; }

    /// <summary>O máximo por trecho; vídeo de entrada maior é feito em trechos.</summary>
    public int MaxFrames { get; init; }

    internal static LlmVideoMode? Modo(string nome) => nome switch
    {
        "texto" or "" => LlmVideoMode.Text,
        "imagem" => LlmVideoMode.FromImage,
        "editar" => LlmVideoMode.Edit,
        "trocar_pessoa" => LlmVideoMode.SwapPerson,
        "continuar" => LlmVideoMode.Continue,
        "aumentar_quadros" => LlmVideoMode.IncreaseFps,
        _ => null, // de um motor mais novo
    };

    internal static LlmVideoModel From(ModeloVideo m) => new(m.Id, m.Nome, m.Descricao, m.Pronto, m.Licenca)
    {
        Modes = m.Modos.Select(Modo).OfType<LlmVideoMode>().ToList(),
        UsesNegative = m.Negativo,
        MakesSound = m.Som,
        DefaultSize = ((int)m.Largura, (int)m.Altura),
        Fps = (int)m.Fps,
        DefaultFrames = (int)m.Quadros,
        MaxFrames = (int)m.QuadrosMax,
    };
}

/// <summary>Uma tarefa de vídeo: continua no motor mesmo que o programa saia.</summary>
/// <param name="Id">O id da tarefa.</param>
/// <param name="State"><c>na_fila</c>, <c>gerando</c>, <c>pronta</c>, <c>erro</c>, <c>cancelada</c> ou <c>interrompida</c>.</param>
/// <param name="Progress">0 a 1.</param>
/// <param name="Step">O que está acontecendo, para a tela.</param>
/// <param name="Error">O erro.</param>
/// <param name="Reason">O motivo legível por programa (<c>modelo_ausente</c>, <c>sem_memoria</c>, <c>sem_autorizacao</c>…).</param>
/// <param name="Files">Os nomes para <see cref="MotorLlmClient.DownloadVideoAsync"/>: <c>video.mp4</c> e <c>capa.jpg</c>.</param>
public sealed record LlmVideoTask(string Id, string State, float Progress, string Step, string Error, string Reason, IReadOnlyList<string> Files)
{
    /// <summary>O modelo usado.</summary>
    public string Model { get; init; } = "";

    /// <summary>O que foi feito.</summary>
    public LlmVideoMode Mode { get; init; }

    /// <summary>O prompt positivo.</summary>
    public string Prompt { get; init; } = "";

    /// <summary>A semente.</summary>
    public int Seed { get; init; }

    /// <summary>O tamanho de fato.</summary>
    public (int Width, int Height) Size { get; init; }

    /// <summary>Quadros por segundo.</summary>
    public int Fps { get; init; }

    /// <summary>A duração.</summary>
    public float Seconds { get; init; }

    /// <summary>Terminou bem.</summary>
    public bool IsReady => State == "pronta";

    /// <summary>Terminou (bem ou não).</summary>
    public bool IsFinished => State is "pronta" or "erro" or "cancelada" or "interrompida";

    internal static LlmVideoTask From(TarefaVideo t) => new(t.Id, t.Estado, t.Progresso, t.Etapa, t.Erro, t.Motivo, t.Arquivos.ToList())
    {
        Model = t.Modelo,
        Mode = LlmVideoModel.Modo(t.Modo) ?? LlmVideoMode.Text,
        Prompt = t.Positivo,
        Seed = (int)t.Semente,
        Size = ((int)t.Largura, (int)t.Altura),
        Fps = (int)t.Fps,
        Seconds = t.DuracaoS,
    };
}

public sealed partial class MotorLlmClient
{
    // ─── vídeo (protocolo v9) ──────────────────────────────────────────────────────────────────

    private const string SemVideo = "não gera vídeo";

    /// <summary>Os modelos de vídeo do motor. Vazio num motor anterior ao protocolo 9.</summary>
    public async Task<IReadOnlyList<LlmVideoModel>> ListVideoModelsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.ModelosVideoAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Modelos.Select(LlmVideoModel.From).ToList();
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
    /// <see cref="CancelVideoAsync"/>.
    /// </summary>
    public async IAsyncEnumerable<LlmVideoTask> GenerateVideoStreamAsync(LlmVideoRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.GerarVideo(request.ToProto(), cancellationToken: ct);
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw TraduzirV8(e, SemVideo);
            }
            if (!tem) yield break;
            yield return LlmVideoTask.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Gera e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    /// <param name="request">O pedido.</param>
    /// <param name="progress">Recebe cada mudança.</param>
    /// <param name="ct">Para de esperar (a tarefa continua no motor).</param>
    public async Task<LlmVideoTask> GenerateVideoAsync(LlmVideoRequest request, IProgress<LlmVideoTask>? progress = null, CancellationToken ct = default)
    {
        LlmVideoTask? ultima = null;
        await foreach (var t in GenerateVideoStreamAsync(request, ct).ConfigureAwait(false))
        {
            ultima = t;
            progress?.Report(t);
        }
        if (ultima is { IsReady: true }) return ultima;
        throw new LlmException(
            ultima is { Error.Length: > 0 } ? ultima.Error : "O motor encerrou a tarefa sem vídeo.",
            ultima?.State == "cancelada" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultima?.Reason ?? "");
    }

    /// <summary>As tarefas de vídeo do motor, da mais nova para a mais antiga (as de todos os programas).</summary>
    public async Task<IReadOnlyList<LlmVideoTask>> ListVideoTasksAsync(string id = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.TarefasVideoAsync(new PedidoTarefasVideo { Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return r.Tarefas.Select(LlmVideoTask.From).ToList();
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemVideo);
        }
    }

    /// <summary>Cancela: a geração para e a memória é solta.</summary>
    /// <returns><c>false</c> = a tarefa não existe ou já terminou.</returns>
    public async Task<bool> CancelVideoAsync(string taskId, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.CancelarVideoAsync(new PedidoTarefasVideo { Id = taskId }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemVideo);
        }
    }

    /// <summary>Um arquivo da tarefa: <c>video.mp4</c> ou <c>capa.jpg</c>.</summary>
    public async Task<byte[]> DownloadVideoAsync(string taskId, string file = "video.mp4", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.ArquivoVideo(new PedidoArquivoVideo { Id = taskId, Nome = file }, cancellationToken: ct);
        using var saida = new MemoryStream();
        try
        {
            while (await call.ResponseStream.MoveNext(ct).ConfigureAwait(false)) call.ResponseStream.Current.Dados.WriteTo(saida);
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemVideo);
        }
        return saida.ToArray();
    }
}
