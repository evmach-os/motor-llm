// LlmScriptExtensions — o motor-llm nos scripts: ctx.Llm() e Frame → imagem para o modelo.
//
// A conexão é a do processo (MotorLlmClient.Shared): sobrevive ao hot reload e não guarda nada do script. O motor é
// opcional — confira com `await ctx.Llm().CheckAsync(ct)` e degrade com aviso, como com qualquer capacidade.

using ModBridge.Llm;
using ModBridge.Sdk;

namespace ModBridge.Scripting;

/// <summary>Atalhos do motor-llm para scripts.</summary>
public static class LlmScriptExtensions
{
    /// <summary>O motor-llm (conexão do processo). Sem o app aberto, os pedidos lançam <see cref="LlmUnavailableException"/>.</summary>
    public static MotorLlmClient Llm(this ScriptContext ctx)
    {
        ArgumentNullException.ThrowIfNull(ctx);
        return MotorLlmClient.Shared;
    }

    /// <summary>Um quadro da captura (memória compartilhada) como imagem para o modelo — BGRA, sem copiar.</summary>
    /// <param name="frame">O quadro (<c>FrameReader.TryReadLatest</c>).</param>
    /// <param name="tokenBudget">0 = o padrão do pedido; 70 (rápido) · 140 · 280 (mais detalhe).</param>
    public static LlmImage ToLlmImage(this Frame frame, int tokenBudget = 0)
    {
        ArgumentNullException.ThrowIfNull(frame);
        return frame.Format == FrameFormat.Bgra8
            ? LlmImage.FromBgra(frame.Data, frame.Width, frame.Height, frame.Stride, tokenBudget)
            : throw new LlmMediaNotSupportedException($"quadro em {frame.Format}: o motor recebe BGRA8 da captura.");
    }
}
