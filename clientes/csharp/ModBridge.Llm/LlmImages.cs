using System.Runtime.CompilerServices;
using Google.Protobuf;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>Como as imagens de entrada são usadas.</summary>
public enum LlmImageMode
{
    /// <summary>Só o texto.</summary>
    Text,

    /// <summary>Parte de uma imagem e a refaz; <see cref="LlmImageRequest.Strength"/> diz quanto muda.</summary>
    FromImage,

    /// <summary>O modelo olha as imagens e segue o texto (editar, juntar).</summary>
    Reference,

    /// <summary>
    /// Tira o fundo da única imagem e devolve PNG com transparência (protocolo v8). Os outros campos são ignorados: veja
    /// <see cref="LlmImageRequest.Cutout"/>.
    /// </summary>
    Cutout,
}

/// <summary>Um pedido de imagem. Roda sempre no computador do motor: nem o texto nem as imagens saem dele.</summary>
/// <param name="Prompt">O que deve aparecer (prompt positivo).</param>
public sealed record LlmImageRequest(string Prompt)
{
    /// <summary>O id do modelo (vazio = o primeiro baixado que faz o que se pede).</summary>
    public string Model { get; init; } = "";

    /// <summary>Como as imagens de entrada são usadas.</summary>
    public LlmImageMode Mode { get; init; }

    /// <summary>O que evitar. Recusado nos modelos sem <see cref="LlmImageModel.UsesNegative"/>.</summary>
    public string NegativePrompt { get; init; } = "";

    /// <summary>PNG, JPEG ou WebP: uma em <see cref="LlmImageMode.FromImage"/>, até <see cref="LlmImageModel.MaxReferences"/> em <see cref="LlmImageMode.Reference"/>.</summary>
    public IReadOnlyList<ReadOnlyMemory<byte>> Images { get; init; } = [];

    /// <summary>Largura em pixels (0 = o padrão do modelo, aqui e nos campos abaixo).</summary>
    public int Width { get; init; }

    /// <summary>Altura em pixels.</summary>
    public int Height { get; init; }

    /// <summary>Passos.</summary>
    public int Steps { get; init; }

    /// <summary>O quanto a imagem obedece ao texto (CFG).</summary>
    public float Guidance { get; init; }

    /// <summary>0 a 1, só em <see cref="LlmImageMode.FromImage"/>: perto de 0 quase não muda.</summary>
    public float Strength { get; init; }

    /// <summary>A semente (<c>null</c> = sorteada, e devolvida em <see cref="LlmImageTask.Seed"/>).</summary>
    public int? Seed { get; init; }

    /// <summary>Quantas imagens (1 a 8).</summary>
    public int Count { get; init; } = 1;

    /// <summary>Maior sai antes na fila (protocolo v8).</summary>
    public int Priority { get; init; }

    /// <summary>Tirar o fundo de uma imagem (PNG, JPEG ou WebP).</summary>
    public static LlmImageRequest Cutout(ReadOnlyMemory<byte> image) => new("") { Mode = LlmImageMode.Cutout, Images = [image] };

    internal PedidoImagem ToProto()
    {
        var p = new PedidoImagem
        {
            Modelo = Model,
            Modo = Mode switch { LlmImageMode.FromImage => "imagem", LlmImageMode.Reference => "referencia", LlmImageMode.Cutout => "recorte", _ => "texto" },
            Positivo = Prompt,
            Negativo = NegativePrompt,
            Largura = (uint)Math.Max(0, Width),
            Altura = (uint)Math.Max(0, Height),
            Passos = (uint)Math.Max(0, Steps),
            Guia = Guidance,
            Forca = Strength,
            Quantidade = (uint)Math.Max(0, Count),
            Prioridade = Priority,
        };
        p.Imagens.AddRange(Images.Select(i => ByteString.CopyFrom(i.Span)));
        if (Seed is { } s) p.Semente = (uint)Math.Max(0, s);
        return p;
    }
}

/// <summary>Um modelo de imagem do motor. Baixar: na tela dele ou por <see cref="MotorLlmClient.DownloadModelAsync"/>.</summary>
/// <param name="Id">O que vai em <see cref="LlmImageRequest.Model"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="Description">Para que serve.</param>
/// <param name="IsReady">Já está baixado.</param>
/// <param name="License">A licença em uma linha, para mostrar à pessoa.</param>
public sealed record LlmImageModel(string Id, string Name, string Description, bool IsReady, string License)
{
    /// <summary>Gera só de texto.</summary>
    public bool TextToImage { get; init; }

    /// <summary>Aceita <see cref="LlmImageMode.FromImage"/>.</summary>
    public bool FromImage { get; init; }

    /// <summary>Quantas imagens aceita em <see cref="LlmImageMode.Reference"/> (0 = nenhuma).</summary>
    public int MaxReferences { get; init; }

    /// <summary>Usa o prompt negativo.</summary>
    public bool UsesNegative { get; init; }

    /// <summary>Texto que o modelo espera no começo do positivo (Pony). O motor não põe sozinho.</summary>
    public string SuggestedPrompt { get; init; } = "";

    /// <summary>Um negativo de partida.</summary>
    public string SuggestedNegativePrompt { get; init; } = "";

    /// <summary>O tamanho em que o modelo trabalha melhor.</summary>
    public (int Width, int Height) DefaultSize { get; init; }

    internal static LlmImageModel From(ModeloImagem m) => new(m.Id, m.Nome, m.Descricao, m.Pronto, m.Licenca)
    {
        TextToImage = m.Texto,
        FromImage = m.Forca,
        MaxReferences = (int)m.Referencias,
        UsesNegative = m.Negativo,
        SuggestedPrompt = m.PositivoSugerido,
        SuggestedNegativePrompt = m.NegativoSugerido,
        DefaultSize = ((int)m.Largura, (int)m.Altura),
    };
}

