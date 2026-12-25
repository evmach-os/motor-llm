// Verificação da biblioteca ModBridge.Llm contra o motor-llm rodando (EvMachMotorLLM.exe aberto, com o Gemma 4).
// Cada linha: OK/FALHOU/PULADO, o que foi testado e o que veio. Código de saída ≠ 0 se algo falhar (PULADO não
// é falha: é o que depende de uma configuração do motor que está desligada).
using System.Diagnostics;
using System.Globalization;
using ModBridge.Llm;

var falhas = 0;
var pulados = 0;
void Registrar(string nome, bool ok, string detalhe)
{
    Console.WriteLine($"{(ok ? "OK    " : "FALHOU")} {nome} — {detalhe}");
    if (!ok) falhas++;
}
void Pular(string nome, string motivo)
{
    Console.WriteLine($"PULADO {nome} — {motivo}");
    pulados++;
}
async Task Passo(string nome, Func<Task<(bool, string)>> f)
{
    try
    {
        var (ok, d) = await f();
        Registrar(nome, ok, d);
    }
    catch (Exception e)
    {
        Registrar(nome, false, $"{e.GetType().Name}: {e.Message}");
    }
}

// quadro BGRA de uma cor só, como o Frame da memória compartilhada do modbridge (stride = largura × 4)
static LlmImage Quadro(byte r, byte g, byte b, int w = 320, int h = 240)
{
    var px = new byte[w * h * 4];
    for (var i = 0; i < px.Length; i += 4) (px[i], px[i + 1], px[i + 2], px[i + 3]) = (b, g, r, 255);
    return LlmImage.FromBgra(px, w, h, w * 4);
}

// as ferramentas internas que o motor usou numa resposta, para o detalhe da linha
static string Usos(LlmReply r) => r.ToolUses.Count == 0
    ? "nenhum"
    : string.Join("; ", r.ToolUses.Select(u => $"{u.Name}({u.ArgumentsJson}) → {u.Result}{(u.IsError ? " [erro]" : "")} em {u.DurationMs:0} ms"));

var raiz = AppContext.BaseDirectory;
while (!File.Exists(Path.Combine(raiz, "PROTOTIPO.md")) && Directory.GetParent(raiz) is { } pai) raiz = pai.FullName;
var casa = Path.Combine(raiz, "ferramentas", "amostras", "casa.png");
var llm = MotorLlmClient.Shared;

await Passo("motor no ar", async () =>
{
    var ok = await llm.CheckAsync();
    var modelos = ok ? await llm.ListModelsAsync() : [];
    var padrao = modelos.FirstOrDefault(m => m.IsDefault);
    return (ok && padrao is not null, $"{llm.Address} · padrão {padrao?.Name} ({padrao?.State}, {padrao?.Device}) · imagem {padrao?.Image} · json {padrao?.Json} · ferramentas {padrao?.Tools}");
});

await Passo("motor fora do ar é rápido e claro", async () =>
{
    await using var ausente = MotorLlmClient.Create(LlmAddress.Pipe("motor-llm-nao-existe"), new LlmOptions { ConnectTimeout = TimeSpan.FromMilliseconds(500) });
    var t = Stopwatch.StartNew();
    var disponivel = await ausente.CheckAsync();
    try
    {
        await ausente.AskAsync("oi");
        return (false, "não lançou");
    }
    catch (LlmUnavailableException e)
    {
        return (!disponivel && t.Elapsed < TimeSpan.FromSeconds(3), $"CheckAsync = {disponivel} · {t.ElapsedMilliseconds} ms · \"{e.Message}\"");
    }
});

await Passo("porta TCP fechada também falha rápido", async () =>
{
    await using var ausente = MotorLlmClient.Create(LlmAddress.Tcp("127.0.0.1", 47959));
    var t = Stopwatch.StartNew();
    var disponivel = await ausente.CheckAsync();
    return (!disponivel && t.Elapsed < TimeSpan.FromSeconds(3), $"CheckAsync = {disponivel} · {t.ElapsedMilliseconds} ms");
});

