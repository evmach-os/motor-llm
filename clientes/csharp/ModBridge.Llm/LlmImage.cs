using Google.Protobuf;
using MotorLlm.Protocolo.V1;

namespace ModBridge.Llm;

/// <summary>
/// Uma imagem para o modelo: arquivo codificado (PNG, JPEG, WebP, BMP, GIF) ou pixels crus. Pixels BGRA são o
/// formato da memória compartilhada do modbridge (<c>Frame.Data</c>): vão como estão, sem converter nem
/// copiar — o motor converte e redimensiona.
/// </summary>
public sealed class LlmImage
{
    private readonly Imagem _imagem;

    private LlmImage(Imagem imagem) => _imagem = imagem;

    /// <summary>PNG, JPEG, WebP, BMP ou GIF (1º quadro).</summary>
    /// <param name="bytes">O arquivo inteiro.</param>
    /// <param name="tokenBudget">0 (padrão do motor, 280) · 70 · 140 · 280 · 560 · 1120: mais tokens = mais detalhe e mais tempo.</param>
    public static LlmImage FromEncoded(byte[] bytes, int tokenBudget = 0) =>
        new(new Imagem { Codificada = ByteString.CopyFrom(bytes), OrcamentoTokens = (uint)tokenBudget });

    /// <summary>Um arquivo de imagem (PNG, JPEG, WebP, BMP ou GIF).</summary>
    /// <param name="path">O caminho do arquivo.</param>
    /// <param name="tokenBudget">Como em <see cref="FromEncoded"/>.</param>
    public static LlmImage FromFile(string path, int tokenBudget = 0) => FromEncoded(File.ReadAllBytes(path), tokenBudget);

    /// <summary>Pixels BGRA8 (4 bytes por pixel). <paramref name="stride"/> = bytes por linha (0 = largura × 4).</summary>
    /// <remarks>Não copia: os bytes não podem mudar até a chamada que usa a imagem terminar.</remarks>
    public static LlmImage FromBgra(ReadOnlyMemory<byte> pixels, int width, int height, int stride = 0, int tokenBudget = 0) =>
        Raw(pixels, width, height, stride, FormatoPixel.Bgra8, tokenBudget);

    /// <summary>Pixels RGBA8.</summary>
    public static LlmImage FromRgba(ReadOnlyMemory<byte> pixels, int width, int height, int stride = 0, int tokenBudget = 0) =>
        Raw(pixels, width, height, stride, FormatoPixel.Rgba8, tokenBudget);

    private static LlmImage Raw(ReadOnlyMemory<byte> pixels, int width, int height, int stride, FormatoPixel formato, int tokenBudget)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(width);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(height);
        var passo = stride == 0 ? width * 4 : stride;
        if (pixels.Length < passo * (height - 1) + width * 4)
            throw new ArgumentException($"{pixels.Length} bytes não cabem em {width}×{height} com {passo} bytes por linha.", nameof(pixels));
        return new(new Imagem
        {
            Pixels = new Pixels
            {
                Largura = (uint)width,
                Altura = (uint)height,
                Passo = (uint)passo,
                Formato = formato,
                Dados = UnsafeByteOperations.UnsafeWrap(pixels),
            },
            OrcamentoTokens = (uint)tokenBudget,
        });
    }

    internal Imagem WithBudget(int tokenBudget)
    {
        if (_imagem.OrcamentoTokens != 0 || tokenBudget == 0) return _imagem;
        var c = _imagem.Clone();
        c.OrcamentoTokens = (uint)tokenBudget;
        return c;
    }

    internal Parte ToPart() => new() { Imagem = _imagem };
}
