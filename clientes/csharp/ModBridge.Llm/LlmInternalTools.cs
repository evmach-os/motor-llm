using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// As ferramentas INTERNAS: o próprio motor as executa no meio da resposta, sem ida e volta ao programa — para
/// o que o modelo erra por natureza (contas, datas, fatos atuais). Escolha por pedido ou por sessão em
/// <see cref="LlmParams.InternalTools"/>; o que foi usado volta em <see cref="LlmReply.ToolUses"/>.
/// </summary>
/// <remarks>
/// Diferente da <see cref="LlmToolbox"/> (ferramentas do programa, que a biblioteca executa aqui), estas
/// rodam no motor e a resposta continua sozinha. Quem decide se existem é a configuração do motor
/// (<see cref="MotorLlmClient.GetInternalToolsAsync"/> diz o modo e quais estão ligadas).
/// </remarks>
public static class LlmInternalTools
{
    /// <summary><c>calculadora</c>: avalia uma expressão com exatidão (+ − × ÷, potência, %, parênteses, funções).</summary>
    public const string Calculator = "calculadora";

    /// <summary><c>calendario</c>: data e hora de agora (relógio do Windows), dia da semana, diferença entre datas, somar dias, feriados nacionais.</summary>
    public const string Calendar = "calendario";

    /// <summary>
    /// <c>busca_web</c>: Wikipedia e DuckDuckGo, sem chave. A única que sai para a internet; o resultado é
    /// conteúdo externo (o motor o marca assim para o modelo).
    /// </summary>
    public const string WebSearch = "busca_web";

    /// <summary>Modo do motor: as ferramentas internas nunca são usadas (o pedido é ignorado).</summary>
    public const string ModeDisabled = "desativado";

    /// <summary>Modo do motor: só as que o pedido (ou a sessão) listar; sem escolha, nenhuma.</summary>
    public const string ModeOnDemand = "sob_demanda";

    /// <summary>Modo do motor: sem escolha, todas as ligadas; o pedido pode restringir (lista vazia = nenhuma).</summary>
    public const string ModeDefault = "padrao";

    /// <summary>As três, na ordem da tela do motor.</summary>
    public static IReadOnlyList<string> All { get; } = [Calculator, Calendar, WebSearch];

    /// <summary>Lista vazia: nenhuma ferramenta interna neste pedido/sessão, mesmo com o modo <c>padrao</c>.</summary>
    public static IReadOnlyList<string> None { get; } = [];

    /// <summary>O campo do contrato: <c>null</c> = ausente (o padrão); lista (mesmo vazia) = presente.</summary>
    internal static FerramentasInternas? ToProto(IReadOnlyList<string>? nomes)
    {
        if (nomes is null) return null;
        var r = new FerramentasInternas();
        r.Nomes.AddRange(nomes);
        return r;
    }
}

/// <summary>O que o motor oferece de ferramentas internas (rpc <c>Ferramentas</c>).</summary>
/// <param name="Mode"><c>desativado</c> | <c>sob_demanda</c> | <c>padrao</c> (constantes <c>LlmInternalTools.Mode*</c>).</param>
/// <param name="Tools">Cada ferramenta que o motor conhece, ligada ou não.</param>
public sealed record LlmInternalToolsInfo(string Mode, IReadOnlyList<LlmInternalTool> Tools)
{
    /// <summary>Modo <c>desativado</c>: nenhuma ferramenta interna é usada, peça o que pedir.</summary>
    public bool IsDisabled => Mode == LlmInternalTools.ModeDisabled;

    /// <summary>
    /// A ferramenta <paramref name="name"/> pode ser usada se o pedido (ou a sessão) a listar: o modo não é
    /// <c>desativado</c> e ela está ligada na configuração do motor.
    /// </summary>
    /// <param name="name">Um nome de <see cref="LlmInternalTools"/> (ex.: <see cref="LlmInternalTools.Calculator"/>).</param>
    public bool IsAvailable(string name) => !IsDisabled && Tools.Any(t => t.Name == name && t.Enabled);

    internal static LlmInternalToolsInfo From(ListaFerramentas l) => new(
        l.Modo,
        l.Ferramentas.Select(f => new LlmInternalTool(f.Nome, f.Titulo, f.Descricao, f.ParametrosJson, f.Ligada)).ToList());
}

/// <summary>Uma ferramenta interna do motor.</summary>
/// <param name="Name">O nome que vai em <see cref="LlmParams.InternalTools"/> (ex.: <c>calculadora</c>).</param>
/// <param name="Title">O nome na tela do motor (ex.: "Calculadora").</param>
/// <param name="Description">O que o modelo lê para decidir usá-la.</param>
/// <param name="ParametersJson">JSON Schema dos argumentos.</param>
/// <param name="Enabled">Ligada na configuração do motor (desligada nunca é usada, mesmo pedida).</param>
public sealed record LlmInternalTool(string Name, string Title, string Description, string ParametersJson, bool Enabled);
