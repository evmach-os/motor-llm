# Geradores dos cenários da comparação

Os cenários da tela **Comparar modelos** (`docs/PLANO_COMPARAR.md` §3) vêm destes scripts. Cada um tem o conteúdo
como dados em Python, **calcula** os esperados (contas, datas, feriados, força bruta nos quebra-cabeças) e grava um
arquivo em `nucleo/comparacao/cenarios/` (UTF-8 sem BOM, LF). Rodar de novo gera os mesmos bytes.

| Script | Grava |
|---|---|
| `gerar_conversa.py` | `conversa.json` |
| `gerar_json.py` | `json.json` |
| `gerar_escolher.py` | `escolher.json` |
| `gerar_ferramentas.py` | `ferramentas.json` |
| `gerar_traducao.py` | `traducao.json` |
| `gerar_raciocinio.py` | `raciocinio.json` |
| `..\gerar_imagens_comparacao.py` | `imagem.json`, as imagens em `nucleo/comparacao/imagens/` e `nucleo/src/comparacao_imagens.rs` |

**Não edite os `.json` à mão:** mude o gerador e rode de novo. O que o executor lê está embutido no executável, então
depois é preciso recompilar.

## Regenerar tudo e conferir

Na pasta do `motor-llm` (o venv `.venv-referencia` tem o Pillow, que só o gerador de imagens usa):

```powershell
$py = ".\.venv-referencia\Scripts\python.exe"
foreach ($t in "conversa", "json", "escolher", "ferramentas", "traducao", "raciocinio") { & $py ".\ferramentas\cenarios\gerar_$t.py" }
& $py .\ferramentas\gerar_imagens_comparacao.py
& $py .\ferramentas\conferir_cenarios.py              # todos os tipos; sai com 1 se houver erro
& $py .\ferramentas\conferir_cenarios.py json escolher  # só alguns
```

O `conferir_cenarios.py` confere o contrato, isto é, o que o executor em Rust lê:
- campos por tipo, ids únicos e o mínimo de 50 por tipo;
- conferências conhecidas, com os valores já normalizados;
- `esquema` em JSON Schema simples;
- `escolha_em` contido nas opções;
- `usou_ferramenta` contido em `ferramentas_internas`;
- esperado que não aparece na pergunta;
- imagens existentes e listadas no `.rs`.
