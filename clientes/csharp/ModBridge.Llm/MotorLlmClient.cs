using System.Collections.Concurrent;
using System.IO.Pipes;
using System.Runtime.CompilerServices;
using System.Security.Principal;
using System.Threading.Channels;
using Grpc.Core;
using Grpc.Net.Client;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Cliente do motor-llm (o app <c>EvMachMotorLLM.exe</c>, que roda na bandeja). Uma conexão por processo
/// (<see cref="Shared"/>), que sobrevive à recarga dos scripts. Endereço: o explícito, senão
/// <c>MOTORLLM_ENDERECO</c>, senão o pipe <c>motor-llm</c> e, se ele não responder, o TCP 127.0.0.1:47950.
/// </summary>
/// <remarks>
/// O motor é opcional: sem ele, os métodos lançam <see cref="LlmUnavailableException"/> rápido (em ~2 s no
/// pior caso) e <see cref="CheckAsync"/> devolve <c>false</c>. Nada aqui guarda delegate nem objeto de script.
/// </remarks>
public sealed partial class MotorLlmClient : IAsyncDisposable
{
    private static readonly Lazy<MotorLlmClient> Compartilhado = new(() => new MotorLlmClient(LlmAddress.FromEnvironment(), new LlmOptions()));

    private readonly LlmAddress? _explicito;
    private readonly LlmOptions _opcoes;
    private readonly SemaphoreSlim _conectando = new(1, 1);
    private readonly ConcurrentDictionary<string, LlmSession> _sessoes = new(StringComparer.Ordinal);
    private readonly ConcurrentDictionary<string, Channel<LlmReply>> _automaticas = new(StringComparer.Ordinal);
    private GrpcChannel? _canalGrpc;
    private Motor.MotorClient? _grpc;
    private LlmAddress? _endereco;
    private Canal? _canal;
    private int _geracao;
    private long _proximoId;
    private DateTime _conferidoEm = DateTime.MinValue;
    private bool _disponivel;

    private MotorLlmClient(LlmAddress? endereco, LlmOptions opcoes)
    {
        _explicito = endereco;
        _opcoes = opcoes.Clone();
    }

    /// <summary>A conexão do processo (criada no primeiro uso; nunca fechada).</summary>
    public static MotorLlmClient Shared => Compartilhado.Value;

    /// <summary>Um cliente próprio (testes, outro endereço). Feche com <see cref="DisposeAsync"/>.</summary>
    public static MotorLlmClient Create(LlmAddress? address = null, LlmOptions? options = null) => new(address, options ?? new LlmOptions());

    /// <summary>Onde está conectado (ou <c>null</c> antes da 1ª conexão).</summary>
    public LlmAddress? Address => _endereco;

    /// <summary>O último resultado de <see cref="CheckAsync"/> (sem ir ao motor).</summary>
    public bool IsAvailable => _disponivel;

    // ─── conexão ───────────────────────────────────────────────────────────────────────────────

    /// <summary>O motor está no ar? Resultado guardado por alguns segundos (barato de chamar a cada evento).</summary>
    public async Task<bool> CheckAsync(CancellationToken ct = default)
    {
        if (DateTime.UtcNow - _conferidoEm < _opcoes.AvailabilityCacheFor) return _disponivel;
        try
        {
            var grpc = await ConectarAsync(ct).ConfigureAwait(false);
            await grpc.SaudeAsync(new Vazio(), deadline: DateTime.UtcNow.Add(_opcoes.ConnectTimeout), cancellationToken: ct).ConfigureAwait(false);
            _disponivel = true;
        }
        catch (Exception e) when (e is LlmUnavailableException or RpcException || (e is OperationCanceledException && !ct.IsCancellationRequested))
        {
            _disponivel = false;
            Esquecer();
        }
        _conferidoEm = DateTime.UtcNow;
        return _disponivel;
    }

