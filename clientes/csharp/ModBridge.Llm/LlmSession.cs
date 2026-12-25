using System.Runtime.CompilerServices;
using System.Threading.Channels;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Uma conversa que mora no motor: o histórico e o contexto já processado ficam lá, então cada pergunta
/// manda (e paga) só o que é novo. Pedidos da mesma sessão saem um de cada vez, na ordem.
/// </summary>
public sealed class LlmSession
{
    private readonly MotorLlmClient _cliente;
    private readonly SemaphoreSlim _vez = new(1, 1);
    private string _system;
    private LlmParams? _padrao;
    private LlmLiveOptions? _aoVivo;
    private int _abertaNoCanal = -1;
    private string _ferramentasAbertas = "";

    internal LlmSession(MotorLlmClient cliente, string nome, string system, LlmParams? padrao, LlmLiveOptions? aoVivo)
    {
        _cliente = cliente;
        Name = nome;
        _system = system;
        _padrao = padrao;
        _aoVivo = aoVivo;
    }

    /// <summary>O nome da sessão no motor (aparece na tela Conexões).</summary>
    public string Name { get; }

    /// <summary>O system em vigor (o da última chamada a <c>Session</c>).</summary>
    public string System => _system;

    internal LlmLiveOptions? Live => _aoVivo;

    internal MotorLlmClient Client => _cliente;

    /// <summary>System, parâmetros ou ao vivo mudaram (outra versão do script): reabre no próximo pedido.</summary>
    internal void Atualizar(string system, LlmParams? padrao, LlmLiveOptions? aoVivo = null)
    {
        if (system != _system || padrao != _padrao || (aoVivo is not null && aoVivo != _aoVivo))
        {
            (_system, _padrao) = (system, padrao);
            if (aoVivo is not null) _aoVivo = aoVivo;
            _abertaNoCanal = -1;
        }
    }

    /// <summary>Garante a sessão aberta neste canal (com o histórico, se o motor ainda a tem) e as ferramentas declaradas.</summary>
    internal async Task<Canal> AbrirAsync(LlmToolbox? ferramentas, CancellationToken ct)
    {
        var canal = await _cliente.CanalAsync(ct).ConfigureAwait(false);
        var assinatura = ferramentas?.Signature() ?? _ferramentasAbertas;
        if (_abertaNoCanal == canal.Geracao && assinatura == _ferramentasAbertas) return canal;
        var id = _cliente.NovoId("abrir");
        var pedido = new AbrirSessao
        {
            PedidoId = id,
            SessaoId = Name,
            Modelo = _cliente.Options.Model,
            System = _system,
            Reaproveitar = true,
            Parametros = Conversao.Parametros(_padrao),
            FerramentasInternas = LlmInternalTools.ToProto(_padrao?.InternalTools), // padrão da sessão; null = o do motor
        };
        if (ferramentas is not null) pedido.Ferramentas.AddRange(ferramentas.Declarations());
        if (_aoVivo is { } v)
        {
            pedido.AoVivo = new AoVivo
            {
                MaxQuadros = (uint)v.MaxFrames,
                TokensPorQuadro = (uint)v.TokensPerFrame,
                DescartarSeOcupado = v.DropWhenBusy,
                GerarACadaMs = (uint)(v.AutoAskEvery?.TotalMilliseconds ?? 0),
                Pergunta = v.AutoQuestion,
            };
        }
        await canal.PedirAsync(id, new DoCliente { AbrirSessao = pedido }, DoMotor.ConteudoOneofCase.SessaoAberta, ct).ConfigureAwait(false);
        (_abertaNoCanal, _ferramentasAbertas) = (canal.Geracao, assinatura);
        return canal;
    }

    /// <summary>
    /// Uma pergunta em streaming: cada pedaço do texto assim que sai (e cada ferramenta interna usada, em
    /// <see cref="LlmDelta.ToolUse"/>); o último traz a resposta inteira.
    /// </summary>
    public IAsyncEnumerable<LlmDelta> StreamAsync(string text, LlmParams? parameters = null, IReadOnlyList<LlmImage>? images = null, CancellationToken ct = default)
    {
        var partes = new List<Parte>();
        foreach (var i in images ?? []) partes.Add(i.ToPart());
        partes.Add(new Parte { Texto = text });
        return GerarAsync(partes, parameters, "", null, ct);
    }

    /// <summary>Uma pergunta; a resposta inteira (texto, raciocínio, métricas, ferramentas pedidas e as internas usadas).</summary>
    public Task<LlmReply> SendAsync(string text, LlmParams? parameters = null, IReadOnlyList<LlmImage>? images = null, CancellationToken ct = default) =>
        Final(StreamAsync(text, parameters, images, ct));

    /// <summary>Uma pergunta; só o texto da resposta.</summary>
    public async Task<string> AskAsync(string text, LlmParams? parameters = null, CancellationToken ct = default) =>
        (await SendAsync(text, parameters, ct: ct).ConfigureAwait(false)).Text;

    /// <summary>Pergunta sobre uma imagem (ela fica na conversa: dá para perguntar mais sobre ela depois).</summary>
    public async Task<string> AskAboutImageAsync(LlmImage image, string question, LlmParams? parameters = null, CancellationToken ct = default) =>
        (await SendAsync(question, parameters, [image], ct).ConfigureAwait(false)).Text;

    /// <summary>A resposta como <typeparamref name="T"/> (JSON válido no esquema do tipo, garantido pelo motor).</summary>
    public async Task<T> AskJsonAsync<T>(string text, LlmParams? parameters = null, CancellationToken ct = default)
    {
        var partes = new List<Parte> { new() { Texto = text } };
        var r = await Final(GerarAsync(partes, parameters, LlmJson.SchemaFor<T>(), null, ct)).ConfigureAwait(false);
        return LlmJson.Parse<T>(r.Text);
    }

