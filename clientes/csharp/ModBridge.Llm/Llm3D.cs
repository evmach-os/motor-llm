using System.Runtime.CompilerServices;
using Google.Protobuf;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>O que gerar.</summary>
public enum Llm3DKind
{
    /// <summary>Uma descrição vira um modelo.</summary>
    TextTo3D = 1,

    /// <summary>A imagem de um objeto vira um modelo.</summary>
    ImageTo3D = 2,

    /// <summary>Um <c>.glb</c> existente ganha textura nova (com um texto ou uma imagem de referência).</summary>
    Texture = 3,
}

/// <summary>De que lado a foto do objeto foi tirada.</summary>
public enum Llm3DSide
{
    /// <summary>De frente (obrigatória).</summary>
    Front,

    /// <summary>Por trás.</summary>
    Back,

    /// <summary>O lado que fica à esquerda de quem olha a frente.</summary>
    Left,

    /// <summary>O lado que fica à direita de quem olha a frente.</summary>
    Right,
}

/// <summary>Uma foto do mesmo objeto (protocolo v8).</summary>
/// <param name="Side">De que lado.</param>
/// <param name="Image">PNG, JPEG ou WebP.</param>
public sealed record Llm3DView(Llm3DSide Side, ReadOnlyMemory<byte> Image);

/// <summary>
/// Um pedido de modelo 3D. Com um provedor por API, o texto, a IMAGEM e a malha saem do computador e a tarefa é
/// PAGA: vale o mesmo consentimento dos modelos online (<see cref="MotorLlmClient.GetOnlineStatusAsync"/>).
/// </summary>
/// <param name="Kind">O que gerar.</param>
/// <param name="Provider"><c>tripo</c>, <c>meshy</c>, <c>fal</c> ou <c>local</c> (nada sai do computador; só imagem → 3D).</param>
public sealed record Llm3DRequest(Llm3DKind Kind, string Provider)
{
    /// <summary>O modelo do provedor (vazio = o padrão dele).</summary>
    public string Model { get; init; } = "";

    /// <summary>A descrição do objeto ou da textura.</summary>
    public string Prompt { get; init; } = "";

    /// <summary>PNG, JPEG ou WebP. O motor recodifica antes de enviar: os metadados da foto não vão.</summary>
    public ReadOnlyMemory<byte> Image { get; init; }

    /// <summary>
    /// Várias fotos do mesmo objeto, uma por lado (protocolo v8). Com elas, <see cref="Image"/> é ignorada. Só no TRELLIS.2 deste
    /// computador.
    /// </summary>
    public IReadOnlyList<Llm3DView> Views { get; init; } = [];

    /// <summary>Maior sai antes na fila deste computador (protocolo v8).</summary>
    public int Priority { get; init; }

    /// <summary>O <c>.glb</c> a texturizar (até 60 MB).</summary>
    public ReadOnlyMemory<byte> Mesh { get; init; }

    /// <summary>Gera textura (padrão: sim).</summary>
    public bool Textured { get; init; } = true;

    /// <summary>Mapas de metal, rugosidade e normal.</summary>
    public bool Pbr { get; init; } = true;

    /// <summary>Qualidade melhor, mais cara.</summary>
    public bool HighQuality { get; init; }

    /// <summary>Triângulos, aproximado (<c>null</c> = o provedor decide).</summary>
    public int? Faces { get; init; }

    /// <summary>A semente, onde o provedor aceita.</summary>
    public int? Seed { get; init; }

    internal Pedido3d ToProto()
    {
        var p = new Pedido3d
        {
            Tipo = (Tipo3d)(int)Kind,
            Provedor = Provider,
            Modelo = Model,
            Prompt = Prompt,
            Imagem = ByteString.CopyFrom(Image.Span),
            Malha = ByteString.CopyFrom(Mesh.Span),
            Textura = Textured,
            Pbr = Pbr,
            Alta = HighQuality,
            Prioridade = Priority,
        };
        p.Vistas.AddRange(Views.Select(v => new Vista3d
        {
            Imagem = ByteString.CopyFrom(v.Image.Span),
            Lado = v.Side switch { Llm3DSide.Back => "costas", Llm3DSide.Left => "esquerda", Llm3DSide.Right => "direita", _ => "frente" },
        }));
        if (Faces is { } f) p.Faces = (uint)Math.Max(0, f);
        if (Seed is { } s) p.Semente = (uint)Math.Max(0, s);
        return p;
    }
}

/// <summary>Um custo. <c>null</c> = não informado (nunca zero no lugar de desconhecido).</summary>
/// <param name="Credits">Créditos do provedor.</param>
/// <param name="Usd">Dólares.</param>
/// <param name="Source">De onde veio: <c>tabela</c>, <c>estimado pelo provedor</c>, <c>reservado</c>, <c>informado</c>; vazio = sem custo (local).</param>
public sealed record Llm3DCost(double? Credits, double? Usd, string Source)
{
    internal static Llm3DCost? From(Custo3d? c) => c is null ? null : new(c.HasCreditos ? c.Creditos : null, c.HasUsd ? c.Usd : null, c.Origem);
}

