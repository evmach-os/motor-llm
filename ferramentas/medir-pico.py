"""Roda um programa e mede o pico de VRAM (só dele, pelo contador do Windows) e de RAM, com o tempo.

    python medir-pico.py [--json arquivo] -- programa args...

VRAM: "GPU Process Memory / Dedicated Usage" do processo, a cada ~50 ms (inclui o contexto do CUDA). RAM: o pico do
working set que o próprio Windows guarda. Só a biblioteca padrão.
"""
import ctypes as C, json, subprocess, sys, time
from ctypes import wintypes as W

sys.stdout.reconfigure(encoding="utf-8")
pdh, k32 = C.WinDLL("pdh"), C.WinDLL("kernel32")


class Valor(C.Structure):
    _fields_ = [("nome", W.LPWSTR), ("status", W.DWORD), ("v", C.c_longlong)]


class Mem(C.Structure):
    _fields_ = [("cb", W.DWORD), ("faltas", W.DWORD)] + [(n, C.c_size_t) for n in ("pico_ws", "ws", "a", "b", "c", "d", "commit", "pico_commit")]


def vram(q, c):
    if pdh.PdhCollectQueryData(q):
        return 0
    n, k = W.DWORD(0), W.DWORD(0)
    pdh.PdhGetFormattedCounterArrayW(c, 0x400, C.byref(n), C.byref(k), None)
    if not n.value:
        return 0
    buf = C.create_string_buffer(n.value)
    if pdh.PdhGetFormattedCounterArrayW(c, 0x400, C.byref(n), C.byref(k), buf):
        return 0
    return sum(x.v for x in C.cast(buf, C.POINTER(Valor))[: k.value] if x.status in (0, 1))


i = sys.argv.index("--")
saida = sys.argv[2] if sys.argv[1] == "--json" else None
t0 = time.time()
p = subprocess.Popen(sys.argv[i + 1 :])
q, c = C.c_void_p(), C.c_void_p()
pdh.PdhOpenQueryW(None, None, C.byref(q))
pdh.PdhAddEnglishCounterW(q, f"\\GPU Process Memory(pid_{p.pid}_*)\\Dedicated Usage", None, C.byref(c))
pico, amostras = 0, 0
while p.poll() is None:
    pico, amostras = max(pico, vram(q, c)), amostras + 1
    time.sleep(0.05)
m = Mem(cb=C.sizeof(Mem))
k32.K32GetProcessMemoryInfo(W.HANDLE(int(p._handle)), C.byref(m), m.cb)
r = dict(segundos=round(time.time() - t0, 1), codigo=p.returncode, vram_gib=round(pico / 2**30, 2), ram_gib=round(m.pico_ws / 2**30, 2), commit_gib=round(m.pico_commit / 2**30, 2), amostras=amostras)
print("medida:", json.dumps(r))
if saida:
    open(saida, "w").write(json.dumps(r))
sys.exit(p.returncode)
