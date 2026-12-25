# Baixa do Hugging Face o código oficial do LFM3 (Liquid AI), usado só por ferramentas/referencia.py para conferir o motor.
# Ele não fica no repositório: segue a LFM Open License v1.0, que você aceita ao baixar. As revisões são as que o motor reproduz.
param([string]$Destino = (Join-Path $PSScriptRoot '..\referencias-modelos'))
$ErrorActionPreference = 'Stop'
$comuns = 'LICENSE', 'configuration_lfm3.py', 'lfm3_conv.py', 'modeling_lfm3.py'
$modelos = @(
  @{ nome = 'LFM3-1.7B'; revisao = 'f382538cba9c99c6706a608e91c567c7b530b751'
     arquivos = $comuns + @('chat_template.jinja', 'config.json', 'generation_config.json', 'tokenizer_config.json') }
  @{ nome = 'LFM3-VL-2B'; revisao = '2c4698d322e04fd09df81e41d9a21dbe88b438ea'
     arquivos = $comuns + @('configuration_lfm3_vl.py', 'image_processing_lfm3_vl.py', 'modeling_lfm3_vl.py', 'processing_lfm3_vl.py', 'video_processing_lfm3_vl.py') }
)
foreach ($m in $modelos) {
  $pasta = Join-Path $Destino $m.nome
  New-Item -ItemType Directory -Force $pasta | Out-Null
  foreach ($a in $m.arquivos) {
    Invoke-WebRequest -UseBasicParsing "https://huggingface.co/LiquidAI/$($m.nome)/resolve/$($m.revisao)/$a" -OutFile (Join-Path $pasta $a)
  }
  Write-Host "$($m.nome): $($m.arquivos.Count) arquivos em $pasta"
}
