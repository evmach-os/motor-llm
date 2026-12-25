// Prova do caminho real de um script do modbridge com o ModBridge.Llm: o projeto de exemplo compilado pelo
// ScriptCompiler (Roslyn, usings globais do host), carregado num AssemblyLoadContext coletável, chamando o
// motor-llm de verdade — e o contexto descarregado no fim (a biblioteca não pode segurar nada do script).
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using ModBridge.Scripting;

var pasta = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../../../examples/geral/09-CompanheiroQueConversa"));
var projeto = ScriptProject.Load(pasta);
var arquivos = projeto.GetSourceFiles().Select(f => new ScriptSourceFile(f, File.ReadAllText(f))).ToList();
// um "script" a mais, só desta prova: chama o motor como os scripts chamariam (sem using: vem dos usings globais)
arquivos.Add(new ScriptSourceFile("Prova.cs", """
    public static class Prova
    {
        public static async Task<string> PerguntarAsync() =>
            await MotorLlmClient.Shared.AskAsync("Responda só: olá.", parameters: new LlmParams { MaxTokens = 8, Temperature = 0 });
        public static string Persona() => Lia.Persona;
    }
    """));
var r = new ScriptCompiler().CompileFiles(arquivos);
Console.WriteLine($"compilado pelo ScriptCompiler: {(r.Success ? "OK" : "FALHOU")} · {arquivos.Count} arquivos · {r.ErrorCount} erros · {r.WarningCount} avisos");
foreach (var d in r.Diagnostics.Take(10)) Console.WriteLine($"  {d.Severity} {d}");
if (!r.Success) return 1;

var (resposta, fraca) = await RodarAsync(r.PeImage!);
Console.WriteLine($"script → motor-llm: \"{resposta}\"");
var vivos = await UnloadVerifier.WaitForUnloadAsync([fraca], TimeSpan.FromSeconds(15));
Console.WriteLine($"contexto do script descarregado: {(vivos == 0 ? "OK" : "FALHOU (ainda vivo)")}");
return vivos == 0 && resposta.Length > 0 ? 0 : 1;

[MethodImpl(MethodImplOptions.NoInlining)]
static async Task<(string, WeakReference)> RodarAsync(byte[] imagem)
{
    var alc = new AssemblyLoadContext("script-prova", isCollectible: true);
    var asm = alc.LoadFromStream(new MemoryStream(imagem));
    var tipo = asm.GetType("Prova")!;
    var resposta = await (Task<string>)tipo.GetMethod("PerguntarAsync")!.Invoke(null, null)!;
    var persona = (string)tipo.GetMethod("Persona")!.Invoke(null, null)!;
    Console.WriteLine($"persona da Lia (Compartilhado/Lia.cs): {persona[..40]}…");
    alc.Unload();
    return (resposta, new WeakReference(alc));
}
