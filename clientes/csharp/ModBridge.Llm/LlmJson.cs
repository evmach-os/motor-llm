using System.Collections.Concurrent;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Schema;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;

namespace ModBridge.Llm;

/// <summary>
/// JSON tipado: o esquema sai do tipo C# (um <c>record</c>), o motor só deixa o modelo escrever JSON válido
/// nele e a resposta volta já desserializada. Todos os campos são obrigatórios; nomes em camelCase.
/// </summary>
public static class LlmJson
{
    /// <summary>As opções de (des)serialização usadas com o modelo.</summary>
    public static JsonSerializerOptions Options { get; } = new(JsonSerializerDefaults.Web)
    {
        TypeInfoResolver = new DefaultJsonTypeInfoResolver(),
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        Converters = { new JsonStringEnumConverter() },
    };

    private static readonly ConcurrentDictionary<Type, string> Cache = new();

    /// <summary>O JSON Schema do tipo (objetos fechados, todos os campos obrigatórios).</summary>
    public static string SchemaFor(Type type) => Cache.GetOrAdd(type, static t =>
    {
        var no = Options.GetJsonSchemaAsNode(t, new JsonSchemaExporterOptions
        {
            TreatNullObliviousAsNonNullable = true,
            TransformSchemaNode = static (_, n) =>
            {
                if (n is JsonObject o && o["properties"] is JsonObject props)
                {
                    o["required"] = new JsonArray(props.Select(p => (JsonNode)JsonValue.Create(p.Key)!).ToArray());
                    o["additionalProperties"] = false;
                }
                return n;
            },
        });
        return no.ToJsonString();
    });

    /// <summary>O JSON Schema que o motor impõe para <typeparamref name="T"/>.</summary>
    public static string SchemaFor<T>() => SchemaFor(typeof(T));

    internal static T Parse<T>(string json)
    {
        try
        {
            return JsonSerializer.Deserialize<T>(json, Options) ?? throw new LlmException("O modelo respondeu JSON nulo.");
        }
        catch (JsonException e)
        {
            throw new LlmException($"A resposta não virou {typeof(T).Name}: {e.Message} — resposta: {json}");
        }
    }
}
