// AoEscrever — ação de evento "player.chat": o que o jogador escreve no chat, a Lia responde.

[OnEvent("player.chat")]
public sealed class AoEscrever : IEventHandler
{
    public async Task HandleAsync(ScriptContext ctx, GameEvent e)
    {
        var mensagem = e.GetString("message");
        if (string.IsNullOrWhiteSpace(mensagem))
        {
            return;
        }

        var ct = ctx.CancellationToken;
        try
        {
            var lia = await Lia.AcharAsync(ctx, ct);
            if (lia is not null)
            {
                await Lia.FalarAsync(ctx, lia, $"O jogador disse no chat: \"{mensagem}\"", ct);
            }
        }
        catch (ModBridgeException ex)
        {
            ctx.Log.Warn($"a Lia não conseguiu responder ao chat: {ex.Message}");
        }
    }
}
