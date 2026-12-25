"""Extrai a referência embutida da comparação de modelos: a entrada do Gemma 4 E4B de um `resultado.json` (com a máquina
e a data da medição) para `nucleo/comparacao/referencia/gemma-4-E4B-it.json`. Depois, recompile (vai embutida).

  python ferramentas/extrair_referencia.py <resultado.json> [modelo]
"""
import json
import pathlib
import sys

r = json.load(open(sys.argv[1], encoding="utf-8"))
modelo = sys.argv[2] if len(sys.argv) > 2 else "gemma-4-E4B-it"
m = next((x for x in r["modelos"] if x["modelo"] == modelo), None)
if m is None or m.get("erro") or m.get("referencia"):
    sys.exit(f"{modelo} não rodou nesta rodada (ou veio da própria referência)")
if r["config"].get("pensar"):
    sys.exit("a referência é medida sem raciocínio (pensar = false)")
saida = {
    "modelo": m["modelo"],
    "dispositivo": m["dispositivo"],
    "precisao": m["precisao"],
    "carga_ms": m.get("carga_ms", 0),
    "medido_em_unix_ms": r["inicio_unix_ms"],
    "maquina": r["maquina"],
    "rodada": r["id"],
    "cenarios": m["cenarios"],
}
destino = pathlib.Path(__file__).resolve().parent.parent / "nucleo" / "comparacao" / "referencia" / f"{modelo}.json"
destino.write_text(json.dumps(saida, ensure_ascii=False, separators=(",", ":")), encoding="utf-8", newline="\n")
print(f"{destino} · {len(m['cenarios'])} cenários · {destino.stat().st_size // 1024} KB")
