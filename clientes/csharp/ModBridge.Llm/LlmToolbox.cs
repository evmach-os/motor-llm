using System.Text.Json;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Ferramentas que o modelo pode pedir durante uma resposta: nome, descrição para o modelo e o que fazer. Os
/// argumentos chegam tipados (o esquema sai do tipo). Monte a caixa a cada chamada — a biblioteca não guarda
/// os delegates (o script pode ser recarregado a quente).
/// </summary>
public sealed class LlmToolbox
{
    private readonly Dictionary<string, Tool> _tools = new(StringComparer.Ordinal);

    private sealed record Tool(string Name, string Description, Type ArgsType, Func<object, CancellationToken, Task<string>> Run);

    /// <summary>Uma ferramenta com argumentos <typeparamref name="TArgs"/> (um <c>record</c>).</summary>
    public LlmToolbox Add<TArgs>(string name, string description, Func<TArgs, CancellationToken, Task<string>> run)
    {
        _tools[name] = new Tool(name, description, typeof(TArgs), (a, ct) => run((TArgs)a, ct));
        return this;
    }

    /// <summary>Versão síncrona.</summary>
    public LlmToolbox Add<TArgs>(string name, string description, Func<TArgs, string> run) =>
        Add<TArgs>(name, description, (a, _) => Task.FromResult(run(a)));

    /// <summary>Quantas ferramentas a caixa tem.</summary>
    public int Count => _tools.Count;

    /// <summary>As declarações que vão para o motor (só dados).</summary>
    internal IEnumerable<Ferramenta> Declarations() => _tools.Values.Select(t =>
        new Ferramenta { Nome = t.Name, Descricao = t.Description, ParametrosJson = LlmJson.SchemaFor(t.ArgsType) });

    /// <summary>Identidade das declarações (a sessão só reabre se mudar).</summary>
    internal string Signature() => string.Join("|", Declarations().OrderBy(d => d.Nome, StringComparer.Ordinal).Select(d => $"{d.Nome}:{d.Descricao}:{d.ParametrosJson}"));

    /// <summary>Executa a chamada; erro vira texto para o modelo (ele decide o que dizer).</summary>
    internal async Task<string> InvokeAsync(LlmToolCall call, CancellationToken ct)
    {
        if (!_tools.TryGetValue(call.Name, out var t)) return $"erro: a ferramenta \"{call.Name}\" não existe";
        object args;
        try
        {
            args = JsonSerializer.Deserialize(call.ArgumentsJson, t.ArgsType, LlmJson.Options)
                   ?? throw new JsonException("argumentos nulos");
        }
        catch (JsonException e)
        {
            return $"erro: argumentos inválidos para {call.Name} ({e.Message})";
        }
        try
        {
            return await t.Run(args, ct).ConfigureAwait(false);
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            return $"erro ao executar {call.Name}: {e.Message}";
        }
    }
}
