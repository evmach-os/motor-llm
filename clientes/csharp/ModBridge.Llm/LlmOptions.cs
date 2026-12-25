namespace ModBridge.Llm;

/// <summary>Opções da conexão com o motor.</summary>
public sealed class LlmOptions
{
    /// <summary>Nome deste programa (aparece na tela Conexões do motor).</summary>
    public string ClientName { get; set; } = "modbridge-host";

    /// <summary>Modelo usado quando o pedido não diz; vazio = o padrão do motor.</summary>
    public string Model { get; set; } = "";

    /// <summary>Quanto esperar o pipe/TCP aceitar a conexão.</summary>
    public TimeSpan ConnectTimeout { get; set; } = TimeSpan.FromSeconds(2);

    /// <summary>Por quanto tempo o resultado de <see cref="MotorLlmClient.CheckAsync"/> vale.</summary>
    public TimeSpan AvailabilityCacheFor { get; set; } = TimeSpan.FromSeconds(3);

    /// <summary>Rodadas máximas de ferramenta num <c>AskWithToolsAsync</c> (o modelo pede, o programa responde).</summary>
    public int MaxToolRounds { get; set; } = 5;

    internal LlmOptions Clone() => (LlmOptions)MemberwiseClone();
}

/// <summary>Parâmetros de geração; o que ficar nulo usa o padrão da sessão e depois o do motor.</summary>
public sealed record LlmParams
{
    /// <summary>Teto de tokens na resposta (o motor usa 256 se ninguém disser).</summary>
    public int? MaxTokens { get; init; }

    /// <summary>0 = sempre a resposta mais provável (reproduzível); 0,6–0,9 = variada.</summary>
    public float? Temperature { get; init; }

    /// <summary>Sorteia só entre os K tokens mais prováveis (0 = sem corte).</summary>
    public int? TopK { get; init; }

    /// <summary>Sorteia só entre os tokens que somam essa probabilidade (0 ou 1 = sem corte).</summary>
    public float? TopP { get; init; }

    /// <summary>Semente do sorteio: mesma semente e mesma pergunta = mesma resposta.</summary>
    public ulong? Seed { get; init; }

    /// <summary>Liga o raciocínio do modelo antes da resposta (mais lento).</summary>
    public bool? Think { get; init; }

    /// <summary>Textos que encerram a resposta (não entram nela).</summary>
    public IReadOnlyList<string>? Stop { get; init; }

    /// <summary>
    /// As ferramentas INTERNAS que o próprio motor pode executar no meio da resposta (nomes em
    /// <see cref="LlmInternalTools"/>): conta exata, datas, busca na web. O que foi usado volta em
    /// <see cref="LlmReply.ToolUses"/>.
    /// </summary>
    /// <remarks>
    /// <para><c>null</c> (o padrão) = não escolhe: vale o padrão da sessão e, sem ele, a configuração do motor
    /// (modo <c>sob_demanda</c> = nenhuma; <c>padrao</c> = todas as ligadas).</para>
    /// <para>Lista = exatamente essas (só as ligadas no motor); lista vazia (<see cref="LlmInternalTools.None"/>) = nenhuma.</para>
    /// <para>Com o modo <c>desativado</c> no motor, nada é usado. Nome desconhecido lança <see cref="LlmException"/>
    /// com <c>Code</c> = <c>PedidoInvalido</c>.</para>
    /// </remarks>
    public IReadOnlyList<string>? InternalTools { get; init; }

    /// <summary>Respostas curtas e diretas, como a fala de um NPC.</summary>
    public static LlmParams Short { get; } = new() { MaxTokens = 80 };

    /// <summary>
    /// Mesmos valores, comparando as listas (<see cref="Stop"/>, <see cref="InternalTools"/>) item a item: o
    /// script que monta <c>new LlmParams { InternalTools = [...] }</c> a cada evento não reabre a sessão à toa.
    /// </summary>
    /// <param name="other">Os outros parâmetros.</param>
    public bool Equals(LlmParams? other) =>
        other is not null
        && (ReferenceEquals(this, other)
            || (MaxTokens == other.MaxTokens
                && Temperature == other.Temperature
                && TopK == other.TopK
                && TopP == other.TopP
                && Seed == other.Seed
                && Think == other.Think
                && MesmaLista(Stop, other.Stop)
                && MesmaLista(InternalTools, other.InternalTools)));

    /// <summary>Coerente com <see cref="Equals(LlmParams?)"/> (as listas entram pelo conteúdo).</summary>
    public override int GetHashCode()
    {
        var h = new HashCode();
        h.Add(MaxTokens);
        h.Add(Temperature);
        h.Add(TopK);
        h.Add(TopP);
        h.Add(Seed);
        h.Add(Think);
        AdicionarLista(ref h, Stop);
        AdicionarLista(ref h, InternalTools);
        return h.ToHashCode();
    }

    // null ≠ vazia: em InternalTools, null = o padrão e vazia = nenhuma
    private static bool MesmaLista(IReadOnlyList<string>? a, IReadOnlyList<string>? b) =>
        ReferenceEquals(a, b) || (a is not null && b is not null && a.SequenceEqual(b, StringComparer.Ordinal));

    private static void AdicionarLista(ref HashCode h, IReadOnlyList<string>? lista)
    {
        h.Add(lista is null ? -1 : lista.Count);
        foreach (var s in lista ?? []) h.Add(s, StringComparer.Ordinal);
    }
}

/// <summary>Configuração de uma sessão ao vivo (quadros empurrados continuamente).</summary>
public sealed record LlmLiveOptions
{
    /// <summary>Quantos quadros ficam no contexto; passou disso, os mais antigos saem.</summary>
    public int MaxFrames { get; init; } = 8;

    /// <summary>Detalhe de cada quadro: 70 (rápido, ~0,1 s na GPU), 140 ou 280.</summary>
    public int TokensPerFrame { get; init; } = 70;

    /// <summary>Quadro que chega com o motor ocupado nesta sessão é descartado (em vez de esperar).</summary>
    public bool DropWhenBusy { get; init; } = true;

    /// <summary>Se definido, o motor pergunta <see cref="AutoQuestion"/> sozinho nesse intervalo (só com quadro novo).</summary>
    public TimeSpan? AutoAskEvery { get; init; }

    /// <summary>A pergunta automática (obrigatória com <see cref="AutoAskEvery"/>).</summary>
    public string AutoQuestion { get; init; } = "";
}
