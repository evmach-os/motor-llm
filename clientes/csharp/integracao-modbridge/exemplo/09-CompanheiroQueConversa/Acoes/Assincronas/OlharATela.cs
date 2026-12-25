// OlharATela — ação assíncrona "olhar-a-tela": a Lia comenta o que está na tela do jogo.
//
// Pega um quadro da captura do bridge (media.screen, sob demanda e pequeno) e pergunta ao motor-llm. Serve nos
// jogos em que a tela é o único jeito de ler o estado. Sem captura ou sem o motor, só avisa no log.

[Action("olhar-a-tela", Description = "A Lia olha a tela do jogo e comenta o que vê (precisa do motor-llm e de media.screen).")]
public sealed class OlharATela : IAsyncAction
{
    public async Task RunAsync(ScriptContext ctx, ActionArgs args, CancellationToken ct)
    {
        var lia = await Lia.AcharAsync(ctx, ct);
        if (lia is null || !ctx.Session.Capabilities.Has(CapabilityNames.MediaScreen))
        {
            ctx.Log.Warn("sem a Lia ou sem captura de tela (media.screen) nesta sessão.");
            return;
        }

        if (!await ctx.Llm().CheckAsync(ct))
        {
            ctx.Log.Warn("motor-llm fora do ar: a Lia não consegue olhar a tela.");
            return;
        }

        var media = ctx.Client.Media;
        var status = await media.GetStatusAsync(ct);
        if (!status.ScreenActive)
        {
            status = await media.StartScreenCaptureAsync(ctx.Session, maxWidth: 640, maxHeight: 360, onDemand: true, ct: ct);
        }

        await media.CaptureFrameAsync(TimeSpan.FromSeconds(2), ct);
        using var leitor = media.OpenFrameReader(status);
        if (!leitor.TryReadLatest(out var quadro))
        {
            ctx.Log.Warn("a captura não entregou quadro.");
            return;
        }

        var visto = await ctx.Llm().DescribeImageAsync(
            quadro.ToLlmImage(tokenBudget: 140),
            "Você é Lia, companheira do jogador. Comente em uma frase curta o que está acontecendo nesta tela do jogo.",
            ct: ct);
        await ctx.Session.Companions.SayAsync(lia, visto, ct: ct);
    }
}
