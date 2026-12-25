using System.Collections.Concurrent;
using System.Threading.Channels;
using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// O canal contínuo com o motor (rpc <c>Canal</c>): um só por cliente, multiplexado pelo <c>pedido_id</c>. As
/// sessões, os quadros e as gerações passam todos por ele. Se cair, os pedidos em andamento falham com
/// <see cref="LlmUnavailableException"/> e o próximo pedido abre outro (as sessões continuam no motor e são
/// reabertas com o histórico).
/// </summary>
internal sealed class Canal : IAsyncDisposable
{
    private readonly AsyncDuplexStreamingCall<DoCliente, DoMotor> _call;
    private readonly CancellationTokenSource _cts;
    private readonly SemaphoreSlim _escrita = new(1, 1);
    private readonly ConcurrentDictionary<string, Channel<DoMotor>> _pedidos = new();
    private readonly Action<Fim> _automatico;
    private Task _leitura = Task.CompletedTask;

    private Canal(AsyncDuplexStreamingCall<DoCliente, DoMotor> call, CancellationTokenSource cts, int geracao, Action<Fim> automatico)
    {
        _call = call;
        _cts = cts;
        Geracao = geracao;
        _automatico = automatico;
    }

    /// <summary>Muda a cada reconexão: a sessão aberta num canal anterior é reaberta neste.</summary>
    public int Geracao { get; }

    public bool Vivo => !_leitura.IsCompleted && !_cts.IsCancellationRequested;

    public static async Task<Canal> AbrirAsync(Motor.MotorClient cliente, LlmOptions opcoes, int geracao, Action<Fim> automatico, CancellationToken ct)
    {
        var cts = new CancellationTokenSource();
        var call = cliente.Canal(cancellationToken: cts.Token);
        var canal = new Canal(call, cts, geracao, automatico);
        await canal.EnviarAsync(new DoCliente { Ola = new Ola { Cliente = opcoes.ClientName, VersaoProtocolo = 9 } }, ct).ConfigureAwait(false);
        canal._leitura = Task.Run(canal.LerAsync);
        return canal;
    }

    private async Task LerAsync()
    {
        Exception motivo = new LlmUnavailableException("A conexão com o motor-llm foi fechada.");
        try
        {
            await foreach (var m in _call.ResponseStream.ReadAllAsync(_cts.Token).ConfigureAwait(false))
            {
                Encaminhar(m);
            }
        }
        catch (Exception e) when (e is RpcException or OperationCanceledException or IOException)
        {
            motivo = new LlmUnavailableException("A conexão com o motor-llm caiu (o app foi fechado?).", e);
        }
        finally
        {
            foreach (var (_, ch) in _pedidos) ch.Writer.TryComplete(motivo);
            _pedidos.Clear();
        }
    }

    private void Encaminhar(DoMotor m)
    {
        var id = m.ConteudoCase switch
        {
            DoMotor.ConteudoOneofCase.SessaoAberta => m.SessaoAberta.PedidoId,
            DoMotor.ConteudoOneofCase.Adicionado => m.Adicionado.PedidoId,
            DoMotor.ConteudoOneofCase.Delta => m.Delta.PedidoId,
            DoMotor.ConteudoOneofCase.Fim => m.Fim.PedidoId,
            DoMotor.ConteudoOneofCase.Erro => m.Erro.PedidoId,
            DoMotor.ConteudoOneofCase.PosicaoFila => m.PosicaoFila.PedidoId,
            DoMotor.ConteudoOneofCase.ChamadaFerramenta => m.ChamadaFerramenta.PedidoId,
            DoMotor.ConteudoOneofCase.UsoFerramenta => m.UsoFerramenta.PedidoId,
            _ => "", // o que não é de um pedido (EstadoModelo, Pong…) ou o que esta versão não conhece
        };
        if (id.Length == 0) return;
        if (_pedidos.TryGetValue(id, out var ch))
        {
            ch.Writer.TryWrite(m);
        }
        else if (m.ConteudoCase == DoMotor.ConteudoOneofCase.Fim && id.StartsWith(m.Fim.SessaoId + "-auto-", StringComparison.Ordinal))
        {
            _automatico(m.Fim); // geração automática de uma sessão ao vivo
        }
    }

    /// <summary>Registra um pedido ANTES de enviá-lo (a resposta pode chegar antes do envio retornar).</summary>
    public ChannelReader<DoMotor> Registrar(string pedidoId)
    {
        var ch = Channel.CreateUnbounded<DoMotor>(new UnboundedChannelOptions { SingleReader = true });
        _pedidos[pedidoId] = ch;
        if (!Vivo) ch.Writer.TryComplete(new LlmUnavailableException("A conexão com o motor-llm caiu."));
        return ch.Reader;
    }

    public void Esquecer(string pedidoId) => _pedidos.TryRemove(pedidoId, out _);

    public async Task EnviarAsync(DoCliente msg, CancellationToken ct)
    {
        await _escrita.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            await _call.RequestStream.WriteAsync(msg, ct).ConfigureAwait(false);
        }
        catch (Exception e) when (e is RpcException or InvalidOperationException or IOException || (e is OperationCanceledException && !ct.IsCancellationRequested))
        {
            throw new LlmUnavailableException("A conexão com o motor-llm caiu (o app foi fechado?).", e);
        }
        finally
        {
            _escrita.Release();
        }
    }

    /// <summary>Envia um pedido e espera a resposta final dele (<paramref name="espera"/>) ou o erro.</summary>
    public async Task<DoMotor> PedirAsync(string pedidoId, DoCliente msg, DoMotor.ConteudoOneofCase espera, CancellationToken ct)
    {
        var leitor = Registrar(pedidoId);
        try
        {
            await EnviarAsync(msg, ct).ConfigureAwait(false);
            while (true)
            {
                var m = await leitor.ReadAsync(ct).ConfigureAwait(false);
                if (m.ConteudoCase == espera) return m;
                if (m.ConteudoCase == DoMotor.ConteudoOneofCase.Erro) throw LlmException.From(m.Erro);
            }
        }
        catch (ChannelClosedException e) when (e.InnerException is LlmException l)
        {
            throw l;
        }
        finally
        {
            Esquecer(pedidoId);
        }
    }

    public async ValueTask DisposeAsync()
    {
        await _cts.CancelAsync().ConfigureAwait(false);
        _call.Dispose();
        try
        {
            await _leitura.ConfigureAwait(false);
        }
        catch
        {
            // já fechando
        }
        _cts.Dispose();
    }
}