await Passo("pergunta avulsa em streaming", async () =>
{
    var t = Stopwatch.StartNew();
    double primeiro = 0;
    var pedacos = 0;
    LlmReply? fim = null;
    await foreach (var d in llm.StreamAsync("Qual é a capital do Brasil? Responda numa frase.", parameters: new LlmParams { Temperature = 0 }))
    {
        if (d.Text.Length > 0 && pedacos++ == 0) primeiro = t.Elapsed.TotalMilliseconds;
        fim ??= d.Final;
    }
    var tudo = t.Elapsed.TotalMilliseconds;
    var completa = fim?.Metrics.TimeToCompleteMs ?? 0;
    // o motor conta da chegada do pedido ao fim da resposta: cabe no que o cliente esperou
    var ok = fim?.Text.Contains("Brasília") == true && completa > fim.Metrics.TimeToFirstTokenMs && completa <= tudo + 1;
    return (ok, $"\"{fim?.Text}\" · {pedacos} pedaços · 1º em {primeiro:0} ms · resposta completa em {completa:0} ms no motor ({tudo:0} ms no cliente) · {fim?.Metrics.DecodeTokensPerSecond:0} tok/s");
});

await Passo("sessão com nome (2º turno reaproveita o contexto)", async () =>
{
    var s = llm.Session("teste-cs", system: "Você é o guarda do castelo. Responda em uma frase curta.", defaults: new LlmParams { Temperature = 0, MaxTokens = 60 });
    var r1 = await s.SendAsync("Quem está aí?");
    var r2 = await s.SendAsync("E o que você está guardando?");
    var mesma = llm.Session("teste-cs", system: "Você é o guarda do castelo. Responda em uma frase curta.", defaults: new LlmParams { Temperature = 0, MaxTokens = 60 });
    await s.CloseAsync();
    return (r2.Metrics.ReusedTokens > 10 && ReferenceEquals(s, mesma),
        $"\"{r1.Text}\" / \"{r2.Text}\" · 2º turno: {r2.Metrics.ReusedTokens} de {r2.Metrics.PromptTokens} tokens reaproveitados, 1º token em {r2.Metrics.TimeToFirstTokenMs:0} ms");
});

await Passo("JSON tipado (record + enum)", async () =>
{
    var d = await llm.AskJsonAsync<Decisao>("Você é um guarda e um estranho se aproxima do portão à noite. O que você faz?", parameters: new LlmParams { Temperature = 0.8f, Seed = 3 });
    return (Enum.IsDefined(d.Acao) && d.Fala.Length > 0, $"{d} · esquema {LlmJson.SchemaFor<Decisao>()}");
});

await Passo("imagem (PNG)", async () =>
{
    var t = Stopwatch.StartNew();
    var r = await llm.DescribeImageAsync(LlmImage.FromFile(casa), parameters: new LlmParams { Temperature = 0 });
    return (r.Contains("casa", StringComparison.OrdinalIgnoreCase), $"\"{r}\" · {t.ElapsedMilliseconds} ms");
});

await Passo("quadro BGRA cru (como o Frame do modbridge)", async () =>
{
    var r = await llm.DescribeImageAsync(Quadro(220, 30, 30), "Qual é a cor da imagem? Uma palavra.", parameters: new LlmParams { Temperature = 0 });
    return (r.Contains("vermelh", StringComparison.OrdinalIgnoreCase), $"\"{r}\"");
});

