# EvMach Motor LLM — tudo NATIVO no Windows (sem Docker): o app de PC, o motor (CPU e GPU nativa) e as
# ferramentas de validação.
#
#   .\rodar.ps1                                   # abre o app (gera a pasta portable antes, se ainda não existe)
#   .\rodar.ps1 -Acao portable                    # constrói tudo e deixa o executável pronto em .\portable\
#   .\rodar.ps1 -Acao testes                      # cargo test + clippy + build/lint do painel
#   .\rodar.ps1 -Acao motor                       # só o motor (sem janela; painel na porta fixa 7879, para `pnpm dev`)
#   .\rodar.ps1 -Acao validar                     # validação de ponta a ponta (app + gRPC + telas) e prints
#
#   Desenvolvimento do motor:
#   .\rodar.ps1 -Acao kernels                     # recompila os kernels de GPU (precisa do CUDA Toolkit 13.x + MSVC)
#   .\rodar.ps1 -Acao baixar     -Modelo <hf>     # baixa um modelo para portable\dados\modelos
#   .\rodar.ps1 -Acao referencia -Modelo <hf>     # valores oficiais (transformers, f32, CPU) no venv .venv-referencia
#   .\rodar.ps1 -Acao referencia-teste -Modelo <hf> [-Dispositivo gpu:0]   # motor × oficial, camada a camada
#   .\rodar.ps1 -Acao gerar      -Modelo <hf> -Texto "Olá" [-Dispositivo gpu:0] [-Precisao q8|q6|original] [-Cache f32|bf16|q8|q6]
#
#   Clock da memória da placa (decode ~40% mais rápido; o app trava ao abrir e solta ao sair se ligado):
#   .\rodar.ps1 -Acao placa-instalar              # UMA vez (pede administrador): registra as tarefas
#   .\rodar.ps1 -Acao placa-remover

param(
  [ValidateSet('abrir', 'portable', 'testes', 'motor', 'validar', 'kernels', 'baixar', 'referencia', 'referencia-teste', 'gerar', 'placa-instalar', 'placa-remover')]
  [string]$Acao = 'abrir',
  [string]$Texto = 'Explique em três frases o que é uma GPU.',
  [int]$Tokens = 64,
  [string]$Dispositivo = 'gpu:0',
  [ValidateSet('q8', 'q6', 'original')]
  [string]$Precisao = 'q8',
  [ValidateSet('f32', 'bf16', 'q8', 'q6')]
  [string]$Cache = 'f32',
  [string]$Modelo = 'google/gemma-4-E2B-it',
  [int]$ClockMemoria = 0
)
$ErrorActionPreference = 'Stop'
$aqui = $PSScriptRoot
$raiz = $aqui   # repo independente: o workspace pnpm é este próprio repo (pacotes/)
$portable = Join-Path $aqui 'portable'
$exe = Join-Path $portable 'EvMachMotorLLM.exe'
$modelos = Join-Path $portable 'dados\modelos'
$pastaModelo = Join-Path $modelos (($Modelo -split '/')[-1])
$env:CUDA_DEVICE_ORDER = 'PCI_BUS_ID'

function Exe-EmUso {
  # o caminho de um app aberto com outra permissão (ex.: como administrador) vem vazio no Get-Process: o teste
  # que vale é o próprio arquivo estar travado
  if (-not (Test-Path $exe)) { return $false }
  try { [IO.File]::Open($exe, 'Open', 'ReadWrite', 'None').Dispose(); return $false } catch { return $true }
}