/// <summary>Uma tarefa 3D: ela é longa e continua no motor mesmo que o programa saia.</summary>
/// <param name="Id">O id da tarefa.</param>
/// <param name="State"><c>na_fila</c>, <c>enviando</c>, <c>gerando</c>, <c>baixando</c>, <c>pronta</c>, <c>erro</c>, <c>cancelada</c> ou <c>interrompida</c>.</param>
/// <param name="Progress">0 a 1; <c>null</c> = o provedor não informa.</param>
/// <param name="Step">O que está acontecendo, para a tela.</param>
/// <param name="Error">O erro — ou o que o cancelamento fez com a cobrança.</param>
/// <param name="Reason">O motivo legível por programa (como em <see cref="LlmException.Reason"/>).</param>
/// <param name="Files">Os arquivos para <see cref="MotorLlmClient.Download3DAsync"/> (<c>modelo.glb</c>, <c>previa.png</c>, <c>textura-*.png</c>).</param>
/// <param name="EstimatedCost">O previsto, antes de gerar.</param>
/// <param name="Cost">O que o provedor disse que cobrou.</param>
public sealed record Llm3DTask(string Id, string State, float? Progress, string Step, string Error, string Reason, IReadOnlyList<string> Files, Llm3DCost? EstimatedCost, Llm3DCost? Cost)
{
    /// <summary>O provedor.</summary>
    public string Provider { get; init; } = "";

    /// <summary>O modelo do provedor (ex.: <c>trellis2-512</c>).</summary>
    public string Model { get; init; } = "";

    /// <summary>Vale para <see cref="MotorLlmClient.Refine3DStreamAsync"/>. Sempre falso num motor que não conhece isso.</summary>
    public bool CanRefine { get; init; }

    /// <summary>É uma peça já aperfeiçoada.</summary>
    public bool IsRefined { get; init; }

    /// <summary>A descrição pedida.</summary>
    public string Prompt { get; init; } = "";

    /// <summary>Triângulos do modelo pronto.</summary>
    public long Triangles { get; init; }

    /// <summary>Terminou bem: o <c>modelo.glb</c> pode ser baixado.</summary>
    public bool IsReady => State == "pronta";

    /// <summary>Terminou (bem ou não).</summary>
    public bool IsFinished => State is "pronta" or "erro" or "cancelada" or "interrompida";

    internal static Llm3DTask From(Tarefa3d t) => new(
        t.Id,
        t.Estado,
        t.HasProgresso ? t.Progresso : null,
        t.Etapa,
        t.Erro,
        t.Motivo,
        t.Arquivos.ToList(),
        Llm3DCost.From(t.Estimativa),
        Llm3DCost.From(t.Custo))
    {
        Provider = t.Provedor,
        Model = t.Modelo,
        CanRefine = t.PodeAperfeicoar,
        IsRefined = t.Aperfeicoada,
        Prompt = t.Prompt,
        Triangles = (long)t.Triangulos,
    };
}

/// <summary>Quem pode gerar 3D.</summary>
/// <param name="Id">O que vai em <see cref="Llm3DRequest.Provider"/>.</param>
/// <param name="Name">O nome para a tela.</param>
/// <param name="IsReady">Há chave configurada no motor (nas APIs) ou o modelo está instalado (no local).</param>
/// <param name="Notice">Termos e cancelamento, para mostrar à pessoa.</param>
/// <param name="Models">Os modelos e o que cada um faz.</param>
public sealed record Llm3DProvider(string Id, string Name, bool IsReady, string Notice, IReadOnlyList<Llm3DModel> Models);

/// <summary>Um modelo 3D de um provedor.</summary>
public sealed record Llm3DModel(string Id, string Description, bool TextTo3D, bool ImageTo3D, bool Texture);

public sealed partial class MotorLlmClient
{
    // ─── modelos 3D (protocolo v4) ─────────────────────────────────────────────────────────────