await Passo("ao vivo: janela de quadros e pergunta", async () =>
{
    var tela = llm.Live("teste-cs-tela", new LlmLiveOptions { MaxFrames = 2, DropWhenBusy = false }, defaults: new LlmParams { Temperature = 0, MaxTokens = 12 });
    var tempos = new List<long>();
    foreach (var (cor, i) in new[] { (220, 30, 30), (30, 180, 50), (30, 50, 220) }.Select((c, i) => (c, i)))
    {
        var t = Stopwatch.StartNew();
        await tela.PushFrameAsync(Quadro((byte)cor.Item1, (byte)cor.Item2, (byte)cor.Item3), TimeSpan.FromSeconds(i));
        tempos.Add(t.ElapsedMilliseconds);
    }
    var r = await tela.AskAsync("Qual é a cor do último quadro? Uma palavra.");
    await tela.CloseAsync();
    return (r.Contains("azul", StringComparison.OrdinalIgnoreCase), $"\"{r}\" · quadros em {string.Join("/", tempos)} ms");
});

await Passo("ao vivo: pergunta automática", async () =>
{
    var tela = llm.Live("teste-cs-auto", new LlmLiveOptions { MaxFrames = 2, AutoAskEvery = TimeSpan.FromMilliseconds(400), AutoQuestion = "Qual é a cor do último quadro? Uma palavra." },
        defaults: new LlmParams { Temperature = 0, MaxTokens = 12 });
    await tela.PushFrameAsync(Quadro(240, 220, 30));
    using var prazo = new CancellationTokenSource(TimeSpan.FromSeconds(30));
    LlmReply? primeira = null;
    await foreach (var r in tela.ReadAutoAnswersAsync(prazo.Token))
    {
        primeira = r;
        break;
    }
    await tela.CloseAsync();
    return (primeira?.Text.Contains("amarel", StringComparison.OrdinalIgnoreCase) == true, $"\"{primeira?.Text}\"");
});

await Passo("ferramentas tipadas (o modelo chama, a biblioteca executa e devolve)", async () =>
{
    var chamadas = new List<string>();
    var caixa = new LlmToolbox()
        .Add<ClimaArgs>("clima", "Consulta o tempo agora numa cidade.", a =>
        {
            chamadas.Add(a.Cidade);
            return $$"""{"temperatura_c": 29, "condicao": "sol", "cidade": "{{a.Cidade}}"}""";
        });
    // sem as internas: com o motor no modo "padrao", a busca_web concorreria com o "clima" deste teste
    var agente = llm.Session("teste-cs-agente", defaults: new LlmParams { Temperature = 0, MaxTokens = 80, InternalTools = LlmInternalTools.None });
    var r = await agente.AskWithToolsAsync("Como está o tempo em Recife agora?", caixa);
    await agente.CloseAsync();
    return (r.Text.Contains("29") && chamadas.Any(c => c.Contains("Recife")), $"clima({string.Join(", ", chamadas)}) → \"{r.Text}\"");
});

// ferramentas INTERNAS (o próprio motor executa): dependem do modo na configuração do motor
LlmInternalToolsInfo? internas = null;
await Passo("ferramentas internas: modo e lista", async () =>
{
    var info = await llm.GetInternalToolsAsync();
    internas = info;
    var modoConhecido = info.Mode is LlmInternalTools.ModeDisabled or LlmInternalTools.ModeOnDemand or LlmInternalTools.ModeDefault;
    var todas = LlmInternalTools.All.All(n => info.Tools.Any(f => f.Name == n));
    var lista = string.Join(", ", info.Tools.Select(f => $"{f.Name} {(f.Enabled ? "ligada" : "desligada")}"));
    return (modoConhecido && todas, $"modo {info.Mode} · {(lista.Length > 0 ? lista : "lista vazia (motor sem ferramentas internas?)")}");
});

