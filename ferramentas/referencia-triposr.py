"""Confere o TripoSR nativo (motor/src/triposr) com o PyTorch oficial, camada a camada. Só para desenvolvimento.

Precisa de um ambiente à parte (o do README do TripoSR: torch, transformers==4.35.0, omegaconf, einops, trimesh, scipy,
scikit-image) e do código em https://github.com/VAST-AI-Research/TripoSR (commit 107cefd).

  cargo run --release -p motor --example triposr -- model.ckpt entrada.png nativo.glb 0 0 valores/
  python ferramentas/referencia-triposr.py --codigo TripoSR --pesos pasta --imagem entrada.png --valores valores --nativo nativo.glb
"""
import argparse, json, sys, time, types
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")
import numpy as np
import torch
import trimesh
from PIL import Image
from scipy.spatial import cKDTree
from skimage import measure

p = argparse.ArgumentParser()
for a in ("codigo", "pesos", "imagem", "valores", "nativo"):
    p.add_argument(f"--{a}", required=True)
p.add_argument("--dispositivo", default="cuda")
p.add_argument("--saida")
a = p.parse_args()


def cubos(volume, nivel):
    v, f, _, _ = measure.marching_cubes(volume.detach().cpu().numpy(), level=float(nivel))
    return torch.from_numpy(v[:, ::-1].copy()).float(), torch.from_numpy(f.astype(np.int64).copy())


sys.modules["torchmcubes"] = types.ModuleType("torchmcubes")
sys.modules["torchmcubes"].marching_cubes = cubos
for n in ("rembg", "imageio"):
    sys.modules[n] = types.ModuleType(n)
sys.path.insert(0, a.codigo)
from tsr.system import TSR  # noqa: E402

img = np.array(Image.open(a.imagem).convert("RGBA"))
ys, xs = np.nonzero(img[..., 3] > 0)
img = img[ys.min() : ys.max() + 1, xs.min() : xs.max() + 1]
lado = int(max(img.shape[:2]) / 0.85)
q = np.zeros((lado, lado, 4), np.uint8)
y0, x0 = (lado - img.shape[0]) // 2, (lado - img.shape[1]) // 2
q[y0 : y0 + img.shape[0], x0 : x0 + img.shape[1]] = img
f = q.astype(np.float32) / 255
entrada = Image.fromarray(((f[..., :3] * f[..., 3:] + (1 - f[..., 3:]) * 0.5) * 255).astype(np.uint8))

t = time.time()
m = TSR.from_pretrained(a.pesos, "config.yaml", "model.ckpt")
m.renderer.set_chunk_size(8192)
m.to(a.dispositivo)
oficial = {}
# por padrão as convoluções do PyTorch na placa arredondam para TF32 (10 bits): só os planos sairiam com erro de 1,7e-4
torch.backends.cudnn.allow_tf32 = False


def gancho(nome, muda=lambda x: x):
    def g(_, entrada, saida):
        s = saida[0] if isinstance(saida, tuple) else saida
        oficial[nome] = muda(s.detach()).float().cpu().contiguous().numpy().ravel()

    return g


vit = m.image_tokenizer.model
vit.embeddings.register_forward_hook(gancho("vit.entrada"))
for i, c in enumerate(vit.encoder.layer):
    c.register_forward_hook(gancho(f"vit.{i}"))
vit.layernorm.register_forward_hook(gancho("vit.saida"))
m.backbone.proj_in.register_forward_hook(gancho("triplano.entrada"))
for i, c in enumerate(m.backbone.transformer_blocks):
    c.register_forward_hook(gancho(f"triplano.{i}"))
m.post_processor.register_forward_hook(gancho("planos", lambda s: s[0].permute(0, 2, 3, 1)))
with torch.no_grad():
    cod = m([entrada], device=a.dispositivo)
    r = 256
    eixo = torch.linspace(0, 1, r) * 2 * 0.87 - 0.87
    g = torch.stack(torch.meshgrid(eixo, eixo, eixo, indexing="ij"), -1).reshape(-1, 3).to(a.dispositivo)
    oficial["densidade"] = m.renderer.query_triplane(m.decoder, g, cod[0])["density_act"].cpu().numpy().ravel()
    malha = m.extract_mesh(cod, True, resolution=r)[0]
print(f"oficial em {time.time() - t:.1f} s")
if a.dispositivo == "cuda":
    print(f"pico do PyTorch: {torch.cuda.max_memory_allocated() / 2**30:.2f} GB")

print(f"{'ponto':18} {'erro máx.':>10} {'erro relativo':>14}")
for nome, o in oficial.items():
    n = np.fromfile(Path(a.valores) / f"{nome}.f32", np.float32)
    assert n.shape == o.shape, (nome, n.shape, o.shape)
    if nome == "densidade":
        n, o = np.log(n), np.log(o)  # a densidade é uma exponencial: compara o expoente
        print("grade: pontos de lados diferentes do nível:", int(((n > np.log(25)) != (o > np.log(25))).sum()), "de", n.size)
    print(f"{nome:18} {np.abs(n - o).max():10.2e} {np.linalg.norm(n - o) / np.linalg.norm(o):14.2e}")

malha.apply_transform(np.array([[0, 1, 0, 0], [0, 0, 1, 0], [1, 0, 0, 0], [0, 0, 0, 1]], float))
if malha.volume < 0:
    malha.invert()
if a.saida:
    malha.export(a.saida)
nat = trimesh.load(a.nativo, force="mesh", process=False)
print("triângulos oficial/nativo:", len(malha.faces), len(nat.faces), "volume:", round(malha.volume, 5), round(nat.volume, 5), "fechada:", malha.is_watertight, nat.is_watertight)
d1, i1 = cKDTree(nat.vertices).query(malha.vertices)
d2, _ = cKDTree(malha.vertices).query(nat.vertices)
print(f"distância entre as malhas (1 célula = {2 * 0.87 / 255:.5f}): média {np.r_[d1, d2].mean():.6f}, máxima {max(d1.max(), d2.max()):.6f}")
c1 = np.asarray(malha.visual.vertex_colors)[:, :3] / 255.0
b = Path(a.nativo).read_bytes()  # a cor direto do arquivo: o trimesh a reduz a 8 bits
n = int.from_bytes(b[12:16], "little")
j = json.loads(b[20 : 20 + n])
c = j["accessors"][j["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"]]
s = np.frombuffer(b, "<u2", c["count"] * 4, 28 + n + c["byteOffset"]).reshape(-1, 4)[:, :3] / 65535.0
s = np.where(s <= 0.0031308, s * 12.92, 1.055 * s ** (1 / 2.4) - 0.055)
print(f"cor: diferença média {np.abs(c1 - s[i1]).mean():.5f}, máxima {np.abs(c1 - s[i1]).max():.5f} (de 0 a 1)")
