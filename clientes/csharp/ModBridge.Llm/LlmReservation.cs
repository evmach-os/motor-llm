using Grpc.Core;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>Como está uma reserva de memória.</summary>
/// <param name="IsGranted">A memória pedida já está livre (ou já está com quem a pediu).</param>
/// <param name="FreeVram">Bytes livres na placa agora.</param>
/// <param name="FreeRam">Bytes livres de RAM agora.</param>
/// <param name="WaitingFor">O que falta liberar; vazio = nada.</param>
public sealed record LlmReservationState(bool IsGranted, long FreeVram, long FreeRam, string WaitingFor)
{
    internal static LlmReservationState From(EstadoReserva e) => new(e.Atendida, (long)e.VramLivre, (long)e.RamLivre, e.Esperando);
}

/// <summary>
/// Memória reservada para um jogo ou programa: enquanto este objeto existir, o motor não ocupa o que foi pedido e tira da
/// memória o que estiver parado. Solte com <see cref="DisposeAsync"/>; se o programa cair, o motor solta na hora.
/// </summary>
public sealed class LlmReservation : IAsyncDisposable
{
    private readonly AsyncServerStreamingCall<EstadoReserva> _fluxo;
    private readonly CancellationTokenSource _fim = new();
    private readonly TaskCompletionSource<LlmReservationState> _atendida = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly Func<RpcException, LlmException> _traduzir;
    private readonly Task _leitura;

    internal LlmReservation(AsyncServerStreamingCall<EstadoReserva> fluxo, Func<RpcException, LlmException> traduzir)
    {
        _fluxo = fluxo;
        _traduzir = traduzir;
        _leitura = Task.Run(LerAsync);
        // quem não espera por ela não precisa ver a falha como exceção não observada
        _ = _atendida.Task.ContinueWith(static t => t.Exception, TaskContinuationOptions.OnlyOnFaulted);
    }

    /// <summary>A última notícia do motor; <c>null</c> = ainda nenhuma.</summary>
    public LlmReservationState? State { get; private set; }

    /// <summary>A reserva ainda vale? Falso depois de solta, ou se a conexão com o motor caiu.</summary>
    public bool IsActive => !_leitura.IsCompleted;

    /// <summary>Cada mudança (numa thread do pool).</summary>
    public event Action<LlmReservationState>? Changed;

    /// <summary>Espera a memória ficar livre.</summary>
    public Task<LlmReservationState> WaitGrantedAsync(CancellationToken ct = default) => _atendida.Task.WaitAsync(ct);

    private async Task LerAsync()
    {
        try
        {
            while (await _fluxo.ResponseStream.MoveNext(_fim.Token).ConfigureAwait(false))
            {
                var e = LlmReservationState.From(_fluxo.ResponseStream.Current);
                State = e;
                if (e.IsGranted) _atendida.TrySetResult(e);
                Changed?.Invoke(e);
            }
            _atendida.TrySetException(new LlmUnavailableException("O motor encerrou a reserva."));
        }
        catch (OperationCanceledException)
        {
            _atendida.TrySetCanceled();
        }
        catch (RpcException e)
        {
            _atendida.TrySetException(_traduzir(e));
        }
    }

    /// <summary>Solta a memória.</summary>
    public async ValueTask DisposeAsync()
    {
        await _fim.CancelAsync().ConfigureAwait(false);
        _fluxo.Dispose();
        await _leitura.ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
        _fim.Dispose();
    }
}

public sealed partial class MotorLlmClient
{
    /// <summary>
    /// Reserva memória (protocolo v8). Volta logo, com a reserva já valendo; espere a memória ficar livre com
    /// <see cref="LlmReservation.WaitGrantedAsync"/>. Um modelo em uso termina o pedido antes de sair.
    /// </summary>
    /// <param name="vramBytes">Da placa.</param>
    /// <param name="ramBytes">Da RAM.</param>
    /// <param name="gpu">O nome da placa; vazio = a que o motor usaria primeiro.</param>
    /// <param name="ct">Desiste antes de a conexão abrir. Depois, quem solta é o <see cref="LlmReservation.DisposeAsync"/>.</param>
    public async Task<LlmReservation> ReserveMemoryAsync(long vramBytes, long ramBytes = 0, string gpu = "", CancellationToken ct = default)
    {
        ArgumentOutOfRangeException.ThrowIfNegative(vramBytes);
        ArgumentOutOfRangeException.ThrowIfNegative(ramBytes);
        var grpc = await ConectarAsync(ct).ConfigureAwait(false);
        var pedido = new PedidoReserva { Cliente = _opcoes.ClientName, Placa = gpu, BytesVram = (ulong)vramBytes, BytesRam = (ulong)ramBytes };
        return new LlmReservation(grpc.Reservar(pedido, cancellationToken: CancellationToken.None), e => TraduzirV8(e, "não reserva memória"));
    }
}
