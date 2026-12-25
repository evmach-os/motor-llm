<#
.SYNOPSIS
  Confere a integração do ModBridge.Llm contra o código ATUAL do modbridge, sem tocar no repositório dele.

.DESCRIPTION
  Copia ModBridge.Sdk, ModBridge.Scripting, props, protos, global.json e .editorconfig do modbridge para uma pasta
  temporária, aplica ali os passos 1–8 do docs\INTEGRACAO_MODBRIDGE.md e:
    1. compila o Scripting com a biblioteca, a cola, o exemplo 09 e as receitas do guia (0 erros);
    2. compila o exemplo pelo próprio ScriptCompiler (Roslyn), carrega num AssemblyLoadContext coletável, chama o
       motor-llm (precisa do EvMachMotorLLM.exe aberto) e confere que o contexto é descarregado.

.EXAMPLE
  .\validar-integracao.ps1
  .\validar-integracao.ps1 -Modbridge D:\outro\modbridge -SemMotor
#>
param(
  [string]$Modbridge = (Join-Path $PSScriptRoot '..\..\..\..\..\modbridge'),
  [string]$Destino = (Join-Path $env:TEMP 'motor-llm-integracao-modbridge'),
  [switch]$SemMotor
)
$ErrorActionPreference = 'Stop'
$aqui = $PSScriptRoot
$integracao = Split-Path $aqui -Parent
$csharp = Split-Path $integracao -Parent
$prototipo = Split-Path (Split-Path $csharp -Parent) -Parent   # prototipos\motor-llm

if (-not (Test-Path (Join-Path $Modbridge 'host\src\ModBridge.Scripting'))) { throw "não achei o modbridge em $Modbridge" }
if (Test-Path $Destino) { Remove-Item -Recurse -Force $Destino }
New-Item -ItemType Directory -Force $Destino | Out-Null

function Copiar-Pasta([string]$de, [string]$para) {
  Get-ChildItem $de -Recurse -File | Where-Object { $_.FullName -notmatch '\\(bin|obj)\\' } | ForEach-Object {
    $rel = $_.FullName.Substring($de.Length).TrimStart('\')
    $alvo = Join-Path $para $rel
    New-Item -ItemType Directory -Force (Split-Path $alvo) | Out-Null
    Copy-Item $_.FullName $alvo
  }
}

Write-Host '== cópia do modbridge (só leitura de lá) =='
foreach ($f in 'global.json', '.editorconfig') { if (Test-Path (Join-Path $Modbridge $f)) { Copy-Item (Join-Path $Modbridge $f) $Destino } }
New-Item -ItemType Directory -Force (Join-Path $Destino 'host\src'), (Join-Path $Destino 'proto\modbridge\v1'), (Join-Path $Destino 'proto\motorllm\v1') | Out-Null
Copy-Item (Join-Path $Modbridge 'host\Directory.Build.props'), (Join-Path $Modbridge 'host\Directory.Packages.props') (Join-Path $Destino 'host')
foreach ($p in 'ModBridge.Sdk', 'ModBridge.Scripting') { Copiar-Pasta (Join-Path $Modbridge "host\src\$p") (Join-Path $Destino "host\src\$p") }
Copy-Item (Join-Path $Modbridge 'proto\modbridge\v1\*.proto') (Join-Path $Destino 'proto\modbridge\v1')

Write-Host '== passos do guia =='
# 1. o contrato
Copy-Item (Join-Path $prototipo 'protocolo\proto\motorllm.proto') (Join-Path $Destino 'proto\motorllm\v1\motorllm.proto')
# 2. a biblioteca
$llm = Join-Path $Destino 'host\src\ModBridge.Llm'
New-Item -ItemType Directory -Force $llm | Out-Null
Copy-Item (Join-Path $csharp 'ModBridge.Llm\*.cs') $llm
Copy-Item (Join-Path $integracao 'ModBridge.Llm.csproj') $llm
# 4. o Scripting referencia a biblioteca
$csproj = Join-Path $Destino 'host\src\ModBridge.Scripting\ModBridge.Scripting.csproj'
$t = [IO.File]::ReadAllText($csproj)
$ref = '<ProjectReference Include="..\ModBridge.Sdk\ModBridge.Sdk.csproj" />'
if (-not $t.Contains($ref)) { throw 'o ModBridge.Scripting.csproj mudou: não achei a referência ao Sdk (reveja o passo 4 do guia)' }
[IO.File]::WriteAllText($csproj, $t.Replace($ref, "$ref`r`n    <ProjectReference Include=""..\ModBridge.Llm\ModBridge.Llm.csproj"" />"))
# 5. o ScriptCompiler conhece a biblioteca
$comp = Join-Path $Destino 'host\src\ModBridge.Scripting\ScriptCompiler.cs'
$t = [IO.File]::ReadAllText($comp)
$a = '"ModBridge.Scripting",'
$b = 'typeof(Grpc.Core.StatusCode).Assembly,'
if (-not ($t.Contains($a) -and $t.Contains($b))) { throw 'o ScriptCompiler.cs mudou: não achei DefaultUsings/required (reveja o passo 5 do guia)' }
$t = $t.Replace($a, "$a`r`n        ""ModBridge.Llm"",").Replace($b, "$b`r`n            typeof(ModBridge.Llm.MotorLlmClient).Assembly,")
[IO.File]::WriteAllText($comp, $t)
# 6. a cola
Copy-Item (Join-Path $integracao 'LlmScriptExtensions.cs') (Join-Path $Destino 'host\src\ModBridge.Scripting')
# 8. o exemplo
New-Item -ItemType Directory -Force (Join-Path $Destino 'host\examples\geral') | Out-Null
Copy-Item -Recurse (Join-Path $integracao 'exemplo\09-CompanheiroQueConversa') (Join-Path $Destino 'host\examples\geral')
# os projetos de conferência
Copy-Item -Recurse (Join-Path $aqui 'teste-exemplo'), (Join-Path $aqui 'teste-roslyn') (Join-Path $Destino 'host')

Push-Location (Join-Path $Destino 'host')
try {
  Write-Host '== 1) compila: Scripting + ModBridge.Llm + cola + exemplo + receitas do guia =='
  dotnet build -c Release teste-exemplo\TesteExemplo.csproj -nologo -v q
  if ($LASTEXITCODE -ne 0) { throw 'não compilou (veja os erros acima)' }
  dotnet build -c Release teste-roslyn\TesteRoslyn.csproj -nologo -v q
  if ($LASTEXITCODE -ne 0) { throw 'o teste do ScriptCompiler não compilou' }
  if ($SemMotor) {
    Write-Host 'sem o motor: o teste do ScriptCompiler + motor foi pulado (-SemMotor)' -ForegroundColor Yellow
  } else {
    Write-Host '== 2) ScriptCompiler + AssemblyLoadContext coletável + motor-llm =='
    dotnet run -c Release --no-build --project teste-roslyn\TesteRoslyn.csproj
    if ($LASTEXITCODE -ne 0) { throw 'a prova pelo ScriptCompiler falhou (o EvMachMotorLLM.exe está aberto?)' }
  }
  Write-Host "integração OK contra $Modbridge (cópia em $Destino)" -ForegroundColor Green
} finally { Pop-Location }
