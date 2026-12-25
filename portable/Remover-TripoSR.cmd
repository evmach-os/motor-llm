@echo off
rem Remove so o TripoSR (e o que ele baixou) do EvMach Motor LLM. Deixe este arquivo ao lado do EvMachMotorLLM.exe.
set "MOTOR_PASTA=%~dp0"
set "MOTOR_ESTE=%~f0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "$t=[IO.File]::ReadAllText($env:MOTOR_ESTE); $m='#'+'INICIO#'; & ([scriptblock]::Create($t.Substring($t.IndexOf($m)+$m.Length)))"
if not defined MOTOR_SEM_PAUSA pause
exit /b
#INICIO#
$alvo = Join-Path $env:MOTOR_PASTA 'dados\3d\triposr'
if (-not (Test-Path -LiteralPath (Join-Path $env:MOTOR_PASTA 'EvMachMotorLLM.exe'))) {
  Write-Host 'Coloque este arquivo na mesma pasta do EvMachMotorLLM.exe e abra de novo. Nada foi apagado.' -ForegroundColor Yellow; return
}
if (-not (Test-Path -LiteralPath $alvo)) { Write-Host "O TripoSR não está nesta pasta ($alvo). Nada foi apagado."; return }
$item = Get-Item -LiteralPath $alvo -Force
if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { Write-Host 'A pasta é um atalho para outro lugar. Nada foi apagado.' -ForegroundColor Yellow; return }
if (-not (Test-Path -LiteralPath (Join-Path $alvo 'instalar-triposr.ps1'))) { Write-Host 'A pasta não parece ser a do TripoSR. Nada foi apagado.' -ForegroundColor Yellow; return }
$raiz = $item.FullName + '\'
$usando = @(Get-CimInstance Win32_Process | Where-Object { $_.ProcessId -ne $PID -and (($_.ExecutablePath -and $_.ExecutablePath.StartsWith($raiz, 'OrdinalIgnoreCase')) -or ($_.Name -eq 'powershell.exe' -and $_.CommandLine -like '*instalar-triposr.ps1*')) })
if ($usando.Count) { Write-Host 'O TripoSR está em uso ou ainda instalando. Feche a janela da instalação e o motor e tente de novo. Nada foi apagado.' -ForegroundColor Yellow; return }
$gb = (Get-ChildItem -LiteralPath $alvo -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1GB
Write-Host "Vou apagar esta pasta, com $('{0:N1}' -f $gb) GB:" -ForegroundColor Cyan
Write-Host "  $($item.FullName)"
Write-Host 'Ficam como estão: os outros modelos, as configurações e os objetos 3D já gerados.'
$r = if ($env:MOTOR_RESPOSTA) { $env:MOTOR_RESPOSTA } else { Read-Host 'Digite S para apagar' }
if ($r -notmatch '^[sS]') { Write-Host 'Cancelado. Nada foi apagado.'; return }
Remove-Item -LiteralPath $alvo -Recurse -Force -ErrorAction SilentlyContinue
if (Test-Path -LiteralPath $alvo) { Write-Host 'Parte dos arquivos estava em uso e ficou. Reinicie o computador e abra este arquivo de novo.' -ForegroundColor Yellow }
else { Write-Host 'Pronto: o TripoSR foi removido.' -ForegroundColor Green }
