# Compila os kernels de GPU (motor/kernels/motor.cu e tresd.cu), cada um para um fatbin: SASS das arquiteturas comuns + PTX
# compute_75 (as placas futuras compilam o PTX no driver). O fatbin fica em motor/kernels/motor.fatbin e
# entra no executável — quem só compila o Rust não precisa do CUDA Toolkit.
#
# Requisitos (só nesta máquina de desenvolvimento): CUDA Toolkit 13.x e o MSVC (Build Tools).
param([ValidateSet('', 'motor', 'tresd')][string]$So = '')
$ErrorActionPreference = 'Stop'
$cuda = if ($env:CUDA_PATH) { $env:CUDA_PATH } else {
  (Get-ChildItem 'C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA' -Directory | Sort-Object Name -Descending | Select-Object -First 1).FullName
}
$nvcc = Join-Path $cuda 'bin\nvcc.exe'
if (-not (Test-Path $nvcc)) { throw "nvcc não encontrado (instale o CUDA Toolkit 13.x): $nvcc" }
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'MSVC (Visual Studio Build Tools) não encontrado' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
$arqs = @('75', '80', '86', '89', '90', '120') | ForEach-Object { "-gencode arch=compute_$_,code=sm_$_" }
foreach ($nome in 'motor', 'tresd') {
  $fonte = Join-Path $PSScriptRoot "..\motor\kernels\$nome.cu"
  $saida = Join-Path $PSScriptRoot "..\motor\kernels\$nome.fatbin"
  if ($So -and $nome -ne $So) { continue }
  $cmd = "`"$nvcc`" -fatbin -O3 -std=c++17 -allow-unsupported-compiler $($arqs -join ' ') -gencode arch=compute_75,code=compute_75 -o `"$saida`" `"$fonte`""
  cmd /c "call `"$vcvars`" >nul && $cmd"
  if ($LASTEXITCODE -ne 0) { throw "nvcc falhou em $nome.cu" }
  Write-Host "kernels: $saida ($([math]::Round((Get-Item $saida).Length / 1KB)) KB)"
}