if (internas is null)
{
    Pular("ferramentas internas: calculadora e calendário", "a lista não veio (ver a falha acima)");
}
else if (internas.IsDisabled)
{
    Pular("ferramentas internas: calculadora e calendário",
        "modo \"desativado\" na configuração do motor (ligue as ferramentas internas, sob demanda ou por padrão, para testar)");
}
else
{
    var info = internas;
    if (!info.IsAvailable(LlmInternalTools.Calculator))
    {
        Pular("ferramenta interna: calculadora", "desligada na configuração do motor");
    }
    else
    {
        await Passo("ferramenta interna: calculadora (pergunta avulsa, InternalTools = [calculadora])", async () =>
        {
            var noFluxo = new List<string>();
            LlmReply? fim = null;
            await foreach (var d in llm.StreamAsync("Quanto é 1234 * 5678? Responda só o número.",
                               parameters: new LlmParams { Temperature = 0, InternalTools = [LlmInternalTools.Calculator] }))
            {
                if (d.ToolUse is { } u) noFluxo.Add(u.Name);
                fim ??= d.Final;
            }
            if (fim is null) return (false, "o motor não mandou o fim");
            // o modelo pode escrever 7.006.652 ou 7 006 652: compara sem os separadores de milhar
            var semSeparador = new string(fim.Text.Where(c => c is not ('.' or ',') && !char.IsWhiteSpace(c)).ToArray());
            var usou = fim.ToolUses.Any(u => u.Name == LlmInternalTools.Calculator && !u.IsError);
            return (semSeparador.Contains("7006652") && usou && noFluxo.Contains(LlmInternalTools.Calculator),
                $"\"{fim.Text}\" · usos: {Usos(fim)} · no streaming: {(noFluxo.Count > 0 ? string.Join(", ", noFluxo) : "nenhum")}");
        });
    }

    if (!info.IsAvailable(LlmInternalTools.Calendar))
    {
        Pular("ferramenta interna: calendário", "desligada na configuração do motor");
    }
    else
    {
        var hoje = CultureInfo.GetCultureInfo("pt-BR").DateTimeFormat.GetDayName(DateTime.Now.DayOfWeek);
        var agenda = llm.Session("teste-cs-calendario", defaults: new LlmParams { Temperature = 0, MaxTokens = 60, InternalTools = [LlmInternalTools.Calendar] });
        await Passo("ferramenta interna: calendário (padrão da sessão, InternalTools = [calendario])", async () =>
        {
            var r = await agenda.SendAsync("Que dia da semana é hoje? Responda só o dia.");
            var usou = r.ToolUses.Any(u => u.Name == LlmInternalTools.Calendar && !u.IsError);
            return (usou, $"\"{r.Text}\" (hoje é {hoje}) · usos: {Usos(r)}");
        });
        await Passo("ferramentas internas: lista vazia no pedido = nenhuma (vence o padrão da sessão)", async () =>
        {
            var r = await agenda.SendAsync("E que data vai ser daqui a 45 dias? Responda só a data.", new LlmParams { InternalTools = LlmInternalTools.None });
            return (r.ToolUses.Count == 0, $"\"{r.Text}\" · usos: {Usos(r)}");
        });
        await agenda.CloseAsync();
    }
}

await Passo("cancelar no meio libera a sessão", async () =>
{
    var s = llm.Session("teste-cs-cancelar", defaults: new LlmParams { Temperature = 0, MaxTokens = 400 });
    using var cts = new CancellationTokenSource();
    var pedacos = 0;
    var cancelou = false;
    try
    {
        await foreach (var d in s.StreamAsync("Escreva uma história longa sobre um dragão.", ct: cts.Token))
        {
            if (++pedacos == 5) await cts.CancelAsync();
        }
    }
    catch (OperationCanceledException)
    {
        cancelou = true;
    }
    var t = Stopwatch.StartNew();
    var depois = await s.AskAsync("Diga só: pronto.", new LlmParams { MaxTokens = 8 });
    await s.CloseAsync();
    return (cancelou && depois.Length > 0, $"cancelou após {pedacos} pedaços · a próxima saiu em {t.ElapsedMilliseconds} ms: \"{depois}\"");
});

