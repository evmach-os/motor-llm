// AoInteragir — ação de evento "companion.interact": o jogador interagiu com a Lia; ela olha para ele e fala.
//
// e.SourceId = o jogador, e.TargetId = a companheira; os dados trazem "item" e "sneaking", que entram na
// descrição do que aconteceu — o modelo decide a fala.

[OnEvent("companion.interact")]
public sealed class AoInteragir : IEventHandler
{
    public async Task HandleAsync(ScriptContext ctx, GameEvent e)
    {
        if (!ctx.Session.Capabilities.Has(CapabilityNames.CompanionControl) || string.IsNullOrEmpty(e.TargetId))
        {
            return;
        }

        var ct = ctx.CancellationToken;
        var item = e.GetString("item");
        var agachado = e.GetBool("sneaking") ?? false;
        var aconteceu = "O jogador veio falar com você"
                        + (agachado ? ", agachado" : "")
                        + (string.IsNullOrEmpty(item) ? "." : $", segurando {item}.");
        try
        {
            if (!string.IsNullOrEmpty(e.SourceId))
            {
                await ctx.Session.Companions.LookAtEntityAsync(e.TargetId, e.SourceId, ct);
            }

            await Lia.FalarAsync(ctx, e.TargetId, aconteceu, ct);
        }
        catch (ModBridgeException ex)
        {
            ctx.Log.Warn($"a Lia não conseguiu responder: {ex.Message}");
        }
    }
}
