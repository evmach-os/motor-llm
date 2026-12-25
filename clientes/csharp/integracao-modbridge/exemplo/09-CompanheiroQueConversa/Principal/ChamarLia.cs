// ChamarLia — chama a companheira Lia e faz ela seguir o jogador; avisa se o motor-llm está no ar.
//
// Precisa de companion.spawn (e companion.control para seguir e falar). Depois de um hot reload, reaproveita a
// mesma Lia (o ID fica em ctx.State). Ao parar o projeto (não numa recarga), ela vai embora.

public sealed class ChamarLia : ModScript
{
    private const string SlotSeguir = "seguir";

    private string? _liaId;

    public override async Task OnStart(ScriptContext ctx)
    {
        var ct = ctx.CancellationToken;
        if (await ctx.Llm().CheckAsync(ct))
        {
            ctx.Log.Info($"motor-llm no ar ({ctx.Llm().Address}): a Lia conversa de verdade.");
        }
        else
        {
            ctx.Log.Warn("motor-llm fora do ar: a Lia responde frases prontas (abra o EvMachMotorLLM.exe para ela conversar).");
        }

        var caps = ctx.Session.Capabilities;
        if (!caps.Has(CapabilityNames.CompanionSpawn))
        {
            ctx.Log.Warn("a sessão não tem companion.spawn: não há companheira para chamar.");
            return;
        }

        var salvo = ctx.State.Get<string?>("lia", null);
        var existentes = await ctx.Session.Companions.ListAsync(ct);
        var lia = existentes.FirstOrDefault(c => c.Id == salvo) ?? existentes.FirstOrDefault(c => c.Name == Lia.Nome);
        lia ??= await ctx.Session.Companions.SpawnAsync(name: Lia.Nome, ct: ct);
        _liaId = lia.Id;
        ctx.State.Set("lia", lia.Id);

        if (caps.Has(CapabilityNames.CompanionControl))
        {
            ctx.Commands.Run(ctx.Commands.FollowPlayer(lia.Id, minDistance: 2, maxDistance: 8), SlotSeguir);
        }

        ctx.Log.Info("interaja com a Lia ou escreva no chat para conversar (no mock: Player.UseItem olhando para ela).");
    }

    public override async Task OnStop(ScriptContext ctx)
    {
        if (ctx.StopReason != ScriptStopReason.Shutdown || _liaId is null)
        {
            return;
        }

        try
        {
            await ctx.Session.Companions.DespawnAsync(_liaId, ctx.CancellationToken);
            ctx.State.Remove("lia");
        }
        catch (ModBridgeException ex)
        {
            ctx.Log.Warn($"a Lia não conseguiu ir embora: {ex.Message}");
        }
    }
}
