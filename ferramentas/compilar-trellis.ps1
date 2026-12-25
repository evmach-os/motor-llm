# Compila o `trellis-cli.exe` que o motor leva dentro dele (nucleo/recursos/trellis-cli.exe): o trellis.cpp (MIT) num
# commit fixo, mais novo que a última versão publicada, porque só ele escolhe o nº de triângulos (--faces) e texturiza um
# modelo pronto (--texture-mesh). Leva um remendo nosso (trellis-sem-textura.patch). Os DLLs pesados (ggml e CUDA, ~860 MB) NÃO vão no motor: são os da versão oficial v0.8.1,
# que usa o mesmo commit do ggml; o motor os baixa com o hash conferido. Aqui o executável é ligado contra eles.
#
# Requisitos (só nesta máquina de desenvolvimento): git, CUDA Toolkit 13.x e MSVC com CMake/Ninja (Build Tools).
# -Pasta: uma pasta vazia fora do repositório (~2 GB). -Zip: o trellis-cuda-windows-x64.zip, se já estiver baixado.
# -Processos: quantas compilações ao mesmo tempo.
param([Parameter(Mandatory)][string]$Pasta, [string]$Zip = '', [int]$Processos = 6)
$ErrorActionPreference = 'Stop'
$commit = '6b9d57fb556641497e5b1e09a4b6b021e9c551c5'   # v0.9.1 (sem versão publicada)
$release = 'https://github.com/pwilkin/trellis.cpp/releases/download/v0.8.1/trellis-cuda-windows-x64.zip'
$sha = 'd2ea7b57174d3bff438064faf0b5fbcc55c29c31e6bba5f41030936fa366ed48'
$destino = Join-Path $PSScriptRoot '..\nucleo\recursos\trellis-cli.exe'

function Rodar([string]$comando) {
  cmd /c "call `"$vcvars`" >nul 2>nul && $comando"
  if ($LASTEXITCODE -ne 0) { throw "falhou: $comando" }
}
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
$cm = Join-Path $vs 'Common7\IDE\CommonExtensions\Microsoft\CMake'
$env:PATH = "$cm\CMake\bin;$cm\Ninja;$env:PATH"

New-Item -ItemType Directory -Force $Pasta | Out-Null
$Pasta = (Resolve-Path $Pasta).Path
$fonte = Join-Path $Pasta 'trellis.cpp'
if (-not (Test-Path $fonte)) {
  cmd /c "git clone -q --filter=blob:none https://github.com/pwilkin/trellis.cpp `"$fonte`" 2>&1"
}
cmd /c "git -C `"$fonte`" checkout -q -f $commit 2>&1 && git -C `"$fonte`" submodule -q update --init --depth 1 thirdparty/ggml 2>&1"
if ($LASTEXITCODE -ne 0) { throw 'git falhou' }
# sem textura, o original grava a malha crua (milhões de triângulos, com furos) e ignora --faces
$remendo = Join-Path $PSScriptRoot 'trellis-sem-textura.patch'
cmd /c "git -C `"$fonte`" apply --ignore-whitespace `"$remendo`" 2>&1"
if ($LASTEXITCODE -ne 0) { throw 'o remendo não se aplica' }

if (-not $Zip) {
  $Zip = Join-Path $Pasta 'release.zip'
  if (-not (Test-Path $Zip)) { curl.exe -sSfL -o $Zip $release }
}
if ((Get-FileHash $Zip -Algorithm SHA256).Hash -ne $sha) { throw "o hash de $Zip não confere" }
$dlls = Join-Path $Pasta 'dlls'
if (-not (Test-Path $dlls)) { Expand-Archive $Zip $dlls }

# bibliotecas de importação a partir dos próprios DLLs
$libs = Join-Path $Pasta 'libs'
New-Item -ItemType Directory -Force $libs | Out-Null
# a da CUDA também: a cudart.lib do Toolkit poria código da NVIDIA dentro do executável, que é só MIT
foreach ($d in 'ggml', 'ggml-base', 'ggml-cpu', 'ggml-cuda', 'cudart64_13') {
  $nomes = Rodar "dumpbin /nologo /exports `"$dlls\$d.dll`"" | Where-Object { $_ -match '^\s+\d+\s+[0-9A-F]+\s+[0-9A-F]{8}\s+(\S+)' } | ForEach-Object { $Matches[1] }
  @("LIBRARY $d.dll", 'EXPORTS') + $nomes | Set-Content -Encoding ascii "$libs\$d.def"
  Rodar "lib /nologo /machine:x64 /def:`"$libs\$d.def`" /out:`"$libs\$d.lib`"" | Out-Null
}

$b = Join-Path $Pasta 'b'
# sem WebP: as texturas saem em PNG, que todo programa abre. GGML_NATIVE=OFF: nada fica preso a este processador.
Rodar "cmake -S `"$fonte`" -B `"$b`" -G Ninja -DCMAKE_BUILD_TYPE=Release -DGGML_CUDA=ON -DGGML_OPENMP=OFF -DGGML_NATIVE=OFF -DTRELLIS_WEBP=OFF -DCMAKE_CUDA_ARCHITECTURES=75;80;86;89;90;120 -DCMAKE_CUDA_FLAGS=-allow-unsupported-compiler" | Out-Null
$objs = Rodar "ninja -C `"$b`" -t targets all" | Where-Object { $_ -match '^(CMakeFiles\\?/?(trellis_core|trellis-cli)\.dir.+\.obj):' } | ForEach-Object { $Matches[1] }
$objs = $objs | ForEach-Object { $_ -replace '\\', '/' } | Sort-Object -Unique
if (-not $objs) { throw 'a lista de objetos veio vazia' }
$objs | Set-Content -Encoding ascii "$b\objs.txt"
Rodar "cd /d `"$b`" && ninja -j $Processos $($objs -join ' ')"
Rodar "cd /d `"$b`" && link /nologo /subsystem:console /out:trellis-cli.exe @objs.txt `"$libs\ggml.lib`" `"$libs\ggml-base.lib`" `"$libs\ggml-cpu.lib`" `"$libs\ggml-cuda.lib`" `"$libs\cudart64_13.lib`" kernel32.lib user32.lib shell32.lib advapi32.lib ws2_32.lib"
New-Item -ItemType Directory -Force (Split-Path $destino) | Out-Null
$usa = Rodar "dumpbin /nologo /dependents `"$b\trellis-cli.exe`""
if (-not ($usa -match 'cudart64_13\.dll') -or [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$b\trellis-cli.exe")) -match 'nvcudart_hybrid') { throw 'o runtime da CUDA ficou dentro do executável' }
Copy-Item "$b\trellis-cli.exe" $destino -Force
Write-Host "trellis-cli: $((Get-FileHash $destino -Algorithm SHA256).Hash.ToLower()) ($([math]::Round((Get-Item $destino).Length / 1MB, 1)) MB)"
