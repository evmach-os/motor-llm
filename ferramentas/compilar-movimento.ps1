# Compila o `movimento.exe` do GEM-X, que é opcional e NÃO vai com o motor (partes do sam3d.cpp seguem a SAM License e a DINOv3
# License): o gem-x.cpp (Apache-2.0) num commit fixo, com o SAM 3D Body do sam3d.cpp e o ggml em Vulkan, num executável só. Não há versão publicada para Windows.
# O programa é nosso (ferramentas/movimento/main.cpp); movimento-windows.patch corrige a leitura de pesos acima de 2 GB no
# Windows e usa o Vulkan de dentro do executável. Só código: os pesos o motor baixa, com a licença aceita na tela.
#
# Sai em ferramentas/dist/movimento.zip, fora do git. A dist da raiz não serve: ela é embutida no executável. Para usar, ponha o
# zip ao lado do motor e troque PACOTE e PROGRAMA em nucleo/src/movimento/modelos.rs pelos números mostrados no fim.
#
# Requisitos (só nesta máquina de desenvolvimento): git, Vulkan SDK 1.4 e MSVC com CMake/Ninja (Build Tools).
# -Pasta: uma pasta vazia fora do repositório (~2 GB). -Processos: quantas compilações ao mesmo tempo.
param([Parameter(Mandatory)][string]$Pasta, [int]$Processos = 4)
$ErrorActionPreference = 'Stop'
$commit = '7dda83d63efec94c5b51328ca5ce8718d397a5b2'
# os submódulos daquele commit, conferidos aqui: ggml e91ded11, sam3d.cpp 75312557 (que usa o mesmo ggml)
$ggml = 'e91ded11bdcd78c42f9c8d3978ff6686eb4c1226'
$sam3d = '75312557f55c457bc9a7a8062a3913e4dc5ea459'
$destino = Join-Path $PSScriptRoot 'dist\movimento.zip'
$nosso = (Resolve-Path (Join-Path $PSScriptRoot 'movimento')).Path

function Rodar([string]$comando) {
  cmd /c "call `"$vcvars`" >nul 2>nul && $comando"
  if ($LASTEXITCODE -ne 0) { throw "falhou: $comando" }
}
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
$cm = Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\CMake'
$env:PATH = "$cm\CMake\bin;$cm\Ninja;$env:PATH"
if (-not $env:VULKAN_SDK) { throw 'falta o Vulkan SDK (variável VULKAN_SDK)' }

New-Item -ItemType Directory -Force $Pasta | Out-Null
$Pasta = (Resolve-Path $Pasta).Path
$fonte = Join-Path $Pasta 'fonte'
if (-not (Test-Path $fonte)) {
  cmd /c "git clone -q --filter=blob:none https://github.com/localai-org/gem-x.cpp `"$fonte`" 2>&1"
  if ($LASTEXITCODE -ne 0) { throw 'git falhou' }
}
cmd /c "git -C `"$fonte`" checkout -q -f $commit 2>&1 && git -C `"$fonte`" submodule -q update --init --force --depth 1 ggml sam3d.cpp 2>&1"
if ($LASTEXITCODE -ne 0) { throw 'git falhou' }
foreach ($s in @(@('ggml', $ggml), @('sam3d.cpp', $sam3d))) {
  if ((git -C (Join-Path $fonte $s[0]) rev-parse HEAD) -ne $s[1]) { throw "o submódulo $($s[0]) não está no commit esperado" }
}
cmd /c "git -C `"$fonte`" apply --ignore-whitespace `"$nosso\movimento-windows.patch`" 2>&1"
if ($LASTEXITCODE -ne 0) { throw 'o remendo não se aplica' }

$b = Join-Path $Pasta 'b'
Rodar "cmake -S `"$nosso`" -B `"$b`" -G Ninja -DCMAKE_BUILD_TYPE=Release -DFONTE=`"$($fonte -replace '\\', '/')`""
Rodar "ninja -C `"$b`" -j $Processos movimento"
New-Item -ItemType Directory -Force (Split-Path $destino) | Out-Null
# 55 MB, quase tudo programas da placa (SPIR-V), que compactam bem
# os textos das licenças de tudo o que está dentro do executável vão com ele
$sam = Join-Path $fonte 'sam3d.cpp'
$textos = @("$fonte\LICENSE", "$fonte\NOTICE", "$sam\NOTICE", "$fonte\ggml\LICENSE") + @(Get-ChildItem "$fonte\LICENSES", "$sam\LICENSES" -File | Where-Object Extension -In '.txt', '.md' | Sort-Object Name -Unique | ForEach-Object FullName)
$licencas = foreach ($t in $textos) { "===== $($t.Substring($fonte.Length + 1)) =====`r`n`r`n" + [IO.File]::ReadAllText($t) + "`r`n" }
[IO.File]::WriteAllText("$b\LICENCAS.txt", ($licencas -join "`r`n"), (New-Object Text.UTF8Encoding $false))
Compress-Archive -Path "$b\movimento.exe", "$b\LICENCAS.txt" -DestinationPath $destino -CompressionLevel Optimal -Force
foreach ($f in "$b\LICENCAS.txt", "$b\movimento.exe", $destino) {
  Write-Host "$(Split-Path $f -Leaf): $((Get-Item $f).Length) bytes, sha256 $((Get-FileHash $f -Algorithm SHA256).Hash.ToLower())"
}