/// <summary>Uma tarefa de imagem: continua no motor mesmo que o programa saia.</summary>
/// <param name="Id">O id da tarefa.</param>
/// <param name="State"><c>na_fila</c>, <c>gerando</c>, <c>pronta</c>, <c>erro</c>, <c>cancelada</c> ou <c>interrompida</c>.</param>
/// <param name="Progress">0 a 1.</param>
/// <param name="Step">O que está acontecendo, para a tela.</param>
/// <param name="Error">O erro.</param>
/// <param name="Reason">O motivo legível por programa (<c>modelo_ausente</c>, <c>sem_memoria</c>, <c>conteudo_recusado</c>…).</param>
/// <param name="Images">Os nomes para <see cref="MotorLlmClient.DownloadImageAsync"/>.</param>
public sealed record LlmImageTask(string Id, string State, float Progress, string Step, string Error, string Reason, IReadOnlyList<string> Images)
{
    /// <summary>O modelo usado.</summary>
    public string Model { get; init; } = "";

    /// <summary>O prompt positivo.</summary>
    public string Prompt { get; init; } = "";

    /// <summary>A semente da primeira imagem; a N usa esta + N − 1.</summary>
    public int Seed { get; init; }

    /// <summary>O tamanho de fato (arredondado para o que o modelo aceita).</summary>
    public (int Width, int Height) Size { get; init; }

    /// <summary>Terminou bem.</summary>
    public bool IsReady => State == "pronta";

    /// <summary>Terminou (bem ou não).</summary>
    public bool IsFinished => State is "pronta" or "erro" or "cancelada" or "interrompida";

    internal static LlmImageTask From(TarefaImagem t) => new(t.Id, t.Estado, t.Progresso, t.Etapa, t.Erro, t.Motivo, t.Imagens.ToList())
    {
        Model = t.Modelo,
        Prompt = t.Positivo,
        Seed = (int)t.Semente,
        Size = ((int)t.Largura, (int)t.Altura),
    };
}

public sealed partial class MotorLlmClient
{
    // ─── imagens (protocolo v7) ────────────────────────────────────────────────────────────────

    /// <summary>Os modelos de imagem do motor. Vazio num motor anterior ao protocolo 7.</summary>
    public async Task<IReadOnlyList<LlmImageModel>> ListImageModelsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.ModelosImagemAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Modelos.Select(LlmImageModel.From).ToList();
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return [];
        }
        catch (RpcException e)
        {
            throw TraduzirImagem(e);
        }
    }

    /// <summary>
    /// Cria a tarefa e acompanha até o fim. Parar de ler (ou cancelar <paramref name="ct"/>) NÃO cancela a geração: use
    /// <see cref="CancelImageAsync"/>.
    /// </summary>
    public async IAsyncEnumerable<LlmImageTask> GenerateImageStreamAsync(LlmImageRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.GerarImagem(request.ToProto(), cancellationToken: ct);
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw TraduzirImagem(e);
            }
            if (!tem) yield break;
            yield return LlmImageTask.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Gera e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    /// <param name="request">O pedido.</param>
    /// <param name="progress">Recebe cada mudança.</param>
    /// <param name="ct">Para de esperar (a tarefa continua no motor).</param>
    public async Task<LlmImageTask> GenerateImageAsync(LlmImageRequest request, IProgress<LlmImageTask>? progress = null, CancellationToken ct = default)
    {
        LlmImageTask? ultima = null;
        await foreach (var t in GenerateImageStreamAsync(request, ct).ConfigureAwait(false))
        {
            ultima = t;
            progress?.Report(t);
        }
        if (ultima is { IsReady: true }) return ultima;
        throw new LlmException(
            ultima is { Error.Length: > 0 } ? ultima.Error : "O motor encerrou a tarefa sem imagem.",
            ultima?.State == "cancelada" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultima?.Reason ?? "");
    }

    /// <summary>As tarefas de imagem do motor, da mais nova para a mais antiga (as de todos os programas).</summary>
    public async Task<IReadOnlyList<LlmImageTask>> ListImageTasksAsync(string id = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.TarefasImagemAsync(new PedidoTarefasImagem { Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return r.Tarefas.Select(LlmImageTask.From).ToList();
        }
        catch (RpcException e)
        {
            throw TraduzirImagem(e);
        }
    }

    /// <summary>Cancela: a geração para e a memória é solta.</summary>
    /// <returns><c>false</c> = a tarefa não existe ou já terminou.</returns>
    public async Task<bool> CancelImageAsync(string taskId, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.CancelarImagemAsync(new PedidoTarefasImagem { Id = taskId }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw TraduzirImagem(e);
        }
    }

    /// <summary>Uma imagem pronta (PNG).</summary>
    public async Task<byte[]> DownloadImageAsync(string taskId, string file = "imagem-1.png", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.ArquivoImagem(new PedidoArquivoImagem { Id = taskId, Nome = file }, cancellationToken: ct);
        using var saida = new MemoryStream();
        try
        {
            while (await call.ResponseStream.MoveNext(ct).ConfigureAwait(false)) call.ResponseStream.Current.Dados.WriteTo(saida);
        }
        catch (RpcException e)
        {
            throw TraduzirImagem(e);
        }
        return saida.ToArray();
    }

    private LlmException TraduzirImagem(RpcException e) => e.StatusCode == StatusCode.Unimplemented
        ? new LlmException("Este motor-llm não gera imagens (atualize o motor).", CodigoErro.Desconhecido, e)
        : Traduzir(e);
}