await Passo("duas sessões ao mesmo tempo (fila do modelo)", async () =>
{
    var a = llm.Session("teste-cs-a", defaults: new LlmParams { Temperature = 0, MaxTokens = 30 });
    var b = llm.Session("teste-cs-b", defaults: new LlmParams { Temperature = 0, MaxTokens = 30 });
    var r = await Task.WhenAll(a.AskAsync("Diga um número de 1 a 5."), b.AskAsync("Diga uma cor."));
    await Task.WhenAll(a.CloseAsync(), b.CloseAsync());
    return (r.All(x => x.Length > 0), $"\"{r[0]}\" · \"{r[1]}\"");
});

// opcional (TESTE_RECONEXAO=1): o motor fecha e reabre com o "jogo" rodando — a mesma sessão volta a responder
if (Environment.GetEnvironmentVariable("TESTE_RECONEXAO") == "1")
{
    await Passo("motor fecha e reabre: a sessão volta sozinha", async () =>
    {
        var exe = Path.Combine(raiz, "portable", "EvMachMotorLLM.exe");
        var porta = File.ReadAllText(Path.Combine(raiz, "portable", "dados", "motor-llm.instancia.porta")).Trim();
        var s = llm.Session("teste-cs-reconexao", system: "Responda em uma palavra.", defaults: new LlmParams { Temperature = 0, MaxTokens = 8 });
        var antes = await s.AskAsync("Diga: um.");
        using (var http = new HttpClient()) await http.PostAsync($"http://127.0.0.1:{porta}/api/janela/sair", null);
        for (var i = 0; i < 40 && Process.GetProcessesByName("EvMachMotorLLM").Length > 0; i++) await Task.Delay(250);
        string fechado;
        try
        {
            await s.AskAsync("Diga: dois.");
            fechado = "não lançou";
        }
        catch (LlmUnavailableException e)
        {
            fechado = $"LlmUnavailableException (\"{e.Message}\")";
        }
        Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true });
        var t = Stopwatch.StartNew();
        string depois = "";
        while (t.Elapsed < TimeSpan.FromSeconds(120))
        {
            try
            {
                depois = await s.AskAsync("Diga: três.");
                break;
            }
            catch (LlmException)
            {
                await Task.Delay(1000);
            }
        }
        return (fechado.StartsWith("LlmUnavailable") && depois.Length > 0, $"antes \"{antes}\" · fechado: {fechado} · reaberto em {t.Elapsed.TotalSeconds:0} s: \"{depois}\"");
    });
}

// modelos online: só LÊ o estado (nunca aceita o consentimento por conta própria, nem gasta crédito)
await Passo("modelos online: estado e bloqueio sem consentimento", async () =>
{
    var st = await llm.GetOnlineStatusAsync();
    if (!st.Supported) return (true, "motor sem modelos online (protocolo < 3)");
    var comChave = string.Join(", ", st.Providers.Where(p => p.HasKey).Select(p => p.Id));
    var aceito = st.Consent.Accepted ? $"aceito em {st.Consent.AcceptedAt:g} ({st.Consent.AcceptedBy})" : "não aceito";
    var detalhe = $"consentimento {aceito} · texto v{st.Consent.TextVersion} · com chave: {(comChave.Length > 0 ? comChave : "nenhum")}";
    if (st.Consent.Accepted) return (st.Consent.Text.Length > 0, detalhe);
    // sem consentimento: nenhum online na lista, e o padrão é local (a reserva, se o padrão era online)
    var lista = await llm.ListModelsAsync();
    return (!lista.Any(m => m.IsOnline) && lista.Any(m => m.IsDefault && !m.IsOnline) && st.Consent.Text.Length > 0, detalhe);
});

// ─── protocolo 8 ───────────────────────────────────────────────────────────────────────────────

