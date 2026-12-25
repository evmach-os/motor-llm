// As receitas do docs/INTEGRACAO_MODBRIDGE.md, compiladas contra o SDK real (só para conferir a API).
enum Acao { Atacar, Fugir, Conversar }
record Decisao(Acao Acao, string Fala);
record Destino(double X, double Y, double Z);

public static class Receitas
{
    public static async Task DecisaoAsync(ScriptContext ctx, GameEvent e, string guardaId, string item, CancellationToken ct)
    {
        var d = await ctx.Llm().AskJsonAsync<Decisao>(
            $"Você é o guarda. Um estranho com {item} se aproxima do portão à noite. O que você faz?", ct: ct);
        if (d.Acao == Acao.Atacar) await ctx.Session.Npcs.AttackAsync(guardaId, e.SourceId!, ct: ct);
        await ctx.Session.Npcs.SayAsync(guardaId, d.Fala, ct: ct);
    }

    public static async Task FerramentasAsync(ScriptContext ctx, string liaId, string mensagem, string posicao, CancellationToken ct)
    {
        var caixa = new LlmToolbox()
            .Add<Destino>("ir_para", "Anda até um ponto do mapa.", async (p, ct) =>
            {
                await ctx.Session.Companions.MoveToAsync(liaId, new Vec3 { X = p.X, Y = p.Y, Z = p.Z }, ct: ct);
                return "chegando";
            });
        var r = await ctx.Llm().Session($"lia-{liaId}", system: Lia.Persona)
            .AskWithToolsAsync($"O jogador disse: \"{mensagem}\". Você está em {posicao}.", caixa, ct: ct);
        await ctx.Session.Companions.SayAsync(liaId, r.Text, ct: ct);
    }

    public static async Task CompanheiroAsync(ScriptContext ctx, GameEvent e)
    {
        var ct = ctx.CancellationToken;
        if (!await ctx.Llm().CheckAsync(ct)) return;
        var lia = ctx.Llm().Session($"lia-{e.TargetId}", system: "Você é Lia, companheira do jogador. Uma frase curta.");
        var fala = await lia.AskAsync("O jogador veio falar com você.", ct: ct);
        await ctx.Session.Companions.SayAsync(e.TargetId!, fala, ct: ct);
    }

    public static async Task MetodosAsync(ScriptContext ctx, Frame frame, LlmImage imagem, CancellationToken ct)
    {
        await ctx.Llm().AskAsync("…", system: "…", ct: ct);
        await foreach (var d in ctx.Llm().StreamAsync("…", ct: ct)) { _ = d.Final; }
        var sessao = ctx.Llm().Session("nome-fixo", system: "…");
        await sessao.AskJsonAsync<Decisao>("…", ct: ct);
        await ctx.Llm().DescribeImageAsync(frame.ToLlmImage(140), "…", ct: ct);
        await sessao.AskAboutImageAsync(imagem, "…", ct: ct);
        var tela = ctx.Llm().Live("tela", new LlmLiveOptions { MaxFrames = 6, TokensPerFrame = 70 });
        await tela.PushFrameAsync(frame.ToLlmImage(), ct: ct);
        await tela.AskAsync("Tem inimigo na tela? Sim ou não.", ct: ct);
        await foreach (var r in tela.ReadAutoAnswersAsync(ct)) { _ = r.Text; break; }
        var detalhe = await sessao.SendAsync("…", ct: ct);
        _ = (detalhe.Metrics.TimeToFirstTokenMs, detalhe.Thinking, detalhe.FinishReason, LlmParams.Short, detalhe.ToolUses);
        _ = (await ctx.Llm().GetInternalToolsAsync(ct)).Mode;
        await ctx.Llm().AskAsync("…", parameters: new LlmParams { InternalTools = [LlmInternalTools.Calculator] }, ct: ct);
        await sessao.CloseAsync(ct);
    }

    public static async Task FerramentasInternasAsync(ScriptContext ctx, string mercadorId, string liaId, int ouro, int qtd, int preco, CancellationToken ct)
    {
        var internas = await ctx.Llm().GetInternalToolsAsync(ct);   // modo + cada uma (ligada ou não)
        if (internas.IsAvailable(LlmInternalTools.Calculator))
        {
            var r = await ctx.Llm().SendAsync($"O jogador tem {ouro} moedas e quer {qtd} poções de {preco} moedas. Quanto sobra?",
                parameters: new LlmParams { InternalTools = [LlmInternalTools.Calculator] }, ct: ct);
            await ctx.Session.Npcs.SayAsync(mercadorId, r.Text, ct: ct);
            foreach (var u in r.ToolUses) ctx.Log.Info($"{u.Name}({u.ArgumentsJson}) → {u.Result} em {u.DurationMs:0} ms");
        }

        // padrão da sessão: a Lia sabe a data; numa fala específica, nenhuma
        var lia = ctx.Llm().Session($"lia-{liaId}", system: Lia.Persona,
            defaults: LlmParams.Short with { InternalTools = [LlmInternalTools.Calendar] });
        await lia.AskAsync("O jogador perguntou quantos dias faltam para o Natal.", ct: ct);
        await lia.AskAsync("O jogador contou uma piada.", new LlmParams { InternalTools = LlmInternalTools.None }, ct);

        // no streaming, cada uso chega na hora (com Text vazio)
        await foreach (var d in ctx.Llm().StreamAsync("…", parameters: new LlmParams { InternalTools = [LlmInternalTools.Calculator, LlmInternalTools.Calendar] }, ct: ct))
        {
            if (d.ToolUse is { } u) ctx.Log.Info($"o motor usou {u.Name}{(u.IsError ? " (falhou)" : "")}");
        }
    }
}

[Action("observar", Description = "Empurra a tela para o motor a 2 quadros por segundo.", Concurrency = ActionConcurrency.Replace)]
public sealed class Observar : IAsyncAction
{
    public async Task RunAsync(ScriptContext ctx, ActionArgs args, CancellationToken ct)
    {
        var tela = ctx.Llm().Live("tela", new LlmLiveOptions { MaxFrames = 6, TokensPerFrame = 70 });
        var media = ctx.Client.Media;
        var status = await media.StartScreenCaptureAsync(ctx.Session, maxWidth: 640, maxHeight: 360, onDemand: true, ct: ct);
        using var leitor = media.OpenFrameReader(status);
        while (!ct.IsCancellationRequested)
        {
            await media.CaptureFrameAsync(TimeSpan.FromSeconds(1), ct);
            if (leitor.TryReadLatest(out var q)) await tela.PushFrameAsync(q.ToLlmImage(), ct: ct);
            await Task.Delay(500, ct);
        }
    }
}
