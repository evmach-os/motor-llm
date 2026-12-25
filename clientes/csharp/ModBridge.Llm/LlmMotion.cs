using System.Runtime.CompilerServices;
using Google.Protobuf;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Um pedido de vídeo → animação de esqueleto. Roda sempre no computador do motor: o vídeo não sai dele. Informe
/// <see cref="VideoPath"/> ou <see cref="Video"/>.
/// </summary>
public sealed record LlmMotionRequest
{
    /// <summary>O id do modelo (vazio = o padrão da função).</summary>
    public string Model { get; init; } = "";

    /// <summary>O vídeo, MP4 ou WebM de até 60 MB. Maior que isso: <see cref="VideoPath"/>.</summary>
    public ReadOnlyMemory<byte> Video { get; init; }

    /// <summary>O caminho completo do vídeo neste computador, sem limite de tamanho.</summary>
    public string VideoPath { get; init; } = "";

    /// <summary>Onde o trecho começa, em segundos.</summary>
    public float StartSeconds { get; init; }

    /// <summary>A duração (0 = até o fim).</summary>
    public float Seconds { get; init; }

    /// <summary>Quadros por segundo da animação (0 = 30).</summary>
    public int Fps { get; init; }

    /// <summary>Um ponto sobre quem seguir, no início do trecho (nulo = a maior pessoa).</summary>
    public LlmPoint? Person { get; init; }

    /// <summary>Tira o deslocamento: o personagem anda sem sair do lugar.</summary>
    public bool InPlace { get; init; }

    /// <summary>Corrige pé que escorrega ou afunda.</summary>
    public bool FixFeet { get; init; } = true;

    /// <summary>0 a 1: quanto tira de tremor.</summary>
    public float Smoothing { get; init; }

    /// <summary>Emenda o fim no começo.</summary>
    public bool Loop { get; init; }

    /// <summary>O nome da animação (vazio = o do arquivo).</summary>
    public string Name { get; init; } = "";

    /// <summary>Maior sai antes na fila.</summary>
    public int Priority { get; init; }

    internal PedidoMovimento ToProto()
    {
        var p = new PedidoMovimento
        {
            Modelo = Model,
            Video = ByteString.CopyFrom(Video.Span),
            VideoCaminho = VideoPath,
            InicioS = Math.Max(0, StartSeconds),
            DuracaoS = Math.Max(0, Seconds),
            Fps = (uint)Math.Max(0, Fps),
            NoLugar = InPlace,
            PesNoChao = FixFeet,
            Suavizar = Math.Clamp(Smoothing, 0, 1),
            Repetir = Loop,
            Nome = Name,
            Prioridade = Priority,
        };
        if (Person is { } ponto) p.Pessoa = ponto.ToProto();
        return p;
    }
}

/// <summary>Um modelo de vídeo → animação. Baixar: na tela do motor ou por <see cref="MotorLlmClient.DownloadModelAsync"/>.</summary>
/// <param name="Id">O que vai em <see cref="LlmMotionRequest.Model"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="Description">Para que serve.</param>
/// <param name="IsReady">Já está baixado.</param>
/// <param name="License">A licença em uma linha, para mostrar à pessoa.</param>
public sealed record LlmMotionModel(string Id, string Name, string Description, bool IsReady, string License)
{
    /// <summary>Acompanha os dedos.</summary>
    public bool TracksHands { get; init; }

    /// <summary>Segue mais de uma pessoa.</summary>
    public bool TracksManyPeople { get; init; }

    /// <summary>O máximo por trecho contínuo, em segundos (0 = o motor não informa).</summary>
    public float MaxSeconds { get; init; }

    internal static LlmMotionModel From(ModeloMovimento m) => new(m.Id, m.Nome, m.Descricao, m.Pronto, m.Licenca)
    {
        TracksHands = m.Maos,
        TracksManyPeople = m.VariasPessoas,
        MaxSeconds = m.SegundosMax,
    };
}

/// <summary>Uma extração de movimento: continua no motor mesmo que o programa saia.</summary>
/// <param name="Id">O id da tarefa.</param>
/// <param name="State"><c>na_fila</c>, <c>gerando</c>, <c>pronta</c>, <c>erro</c>, <c>cancelada</c> ou <c>interrompida</c>.</param>
/// <param name="Progress">0 a 1.</param>
/// <param name="Step">O que está acontecendo, para a tela.</param>
/// <param name="Error">O erro.</param>
/// <param name="Reason">O motivo legível por programa (<c>modelo_ausente</c>, <c>sem_memoria</c>…).</param>
/// <param name="Files">
/// Os nomes para <see cref="MotorLlmClient.DownloadMotionAsync"/>: <c>movimento.glb</c>, <c>movimento.bvh</c> e <c>capa.jpg</c>.
/// </param>
public sealed record LlmMotionTask(string Id, string State, float Progress, string Step, string Error, string Reason, IReadOnlyList<string> Files)
{
    /// <summary>O modelo usado.</summary>
    public string Model { get; init; } = "";