await Passo("histórico com chamada de ferramenta", async () =>
{
    var c = new LlmToolCall("c1", "clima", "{\"cidade\":\"Natal\"}");
    LlmMessage[] conversa = [LlmMessage.User("Como está o tempo em Natal?"), LlmMessage.Assistant("", c), LlmMessage.ToolResult(c, "29 °C, sol forte")];
    LlmReply? r = null;
    var clima = new LlmToolbox().Add<ClimaArgs>("clima", "O tempo agora numa cidade.", _ => "");
    await foreach (var d in llm.StreamHistoryAsync(conversa, tools: clima, parameters: new LlmParams { Temperature = 0, MaxTokens = 60 })) r = d.Final ?? r;
    return (r?.Text.Contains("29") == true, $"\"{r?.Text}\"");
});

// só LÊ e confere a recusa: nunca aceita uma licença nem baixa nada
await Passo("baixar: a lista, e a recusa sem o aceite da licença", async () =>
{
    var l = await llm.ListDownloadsAsync();
    if (l.Models.Count == 0) return (false, "lista vazia (motor anterior ao protocolo 8?)");
    var pede = l.Models.FirstOrDefault(m => m.NeedsLicense && !m.IsReady);
    var detalhe = $"{l.Models.Count} modelos, {l.Models.Count(m => m.IsReady)} prontos, {l.FreeDiskBytes >> 30} GB livres";
    if (pede is null) return (true, $"{detalhe} · nenhum pede aceite agora");
    try
    {
        await llm.DownloadModelAsync(pede.Function, pede.Id);
        return (false, $"{pede.Id} começou sem aceite");
    }
    catch (LlmException e)
    {
        return (e.Reason == "licenca_nao_aceita", $"{detalhe} · {pede.Id}: {e.Reason}");
    }
});

await Passo("reserva de memória: atendida e solta", async () =>
{
    var t = Stopwatch.StartNew();
    await using var r = await llm.ReserveMemoryAsync(vramBytes: 0, ramBytes: 64L << 20);
    using var prazo = new CancellationTokenSource(TimeSpan.FromSeconds(20));
    var e = await r.WaitGrantedAsync(prazo.Token);
    return (e.IsGranted && r.IsActive, $"em {t.ElapsedMilliseconds} ms · {e.FreeRam >> 30} GB de RAM livres");
});

await Passo("vozes salvas com a procedência", async () =>
{
    var vozes = await llm.ListVoicesAsync();
    // com gravação, a origem e a licença são obrigatórias na tela
    var ok = vozes.All(v => v.Emotions.Count == 0 || (v.Origins.Count > 0 && v.Licenses.Count > 0));
    return (ok, vozes.Count == 0 ? "nenhuma voz salva" : string.Join("; ", vozes.Select(v => $"{v.Name}: {string.Join(", ", v.Licenses)}, autorizada {v.IsAuthorized}, sintética {v.IsSynthetic?.ToString() ?? "não dito"}")));
});

var sons = await llm.ListSoundModelsAsync();
if (sons.FirstOrDefault(m => m is { Effects: true, IsReady: true }) is { } deEfeito)
{
    await Passo("efeito sonoro que repete", async () =>
    {
        var t = await llm.GenerateSoundAsync(new LlmSoundRequest(LlmSoundKind.Effect, "steady rain on a tin roof") { Seconds = 3, Loop = true, Seed = 7 });
        var wav = await llm.DownloadSoundAsync(t.Id, t.Files[0]);
        var esperado = 44 + (int)(t.Seconds * t.SampleRate) * t.Channels * 2;
        return (Math.Abs(wav.Length - esperado) <= 8, $"{deEfeito.Id} · {wav.Length} bytes · {t.SampleRate} Hz · {t.Channels} canal(is)");
    });
}
else Pular("efeito sonoro que repete", "nenhum modelo de efeitos baixado (tela Sons)");

var nota = pulados > 0 ? $" ({pulados} pulado(s): dependem da configuração do motor)" : "";
Console.WriteLine(falhas == 0 ? $"\ntudo OK{nota}" : $"\n{falhas} falha(s){nota}");
return falhas == 0 ? 0 : 1;

enum Acao { Atacar, Fugir, Conversar }

record Decisao(Acao Acao, string Fala);

record ClimaArgs(string Cidade);