    /// <summary>Quem pode gerar 3D neste motor. Vazio num motor anterior ao protocolo 4.</summary>
    public async Task<IReadOnlyList<Llm3DProvider>> List3DProvidersAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.Modelos3dAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Provedores
                .Select(p => new Llm3DProvider(p.Id, p.Nome, p.Pronto, p.Aviso, p.Modelos.Select(m => new Llm3DModel(m.Id, m.Descricao, m.Texto, m.Imagem, m.Textura)).ToList()))
                .ToList();
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return [];
        }
        catch (RpcException e)
        {
            throw Traduzir3D(e);
        }
    }

    /// <summary>Quanto deve custar, antes de gerar. Não envia o texto, a imagem nem a malha.</summary>
    public async Task<Llm3DCost> Estimate3DAsync(Llm3DRequest request, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var p = (request with { Image = default, Mesh = default, Prompt = "" }).ToProto();
            return Llm3DCost.From(await grpc.Estimar3dAsync(p, cancellationToken: ct).ConfigureAwait(false))!;
        }
        catch (RpcException e)
        {
            throw Traduzir3D(e);
        }
    }

    /// <summary>
    /// Cria a tarefa e acompanha até o fim: a primeira já traz o <see cref="Llm3DTask.Id"/>; a última, o resultado.
    /// Parar de ler (ou cancelar <paramref name="ct"/>) NÃO cancela a tarefa — nas APIs ela é paga; use
    /// <see cref="Cancel3DAsync"/>.
    /// </summary>
    /// <exception cref="LlmOnlineConsentRequiredException">Provedor por API sem o consentimento aceito.</exception>
    public async IAsyncEnumerable<Llm3DTask> Generate3DStreamAsync(Llm3DRequest request, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.Gerar3d(request.ToProto(), cancellationToken: ct);
        await foreach (var t in Acompanhar3D(call, ct).ConfigureAwait(false)) yield return t;
    }

    /// <summary>
    /// Refaz a superfície e a textura de uma peça pronta (<see cref="Llm3DTask.CanRefine"/>) no melhor modelo deste computador, com as
    /// mesmas fotos. É uma tarefa nova, acompanhada como em <see cref="Generate3DStreamAsync"/>; a original fica como está.
    /// </summary>
    public async IAsyncEnumerable<Llm3DTask> Refine3DStreamAsync(string taskId, [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.Aperfeicoar3d(new PedidoTarefas3d { Id = taskId }, cancellationToken: ct);
        await foreach (var t in Acompanhar3D(call, ct).ConfigureAwait(false)) yield return t;
    }

    private async IAsyncEnumerable<Llm3DTask> Acompanhar3D(AsyncServerStreamingCall<Tarefa3d> call, [EnumeratorCancellation] CancellationToken ct)
    {
        while (true)
        {
            bool tem;
            try
            {
                tem = await call.ResponseStream.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw Traduzir3D(e);
            }
            if (!tem) yield break;
            yield return Llm3DTask.From(call.ResponseStream.Current);
        }
    }

    /// <summary>Gera e espera o fim. Erro ou cancelamento vira <see cref="LlmException"/>.</summary>
    /// <param name="request">O pedido.</param>
    /// <param name="progress">Recebe cada mudança.</param>
    /// <param name="ct">Para de esperar (a tarefa continua no motor).</param>
    public async Task<Llm3DTask> Generate3DAsync(Llm3DRequest request, IProgress<Llm3DTask>? progress = null, CancellationToken ct = default)
    {
        Llm3DTask? ultima = null;
        await foreach (var t in Generate3DStreamAsync(request, ct).ConfigureAwait(false))
        {
            ultima = t;
            progress?.Report(t);
        }
        if (ultima is { IsReady: true }) return ultima;
        throw new LlmException(
            ultima is { Error.Length: > 0 } ? ultima.Error : "O motor encerrou a tarefa 3D sem resultado.",
            ultima?.State == "cancelada" ? CodigoErro.Cancelado : CodigoErro.Desconhecido,
            null,
            ultima?.Reason ?? "");
    }

    /// <summary>As tarefas 3D do motor, da mais nova para a mais antiga (as de todos os programas).</summary>
    public async Task<IReadOnlyList<Llm3DTask>> List3DTasksAsync(string id = "", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.Tarefas3dAsync(new PedidoTarefas3d { Id = id }, cancellationToken: ct).ConfigureAwait(false);
            return r.Tarefas.Select(Llm3DTask.From).ToList();
        }
        catch (RpcException e)
        {
            throw Traduzir3D(e);
        }
    }

    /// <summary>Pede o cancelamento. O que aconteceu com a cobrança vem em <see cref="Llm3DTask.Error"/>.</summary>
    /// <returns><c>false</c> = a tarefa não existe ou já terminou.</returns>
    public async Task<bool> Cancel3DAsync(string taskId, CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            await grpc.Cancelar3dAsync(new PedidoTarefas3d { Id = taskId }, cancellationToken: ct).ConfigureAwait(false);
            return true;
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.NotFound)
        {
            return false;
        }
        catch (RpcException e)
        {
            throw Traduzir3D(e);
        }
    }

    /// <summary>Baixa um arquivo da tarefa (por padrão, o modelo).</summary>
    public async Task<byte[]> Download3DAsync(string taskId, string file = "modelo.glb", CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        using var call = grpc.Arquivo3d(new PedidoArquivo3d { Id = taskId, Nome = file }, cancellationToken: ct);
        using var saida = new MemoryStream();
        try
        {
            while (await call.ResponseStream.MoveNext(ct).ConfigureAwait(false)) call.ResponseStream.Current.Dados.WriteTo(saida);
        }
        catch (RpcException e)
        {
            throw Traduzir3D(e);
        }
        return saida.ToArray();
    }

    private LlmException Traduzir3D(RpcException e) => e.StatusCode == StatusCode.Unimplemented
        ? new LlmException("Este motor-llm não gera modelos 3D (atualize o motor).", CodigoErro.Desconhecido, e)
        : Traduzir(e);
}
