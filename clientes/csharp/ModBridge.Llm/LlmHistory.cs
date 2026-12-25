using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Uma mensagem de um histórico refeito (protocolo v8): o que o usuário disse, o que o assistente respondeu — com as ferramentas
/// que chamou — e o que elas devolveram. Vale nos modelos locais e nos online.
/// </summary>
public sealed class LlmMessage
{
    private readonly Mensagem _mensagem;

    private LlmMessage(string papel, IEnumerable<Parte> partes)
    {
        _mensagem = new Mensagem { Papel = papel };
        _mensagem.Partes.AddRange(partes);
    }

    /// <summary>O que o usuário disse, com ou sem imagens.</summary>
    public static LlmMessage User(string text, params IReadOnlyList<LlmImage> images) =>
        new("user", images.Select(i => i.ToPart()).Append(new Parte { Texto = text }));

    /// <summary>O que o assistente respondeu e as ferramentas que ele chamou.</summary>
    public static LlmMessage Assistant(string text, params IReadOnlyList<LlmToolCall> toolCalls)
    {
        var partes = new List<Parte>();
        if (text.Length > 0) partes.Add(new Parte { Texto = text });
        partes.AddRange(toolCalls.Select(c => new Parte { ChamadaFerramenta = new ChamadaFerramenta { ChamadaId = c.Id, Nome = c.Name, ArgumentosJson = c.ArgumentsJson } }));
        return new("assistant", partes);
    }

    /// <summary>O que uma ferramenta devolveu, com a chamada a que responde.</summary>
    public static LlmMessage ToolResult(LlmToolCall call, string content) =>
        new("tool", [new Parte { ResultadoFerramenta = new ResultadoFerramenta { ChamadaId = call.Id, Nome = call.Name, Conteudo = content } }]);

    internal Mensagem ToProto() => _mensagem;
}