    /// <summary>
    /// Uma pergunta em que o modelo pode usar as <paramref name="tools"/>: cada chamada que ele pede é executada
    /// aqui e o resultado volta para ele, até a resposta final (ou <see cref="LlmOptions.MaxToolRounds"/>).
    /// As ferramentas internas do motor (<see cref="LlmParams.InternalTools"/>) valem junto; as usadas em todas
    /// as rodadas vêm em <see cref="LlmReply.ToolUses"/>.
    /// </summary>
    public async Task<LlmReply> AskWithToolsAsync(string text, LlmToolbox tools, LlmParams? parameters = null, CancellationToken ct = default)
    {
        var partes = new List<Parte> { new() { Texto = text } };
        var r = await Final(GerarAsync(partes, parameters, "", tools, ct)).ConfigureAwait(false);
        var usos = new List<LlmToolUse>(r.ToolUses);
        for (var rodada = 0; r.FinishReason == "ferramenta" && rodada < _cliente.Options.MaxToolRounds; rodada++)
        {
            var resultados = new List<Parte>();
            foreach (var c in r.ToolCalls)
            {
                var conteudo = await tools.InvokeAsync(c, ct).ConfigureAwait(false);
                resultados.Add(new Parte { ResultadoFerramenta = new ResultadoFerramenta { ChamadaId = c.Id, Nome = c.Name, Conteudo = conteudo } });
            }
            r = await Final(GerarAsync(resultados, parameters, "", tools, ct)).ConfigureAwait(false);
            usos.AddRange(r.ToolUses);
        }
        return usos.Count == r.ToolUses.Count ? r : r with { ToolUses = usos };
    }

    /// <summary>Esquece a conversa no motor (a próxima pergunta começa do zero, só com o system).</summary>
    public async Task CloseAsync(CancellationToken ct = default)
    {
        _cliente.Remover(Name);
        _abertaNoCanal = -1;
        try
        {
            var canal = await _cliente.CanalAsync(ct).ConfigureAwait(false);
            await canal.EnviarAsync(new DoCliente { FecharSessao = new FecharSessao { SessaoId = Name } }, ct).ConfigureAwait(false);
        }
        catch (LlmUnavailableException)
        {
            // sem motor, não há o que fechar
        }
    }

    private static async Task<LlmReply> Final(IAsyncEnumerable<LlmDelta> fluxo)
    {
        await foreach (var d in fluxo.ConfigureAwait(false))
        {
            if (d.Final is not null) return d.Final;
        }
        throw new LlmUnavailableException("O motor encerrou o pedido sem resposta.");
    }

    private async IAsyncEnumerable<LlmDelta> GerarAsync(List<Parte> partes, LlmParams? parametros, string esquema, LlmToolbox? ferramentas, [EnumeratorCancellation] CancellationToken ct)
    {
        await _vez.WaitAsync(ct).ConfigureAwait(false);
        try
        {
            // a sessão pode ter expirado no motor (ou ele reiniciou): reabre e tenta de novo, uma vez
            for (var tentativa = 0; ; tentativa++)
            {
                var canal = await AbrirAsync(ferramentas, ct).ConfigureAwait(false);
                var id = _cliente.NovoId("gerar");
                var leitor = canal.Registrar(id);
                var pedido = new Gerar
                {
                    PedidoId = id,
                    SessaoId = Name,
                    Parametros = Conversao.Parametros(parametros, esquema),
                    FerramentasInternas = LlmInternalTools.ToProto(parametros?.InternalTools), // null = o da sessão
                };
                pedido.Partes.AddRange(partes);
                var terminou = false;
                // cancelar a chamada cancela a geração no motor
                await using var reg = ct.Register(() =>
                {
                    if (!terminou) _ = canal.EnviarAsync(new DoCliente { Cancelar = new Cancelar { PedidoId = id } }, CancellationToken.None);
                }).ConfigureAwait(false);
                var expirou = false;
                try
                {
                    await canal.EnviarAsync(new DoCliente { Gerar = pedido }, ct).ConfigureAwait(false);
                    while (true)
                    {
                        DoMotor m;
                        try
                        {
                            m = await leitor.ReadAsync(ct).ConfigureAwait(false);
                        }
                        catch (ChannelClosedException e) when (e.InnerException is LlmException l)
                        {
                            throw l;
                        }
                        if (m.ConteudoCase == DoMotor.ConteudoOneofCase.Delta)
                        {
                            yield return new LlmDelta(m.Delta.Texto, m.Delta.Pensamento);
                        }
                        else if (m.ConteudoCase == DoMotor.ConteudoOneofCase.UsoFerramenta)
                        {
                            yield return new LlmDelta("", false) { ToolUse = LlmToolUse.From(m.UsoFerramenta) };
                        }
                        else if (m.ConteudoCase == DoMotor.ConteudoOneofCase.Fim)
                        {
                            terminou = true;
                            yield return new LlmDelta("", false, LlmReply.From(m.Fim));
                            yield break;
                        }
                        else if (m.ConteudoCase == DoMotor.ConteudoOneofCase.Erro)
                        {
                            terminou = true;
                            if (m.Erro.Codigo == CodigoErro.SessaoInexistente && tentativa == 0)
                            {
                                _abertaNoCanal = -1;
                                expirou = true;
                                break;
                            }
                            throw LlmException.From(m.Erro);
                        }
                    }
                }
                finally
                {
                    canal.Esquecer(id);
                }
                if (!expirou) yield break;
            }
        }
        finally
        {
            _vez.Release();
        }
    }
}