    /// <summary>Os modelos que o motor conhece (situação, dispositivo, o que aceitam).</summary>
    public async Task<IReadOnlyList<LlmModel>> ListModelsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.ModelosAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return r.Modelos.Select(LlmModel.From).ToList();
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    /// <summary>
    /// As ferramentas internas do motor (calculadora, calendário, busca na web): o modo configurado e, de cada
    /// uma, a descrição e se está ligada. Use para decidir o que pôr em <see cref="LlmParams.InternalTools"/>.
    /// </summary>
    /// <remarks>Um motor de versão anterior, sem ferramentas internas, responde modo <c>desativado</c> e lista vazia.</remarks>
    /// <param name="ct">Cancela a consulta.</param>
    public async Task<LlmInternalToolsInfo> GetInternalToolsAsync(CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        try
        {
            var r = await grpc.FerramentasAsync(new Vazio(), cancellationToken: ct).ConfigureAwait(false);
            return LlmInternalToolsInfo.From(r);
        }
        catch (RpcException e) when (e.StatusCode == StatusCode.Unimplemented)
        {
            return new LlmInternalToolsInfo(LlmInternalTools.ModeDisabled, []);
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
    }

    private async Task<Motor.MotorClient> ConectarAsync(CancellationToken ct)
    {
        if (_grpc is not null) return _grpc;
        await _conectando.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_grpc is not null) return _grpc;
            var candidatos = _explicito is not null ? [_explicito] : new[] { LlmAddress.DefaultPipe, LlmAddress.DefaultTcp };
            foreach (var endereco in candidatos)
            {
                // pipe que não existe: nem tenta (esperaria o prazo inteiro por ele)
                if (endereco.IsPipe && !PipeExiste(endereco.PipeName!)) continue;
                // TCP como recuo do pipe: um motor ouvindo em localhost aceita em < 1 ms; porta fechada no Windows
                // leva ~2 s (repetições do SYN) — prazo curto para não atrasar o script quando o motor está fechado
                var prazo = _explicito is null && !endereco.IsPipe ? TimeSpan.FromMilliseconds(Math.Min(500, _opcoes.ConnectTimeout.TotalMilliseconds)) : _opcoes.ConnectTimeout;
                var canal = CriarCanal(endereco, prazo);
                var grpc = new Motor.MotorClient(canal);
                try
                {
                    await grpc.SaudeAsync(new Vazio(), deadline: DateTime.UtcNow.Add(prazo), cancellationToken: ct).ConfigureAwait(false);
                    (_canalGrpc, _grpc, _endereco) = (canal, grpc, endereco);
                    return grpc;
                }
                catch (Exception e) when (e is RpcException || (e is OperationCanceledException && !ct.IsCancellationRequested))
                {
                    // não respondeu no prazo (pipe inexistente, porta fechada): o próximo candidato
                    canal.Dispose();
                }
            }
            throw new LlmUnavailableException(
                $"O motor-llm não respondeu em {string.Join(" nem em ", candidatos.Select(c => c.ToString()))}. Abra o EvMachMotorLLM.exe (ele fica na bandeja).");
        }
        finally
        {
            _conectando.Release();
        }
    }

    /// <summary>O pipe existe? (lista <c>\\.\pipe\</c>, sem conectar — conectar e soltar incomodaria o servidor)</summary>
    private static bool PipeExiste(string nome)
    {
        if (!OperatingSystem.IsWindows()) return true;
        try
        {
            return Directory.EnumerateFiles(@"\\.\pipe\", nome).Any();
        }
        catch (IOException)
        {
            return true; // na dúvida, tenta conectar
        }
    }

    /// <summary>O mesmo canal HTTP/2 do <c>ModBridgeClient</c>: pipe pelo <c>ConnectCallback</c>, sem atraso.</summary>
    private static GrpcChannel CriarCanal(LlmAddress endereco, TimeSpan prazo)
    {
        var handler = new SocketsHttpHandler
        {
            EnableMultipleHttp2Connections = true,
            PooledConnectionIdleTimeout = Timeout.InfiniteTimeSpan,
            KeepAlivePingDelay = TimeSpan.FromSeconds(60),
            KeepAlivePingTimeout = TimeSpan.FromSeconds(30),
            ConnectTimeout = prazo,
        };
        if (endereco.IsPipe)
        {
            var nome = endereco.PipeName!;
            var espera = (int)prazo.TotalMilliseconds;
            handler.ConnectCallback = async (_, token) =>
            {
                var pipe = new NamedPipeClientStream(".", nome, PipeDirection.InOut, PipeOptions.WriteThrough | PipeOptions.Asynchronous, TokenImpersonationLevel.Anonymous);
                try
                {
                    await pipe.ConnectAsync(espera, token).ConfigureAwait(false);
                    return pipe;
                }
                catch
                {
                    await pipe.DisposeAsync().ConfigureAwait(false);
                    throw;
                }
            };
        }
        return GrpcChannel.ForAddress(endereco.HttpUri, new GrpcChannelOptions
        {
            HttpHandler = handler,
            DisposeHttpClient = true,
            ThrowOperationCanceledOnCancellation = true,
            MaxReceiveMessageSize = 16 << 20,
        });
    }

    /// <summary>A conexão falhou: a próxima chamada procura o motor de novo.</summary>
    private void Esquecer()
    {
        var (canal, grpc) = (_canal, _canalGrpc);
        (_canal, _grpc, _canalGrpc) = (null, null, null);
        _ = canal?.DisposeAsync().AsTask();
        grpc?.Dispose();
    }

    internal LlmException Traduzir(RpcException e)
    {
        if (e.StatusCode is StatusCode.Unavailable or StatusCode.Internal or StatusCode.Unknown)
        {
            Esquecer();
            _disponivel = false;
            return new LlmUnavailableException("A conexão com o motor-llm caiu (o app foi fechado?).", e);
        }
        var motivo = e.Trailers.GetValue("motivo") ?? "";
        if (motivo == "consentimento_online") return new LlmOnlineConsentRequiredException(e.Status.Detail, e);
        return new LlmException(e.Status.Detail, CodigoErro.Desconhecido, e, motivo);
    }

    /// <summary>O canal contínuo (aberto no 1º uso de sessão; reaberto se caiu).</summary>
    internal async Task<Canal> CanalAsync(CancellationToken ct)
    {
        if (_canal is { Vivo: true } c) return c;
        // o canal caiu: o motor pode ter sido fechado ou reiniciado — refaz a conexão inteira
        if (_canal is not null) Esquecer();
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        await _conectando.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            if (_canal is { Vivo: true } c2) return c2;
            if (_canal is not null) await _canal.DisposeAsync().ConfigureAwait(false);
            _canal = await Canal.AbrirAsync(grpc, _opcoes, Interlocked.Increment(ref _geracao), Automatica, ct).ConfigureAwait(false);
            _disponivel = true;
            return _canal;
        }
        catch (RpcException e)
        {
            throw Traduzir(e);
        }
        catch (LlmUnavailableException)
        {
            Esquecer();
            throw;
        }
        finally
        {
            _conectando.Release();
        }
    }

    internal string NovoId(string prefixo) => $"{prefixo}-{Interlocked.Increment(ref _proximoId)}";

    internal LlmOptions Options => _opcoes;

    private void Automatica(Fim fim)
    {
        if (_automaticas.TryGetValue(fim.SessaoId, out var ch)) ch.Writer.TryWrite(LlmReply.From(fim));
    }

    internal ChannelReader<LlmReply> Automaticas(string sessao) =>
        _automaticas.GetOrAdd(sessao, _ => Channel.CreateBounded<LlmReply>(new BoundedChannelOptions(8) { FullMode = BoundedChannelFullMode.DropOldest })).Reader;

    // ─── sessões ───────────────────────────────────────────────────────────────────────────────

    /// <summary>
    /// A sessão <paramref name="name"/>: o motor guarda a conversa e o contexto já processado, então cada
    /// pergunta paga só o que é novo. O nome é fixo — a mesma sessão continua depois de uma recarga do script.
    /// Mudar o <paramref name="system"/> vale a partir do próximo pedido. Os <paramref name="defaults"/> valem
    /// para todos os pedidos da sessão — inclusive <see cref="LlmParams.InternalTools"/> (cada pedido pode trocar).
    /// </summary>
    public LlmSession Session(string name, string system = "", LlmParams? defaults = null)
    {
        var s = _sessoes.GetOrAdd(name, n => new LlmSession(this, n, system, defaults, null));
        s.Atualizar(system, defaults);
        return s;
    }

    /// <summary>Sessão ao vivo: empurre quadros (BGRA da captura) e pergunte sobre o que está na tela.</summary>
    public LlmLiveSession Live(string name, LlmLiveOptions options, string system = "", LlmParams? defaults = null)
    {
        var s = _sessoes.GetOrAdd(name, n => new LlmSession(this, n, system, defaults, options));
        s.Atualizar(system, defaults, options);
        return new LlmLiveSession(s);
    }

    internal void Remover(string nome) => _sessoes.TryRemove(nome, out _);

    // ─── pergunta avulsa (sem sessão) ─────────────────────────────────────────────────────────

    /// <summary>
    /// Pergunta avulsa em streaming: cada pedaço do texto assim que sai (e cada ferramenta interna usada, em
    /// <see cref="LlmDelta.ToolUse"/>); o último traz a resposta inteira.
    /// </summary>
    public async IAsyncEnumerable<LlmDelta> StreamAsync(
        string question,
        string system = "",
        LlmParams? parameters = null,
        IReadOnlyList<LlmImage>? images = null,
        string jsonSchema = "",
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        await foreach (var d in StreamHistoryAsync([LlmMessage.User(question, images ?? [])], system, null, parameters, jsonSchema, ct).ConfigureAwait(false)) yield return d;
    }

    /// <summary>
    /// Responde a uma conversa inteira, com as chamadas de ferramenta que o assistente já fez e os resultados delas (protocolo v8
    /// para as chamadas). Serve para continuar em outro modelo, ou depois de reabrir o programa.
    /// </summary>
    /// <param name="messages">Da mais antiga para a mais nova.</param>
    /// <param name="system">As instruções.</param>
    /// <param name="tools">As ferramentas oferecidas; a resposta traz as chamadas em <see cref="LlmReply.ToolCalls"/>, sem executá-las.</param>
    /// <param name="parameters">Os parâmetros.</param>
    /// <param name="jsonSchema">O esquema da resposta; vazio = texto livre.</param>
    /// <param name="ct">Cancela a geração.</param>
    public async IAsyncEnumerable<LlmDelta> StreamHistoryAsync(
        IReadOnlyList<LlmMessage> messages,
        string system = "",
        LlmToolbox? tools = null,
        LlmParams? parameters = null,
        string jsonSchema = "",
        [EnumeratorCancellation] CancellationToken ct = default)
    {
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        var pedido = new PedidoGerar
        {
            Modelo = _opcoes.Model,
            System = system,
            Parametros = Conversao.Parametros(parameters, jsonSchema),
            FerramentasInternas = LlmInternalTools.ToProto(parameters?.InternalTools), // null = o padrão do motor
        };
        pedido.Mensagens.AddRange(messages.Select(m => m.ToProto()));
        if (tools is not null) pedido.Ferramentas.AddRange(tools.Declarations());
        using var call = grpc.Gerar(pedido, cancellationToken: ct);
        var fluxo = call.ResponseStream;
        while (true)
        {
            bool tem;
            try
            {
                tem = await fluxo.MoveNext(ct).ConfigureAwait(false);
            }
            catch (RpcException e)
            {
                throw Traduzir(e);
            }
            if (!tem) yield break;
            var ev = fluxo.Current;
            switch (ev.TipoCase)
            {
                case EventoGeracao.TipoOneofCase.Delta:
                    yield return new LlmDelta(ev.Delta.Texto, ev.Delta.Pensamento);
                    break;
                case EventoGeracao.TipoOneofCase.UsoFerramenta:
                    yield return new LlmDelta("", false) { ToolUse = LlmToolUse.From(ev.UsoFerramenta) };
                    break;
                case EventoGeracao.TipoOneofCase.Fim:
                    yield return new LlmDelta("", false, LlmReply.From(ev.Fim));
                    yield break;
                case EventoGeracao.TipoOneofCase.Erro:
                    throw LlmException.From(ev.Erro);
            }
        }
    }

    /// <summary>Pergunta avulsa: a resposta inteira.</summary>
    public async Task<LlmReply> SendAsync(string question, string system = "", LlmParams? parameters = null, IReadOnlyList<LlmImage>? images = null, string jsonSchema = "", CancellationToken ct = default)
    {
        await foreach (var d in StreamAsync(question, system, parameters, images, jsonSchema, ct).ConfigureAwait(false))
        {
            if (d.Final is not null) return d.Final;
        }
        throw new LlmUnavailableException("O motor encerrou o pedido sem resposta.");
    }

    /// <summary>Pergunta avulsa: só o texto da resposta.</summary>
    public async Task<string> AskAsync(string question, string system = "", LlmParams? parameters = null, CancellationToken ct = default) =>
        (await SendAsync(question, system, parameters, ct: ct).ConfigureAwait(false)).Text;

    /// <summary>A resposta como <typeparamref name="T"/>: o modelo só consegue escrever JSON válido no esquema do tipo.</summary>
    public async Task<T> AskJsonAsync<T>(string question, string system = "", LlmParams? parameters = null, CancellationToken ct = default) =>
        LlmJson.Parse<T>((await SendAsync(question, system, parameters, jsonSchema: LlmJson.SchemaFor<T>(), ct: ct).ConfigureAwait(false)).Text);

    /// <summary>Pergunta sobre uma imagem (um quadro da tela, um print).</summary>
    public async Task<string> DescribeImageAsync(LlmImage image, string question = "Descreva a imagem em uma frase.", string system = "", LlmParams? parameters = null, CancellationToken ct = default) =>
        (await SendAsync(question, system, parameters, [image], ct: ct).ConfigureAwait(false)).Text;

    /// <summary>Fecha a conexão (só para clientes de <see cref="Create"/>; o <see cref="Shared"/> não se fecha).</summary>
    public async ValueTask DisposeAsync()
    {
        if (_canal is not null) await _canal.DisposeAsync().ConfigureAwait(false);
        _canalGrpc?.Dispose();
    }
}

internal static class Conversao
{
    public static Parametros Parametros(LlmParams? p, string esquema = "")
    {
        var r = new Parametros { EsquemaJson = esquema, Detalhe = Detalhe.Nenhum };
        if (p is null) return r;
        if (p.MaxTokens is { } m) r.MaxTokens = (uint)m;
        if (p.Temperature is { } t) r.Temperatura = t;
        if (p.TopK is { } k) r.TopK = (uint)k;
        if (p.TopP is { } tp) r.TopP = tp;
        if (p.Seed is { } s) r.Semente = s;
        if (p.Think is { } th) r.Pensar = th;
        if (p.Stop is { } st) r.PararEm.AddRange(st);
        return r;
    }
}