# A versão vem da tag (docs/VERSOES.md). Na release, a CI já a define; aqui, "0.2.0" na tag ou "0.2.0-3-gabc1234" depois dela.
function Definir-Versao {
  if ($env:MOTOR_VERSAO) { return }
  $tag = cmd /c "git -C `"$aqui`" describe --tags --match v[0-9]* 2>nul"
  if ($tag) { $env:MOTOR_VERSAO = "$tag".Substring(1) }
}

function Gerar-Portable {
  Definir-Versao
  if (Exe-EmUso) { throw "o app está aberto ($exe): feche-o pela bandeja (Sair) antes de gerar a pasta portable" }
  Write-Host '== painel (vite build) ==' -ForegroundColor Cyan
  Push-Location $raiz
  # o pnpm/vite escrevem avisos no stderr: com 'Stop' o PowerShell 5.1 trata isso como erro; vale o código de saída
  $eapAntes = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  try {
    if (-not (Test-Path (Join-Path $raiz 'node_modules'))) {
      corepack pnpm install
      if ($LASTEXITCODE -ne 0) { throw 'a instalação das dependências do painel falhou' }
    }
    corepack pnpm --filter './pacotes/**' build
    if ($LASTEXITCODE -ne 0) { throw 'o build dos pacotes do design system falhou' }
    corepack pnpm --silent run build
    if ($LASTEXITCODE -ne 0) { throw 'o build do painel falhou' }
  } finally { $ErrorActionPreference = $eapAntes; Pop-Location }
  Write-Host '== app (cargo build --release) ==' -ForegroundColor Cyan
  Push-Location $aqui
  $eapAntes = $ErrorActionPreference; $ErrorActionPreference = 'Continue'   # cargo escreve o progresso no stderr
  try {
    cargo build --release -p motor-llm-app
    if ($LASTEXITCODE -ne 0) { throw 'o build do app falhou' }
  } finally { $ErrorActionPreference = $eapAntes; Pop-Location }
  New-Item -ItemType Directory -Force $portable | Out-Null
  if (Exe-EmUso) { throw "o app foi aberto durante o build ($exe): feche-o pela bandeja (Sair) e gere de novo" }
  Copy-Item (Join-Path $aqui 'target\release\EvMachMotorLLM.exe') $exe -Force
  Copy-Item (Join-Path $aqui 'LEIA-ME.portable.txt') (Join-Path $portable 'LEIA-ME.txt') -Force
  Copy-Item (Join-Path $aqui 'AVISOS-DE-TERCEIROS.txt') (Join-Path $portable 'AVISOS-DE-TERCEIROS.txt') -Force
  foreach ($f in 'BLOQUEIO-DE-CONTEUDO.txt', 'LICENSE', 'LICENCA.md', 'LICENCAS-DEPENDENCIAS.txt') { Copy-Item (Join-Path $aqui $f) (Join-Path $portable $f) -Force }
  # o programa opcional do GEM-X (licenças próprias, dentro do .zip) vai ao lado, nunca dentro do motor: instala-se só com o aceite
  $gemx = Join-Path $aqui 'ferramentas\dist\movimento.zip'
  if (Test-Path $gemx) { Copy-Item $gemx (Join-Path $portable 'movimento.zip') -Force }
  else { Write-Warning 'sem o ferramentas\dist\movimento.zip (compilar-movimento.ps1): a pasta sai sem o GEM-X' }
  if (Test-Path (Join-Path $portable 'dados')) { Write-Host 'dados de uso em portable\dados\ (config, modelos, registros) preservados' }
  Write-Host "pronto: $exe" -ForegroundColor Green
}

switch ($Acao) {
  'portable' { Gerar-Portable }

  'abrir' {
    if (-not (Test-Path $exe)) { Gerar-Portable }
    Start-Process $exe
  }

  'testes' {
    Push-Location $aqui
    try {
      cargo test --release -p motor -p nucleo -p protocolo
      if ($LASTEXITCODE -ne 0) { throw 'cargo test falhou' }
      cargo clippy --release -p motor -p nucleo -p protocolo -p motor-llm-app --all-targets -- -D warnings
      if ($LASTEXITCODE -ne 0) { throw 'clippy falhou' }
    } finally { Pop-Location }
    Push-Location $raiz
    try {
      corepack pnpm --filter './pacotes/**' build
      if ($LASTEXITCODE -ne 0) { throw 'build dos pacotes falhou' }
      corepack pnpm --silent run build; if ($LASTEXITCODE -eq 0) { corepack pnpm --silent run lint }
      if ($LASTEXITCODE -ne 0) { throw 'build/lint do painel falhou' }
    } finally { Pop-Location }
  }

  'motor' {
    Push-Location $aqui
    try { cargo run --release -p motor-llm-app -- --sem-janela --dados (Join-Path $portable 'dados') } finally { Pop-Location }
  }

  'validar' {
    Push-Location $aqui
    try {
      cargo build --release -q -p nucleo --example cliente_externo
      if ($LASTEXITCODE -ne 0) { throw 'o cliente externo da validação não compilou' }
    } finally { Pop-Location }
    & node (Join-Path $aqui 'ferramentas\validar-app.mjs')
    exit $LASTEXITCODE
  }

  'kernels' {
    & (Join-Path $aqui 'ferramentas\compilar-kernels.ps1')
  }

  'baixar' {
    Push-Location $aqui
    try { cargo run --release -q -p xtask -- baixar --repo $Modelo --destino $modelos } finally { Pop-Location }
  }

  'referencia' {
    $py = Join-Path $aqui '.venv-referencia\Scripts\python.exe'
    if (-not (Test-Path $py)) { throw 'venv da referência ausente: py -m venv .venv-referencia e pip install torch (cpu) "transformers==5.22.1" safetensors jinja2 pillow' }
    & $py (Join-Path $aqui 'ferramentas\referencia.py') $pastaModelo
  }

  'referencia-teste' {
    $env:MOTOR_MODELO = (Resolve-Path $pastaModelo).Path
    $env:MOTOR_DISPOSITIVO = $Dispositivo
    Push-Location $aqui
    try { cargo test --release -p motor --test referencia -- --nocapture } finally { Pop-Location }
  }

  'gerar' {
    $env:MOTOR_MODELO = $pastaModelo
    Push-Location $aqui
    try { cargo run --release -q -p motor --bin gerar -- --dispositivo $Dispositivo --precisao $Precisao --cache $Cache --tokens $Tokens $Texto } finally { Pop-Location }
  }

  { $_ -in 'placa-instalar', 'placa-remover' } {
    $pastaTarefas = '\EvMach-Prototipos\'
    $admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
    if (-not $admin) {
      $p = Start-Process powershell -Verb RunAs -Wait -PassThru -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Acao', $Acao, '-ClockMemoria', $ClockMemoria)
      exit $p.ExitCode
    }
    if ($Acao -eq 'placa-remover') {
      Start-ScheduledTask -TaskPath $pastaTarefas -TaskName 'placa-soltar-memoria' -ErrorAction SilentlyContinue
      foreach ($t in @('placa-travar-memoria', 'placa-soltar-memoria')) { Unregister-ScheduledTask -TaskPath $pastaTarefas -TaskName $t -Confirm:$false -ErrorAction SilentlyContinue }
      Write-Host 'tarefas removidas; clock da memória solto'
      exit 0
    }
    $smi = (Get-Command nvidia-smi).Source
    $sel = nvidia-smi --query-gpu=index,compute_cap --format=csv,noheader | ForEach-Object { $c = $_ -split ',\s*'; [pscustomobject]@{ I = $c[0]; Cc = [double]$c[1] } } | Where-Object { $_.Cc -ge 7.5 } | Select-Object -First 1
    if ($ClockMemoria -le 0) {
      $clocks = nvidia-smi -i $sel.I -q -d SUPPORTED_CLOCKS | Select-String 'Memory\s*:\s*(\d+)' | ForEach-Object { [int]$_.Matches[0].Groups[1].Value } | Sort-Object -Descending -Unique
      $ClockMemoria = if (@($clocks).Count -gt 1) { @($clocks)[1] } else { @($clocks)[0] }
    }
    $u = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $pr = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest
    $o = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 1)
    Register-ScheduledTask -TaskPath $pastaTarefas -TaskName 'placa-travar-memoria' -Action (New-ScheduledTaskAction -Execute $smi -Argument "-i $($sel.I) -lmc $ClockMemoria") -Principal $pr -Settings $o -Force | Out-Null
    Register-ScheduledTask -TaskPath $pastaTarefas -TaskName 'placa-soltar-memoria' -Action (New-ScheduledTaskAction -Execute $smi -Argument "-i $($sel.I) -rmc") -Principal $pr -Settings $o -Force | Out-Null
    Write-Host "tarefas registradas (placa $($sel.I), memória $ClockMemoria MHz)"
  }
}