    /// <summary>O nome da animação.</summary>
    public string Name { get; init; } = "";

    /// <summary>Quadros por segundo.</summary>
    public int Fps { get; init; }

    /// <summary>Quantos quadros.</summary>
    public int Frames { get; init; }

    /// <summary>0 a 1, média; baixa = pessoa cortada, longe ou escondida.</summary>
    public float Confidence { get; init; }

    /// <summary>A duração, em segundos (0 até ficar pronta).</summary>
    public double Seconds => Fps > 0 ? (double)Frames / Fps : 0;

    /// <summary>Terminou bem.</summary>
    public bool IsReady => State == "pronta";

    /// <summary>Terminou (bem ou não).</summary>
    public bool IsFinished => State is "pronta" or "erro" or "cancelada" or "interrompida";

    internal static LlmMotionTask From(TarefaMovimento t) => new(t.Id, t.Estado, t.Progresso, t.Etapa, t.Erro, t.Motivo, t.Arquivos.ToList())
    {
        Model = t.Modelo,
        Name = t.Nome,
        Fps = (int)t.Fps,
        Frames = (int)t.Quadros,
        Confidence = t.Confianca,
    };
}

public sealed partial class MotorLlmClient
{
    // ─── vídeo → animação (protocolo v9) ───────────────────────────────────────────────────────

    private const string SemMovimento = "não extrai movimento de vídeo";

    /// <summary>Os modelos de movimento do motor. Vazio num motor anterior ao protocolo 9.</summary>
    public async Task<IReadOnlyList<LlmMotionModel>> ListMotionModelsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.ModelosMovimentoAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Modelos.Select(LlmMotionModel.From).ToList();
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
    /// Cria a tarefa e acompanha até o fim. Parar de ler (ou cancelar <paramref name="ct"/>) NÃO cancela a extração: use
    /// <see cref="CancelMotionAsync"/>.
    /// </summary>
    public async IAsyncEnumerable<LlmMotionTask> ExtractMotionStreamAsync(LlmMotionRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.ExtrairMovimento(request.ToProto(), cancellationToken: ct);
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw TraduzirV8(e, SemMovimento);
            }
            if (!tem) yield break;
            yield return LlmMotionTask.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Extrai e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    /// <param name="request">O pedido.</param>
    /// <param name="progress">Recebe cada mudança.</param>
    /// <param name="ct">Para de esperar (a tarefa continua no motor).</param>
    public async Task<LlmMotionTask> ExtractMotionAsync(LlmMotionRequest request, IProgress<LlmMotionTask>? progress = null, CancellationToken ct = default)
    {
        LlmMotionTask? ultima = null;
        await foreach (var t in ExtractMotionStreamAsync(request, ct).ConfigureAwait(false))
        {
            ultima = t;
            progress?.Report(t);
        }
        if (ultima is { IsReady: true }) return ultima;
        throw new LlmException(
            ultima is { Error.Length: > 0 } ? ultima.Error : "O motor encerrou a tarefa sem movimento.",
            ultima?.State == "cancelada" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultima?.Reason ?? "");
    }

    /// <summary>As extrações do motor, da mais nova para a mais antiga (as de todos os programas).</summary>
    public async Task<IReadOnlyList<LlmMotionTask>> ListMotionTasksAsync(string id = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.TarefasMovimentoAsync(new PedidoTarefasMovimento { Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return r.Tarefas.Select(LlmMotionTask.From).ToList();
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemMovimento);
        }
    }

    /// <summary>Cancela: a extração para e a memória é solta.</summary>
    /// <returns><c>false</c> = a tarefa não existe ou já terminou.</returns>
    public async Task<bool> CancelMotionAsync(string taskId, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.CancelarMovimentoAsync(new PedidoTarefasMovimento { Id = taskId }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemMovimento);
        }
    }

    /// <summary>Um arquivo da tarefa: <c>movimento.glb</c>, <c>movimento.bvh</c> ou <c>capa.jpg</c>.</summary>
    public async Task<byte[]> DownloadMotionAsync(string taskId, string file = "movimento.glb", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.ArquivoMovimento(new PedidoArquivoMovimento { Id = taskId, Nome = file }, cancellationToken: ct);
        using var saida = new MemoryStream();
        try
        {
            while (await call.ResponseStream.MoveNext(ct).ConfigureAwait(false)) call.ResponseStream.Current.Dados.WriteTo(saida);
        }
        catch (RpcException e)
        {
            throw TraduzirV8(e, SemMovimento);
        }
        return saida.ToArray();
    }
}
