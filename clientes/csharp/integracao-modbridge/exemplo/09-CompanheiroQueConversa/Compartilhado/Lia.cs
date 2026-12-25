// Lia — a personagem e a fala dela.
//
// Com o motor-llm no ar, a fala vem do modelo, numa sessão com nome fixo por companheiro ("lia-<id>"): o motor
// guarda a conversa, então cada fala paga só o que é novo, e a sessão continua depois de um hot reload. Sem o
// motor (app fechado, ou outra máquina), ela responde uma frase pronta e o projeto segue normal.

public static class Lia
{
    public const string Nome = "Lia";

    public const string Persona =
        "Você é Lia, companheira de aventura do jogador num jogo. Fale em português, em no máximo duas frases curtas, "
        + "com bom humor e calor. Fale só a sua fala: sem aspas, sem narrar ações, sem emojis.";

    private static readonly string[] Prontas =
    [
        "Oi! Tô aqui com você.",
        "Bora continuar? Eu te sigo.",
        "Pode contar comigo.",
    ];

    /// <summary>A Lia fala sobre <paramref name="oQueAconteceu"/> (o modelo decide a fala; sem motor, uma pronta).</summary>
    public static async Task FalarAsync(ScriptContext ctx, string companheiroId, string oQueAconteceu, CancellationToken ct)
    {
        var fala = await GerarFalaAsync(ctx, companheiroId, oQueAconteceu, ct);
        await ctx.Session.Companions.SayAsync(companheiroId, fala, ct: ct);
    }

    private static async Task<string> GerarFalaAsync(ScriptContext ctx, string companheiroId, string oQueAconteceu, CancellationToken ct)
    {
        var llm = ctx.Llm();
        if (await llm.CheckAsync(ct))
        {
            try
            {
                var conversa = llm.Session($"lia-{companheiroId}", system: Persona, defaults: LlmParams.Short);
                var fala = (await conversa.AskAsync(oQueAconteceu, ct: ct)).Trim();
                if (fala.Length > 0)
                {
                    return fala;
                }
            }
            catch (LlmException ex)
            {
                ctx.Log.Warn($"motor-llm não respondeu ({ex.Message}); a Lia usa uma frase pronta.");
            }
        }

        var n = ctx.State.Increment("prontas");
        return Prontas[(int)((n - 1) % Prontas.Length)];
    }

    /// <summary>O companheiro "Lia" desta sessão, se houver.</summary>
    public static async Task<string?> AcharAsync(ScriptContext ctx, CancellationToken ct)
    {
        if (!ctx.Session.Capabilities.Has(CapabilityNames.CompanionControl))
        {
            return null;
        }

        var lista = await ctx.Session.Companions.ListAsync(ct);
        return lista.FirstOrDefault(c => c.Name == Nome)?.Id;
    }
}
