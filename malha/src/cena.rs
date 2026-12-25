//! O modelo na memória: ler de um `.glb` (tudo o que ele desenha, já na posição final) e gravar outro.

use crate::conta::*;
use serde_json::{Value, json};
use std::collections::HashMap;

pub struct Imagem {
    pub largura: usize,
    pub altura: usize,
    pub px: Vec<[u8; 4]>,
}

#[derive(Clone)]
pub struct Material {
    pub cor: [f32; 4],
    pub metal: f32,
    pub rugosidade: f32,
    pub emissao: V3,
    pub forca_relevo: f32,
    pub forca_oclusao: f32,
    pub tex_cor: Option<usize>,
    /// verde = rugosidade, azul = metal
    pub tex_mr: Option<usize>,
    pub tex_relevo: Option<usize>,
    pub tex_oclusao: Option<usize>,
    pub tex_emissao: Option<usize>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            cor: [1.0; 4],
            metal: 1.0,
            rugosidade: 1.0,
            emissao: [0.0; 3],
            forca_relevo: 1.0,
            forca_oclusao: 1.0,
            tex_cor: None,
            tex_mr: None,
            tex_relevo: None,
            tex_oclusao: None,
            tex_emissao: None,
        }
    }
}

#[derive(Default)]
pub struct Cena {
    pub pos: Vec<V3>,
    pub nor: Vec<V3>,
    pub uv: Vec<[f32; 2]>,
    /// vazio = sem tangentes no arquivo
    pub tan: Vec<[f32; 4]>,
    /// vazio = sem cor por vértice
    pub cor: Vec<[f32; 4]>,
    pub faces: Vec<[u32; 3]>,
    /// o material de cada triângulo
    pub mat: Vec<u32>,
    pub materiais: Vec<Material>,
    pub imagens: Vec<Imagem>,
}

fn lista<'a>(v: &'a Value, campo: &str) -> &'a [Value] {
    v[campo].as_array().map(Vec::as_slice).unwrap_or_default()
}

struct Arquivo<'a> {
    j: Value,
    bin: &'a [u8],
}

const RUIM: &str = "o arquivo não é um .glb que dê para otimizar";
/// Acima disto a memória deste computador não aguenta com folga.
const MAX_FACES: usize = 20_000_000;

impl<'a> Arquivo<'a> {
    fn abrir(b: &'a [u8]) -> Result<Self, String> {
        let u = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
        if !b.starts_with(b"glTF") || u(4) != Some(2) {
            return Err(format!("{RUIM} (precisa ser glTF 2.0 binário)"));
        }
        let (mut p, mut j, mut bin) = (12, None, &b[0..0]);
        while let (Some(n), Some(tipo)) = (u(p), b.get(p + 4..p + 8)) {
            let bloco = (p + 8).checked_add(n).and_then(|f| b.get(p + 8..f)).ok_or_else(|| format!("{RUIM} (cortado no meio)"))?;
            match tipo {
                b"JSON" if j.is_none() => j = Some(serde_json::from_slice(bloco).map_err(|_| format!("{RUIM} (o JSON não abre)"))?),
                b"BIN\0" if bin.is_empty() => bin = bloco,
                _ => {}
            }
            p += 8 + n;
        }
        Ok(Self { j: j.ok_or_else(|| format!("{RUIM} (sem o JSON)"))?, bin })
    }

    fn vista(&self, i: &Value) -> Option<(&'a [u8], Option<usize>)> {
        let v = lista(&self.j, "bufferViews").get(i.as_u64()? as usize)?;
        if v["buffer"].as_u64().unwrap_or(0) != 0 {
            return None;
        }
        let ini = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let b = self.bin.get(ini..ini.checked_add(v["byteLength"].as_u64()? as usize)?)?;
        Some((b, v["byteStride"].as_u64().map(|x| x as usize)))
    }

    /// As linhas de um acessor: cada elemento vira `N` números, e o que falta fica como em `base`.
    fn ler<const N: usize>(&self, i: &Value, base: [f64; N]) -> Option<Vec<[f64; N]>> {
        let a = lista(&self.j, "accessors").get(i.as_u64()? as usize)?;
        if a["sparse"].is_object() {
            return None;
        }
        let colunas = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        let tipo = a["componentType"].as_u64()?;
        let (tam, max) = match tipo {
            5120 => (1, 127.0),
            5121 => (1, 255.0),
            5122 => (2, 32767.0),
            5123 => (2, 65535.0),
            5125 | 5126 => (4, 1.0),
            _ => return None,
        };
        let max = if a["normalized"].as_bool() == Some(true) { max } else { 1.0 };
        let (b, passo) = self.vista(&a["bufferView"])?;
        let b = b.get(a["byteOffset"].as_u64().unwrap_or(0) as usize..)?;
        let passo = passo.unwrap_or(colunas * tam);
        let n = a["count"].as_u64()? as usize;
        if n == 0 {
            return Some(Vec::new());
        }
        // a conta de antes de reservar memória: o tamanho vem do arquivo
        if (n - 1).checked_mul(passo)?.checked_add(colunas * tam)? > b.len() {
            return None;
        }
        Some(
            (0..n)
                .map(|k| {
                    let mut l = base;
                    for (c, x) in l.iter_mut().enumerate().take(colunas) {
                        let q = &b[k * passo + c * tam..][..tam];
                        *x = match tipo {
                            5120 => (q[0] as i8 as f64 / max).max(-1.0),
                            5121 => q[0] as f64 / max,
                            5122 => (i16::from_le_bytes([q[0], q[1]]) as f64 / max).max(-1.0),
                            5123 => u16::from_le_bytes([q[0], q[1]]) as f64 / max,
                            5125 => u32::from_le_bytes([q[0], q[1], q[2], q[3]]) as f64,
                            _ => f32::from_le_bytes([q[0], q[1], q[2], q[3]]) as f64,
                        };
                    }
                    l
                })
                .collect(),
        )
    }
}

type M4 = [[f64; 4]; 4]; // colunas

fn produto(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|c| std::array::from_fn(|l| (0..4).map(|k| a[k][l] * b[c][k]).sum()))
}

fn matriz(no: &Value) -> M4 {
    let n = |campo: &str, i: usize, padrao: f64| no[campo][i].as_f64().unwrap_or(padrao);
    if no["matrix"].is_array() {
        return std::array::from_fn(|c| std::array::from_fn(|l| n("matrix", c * 4 + l, if c == l { 1.0 } else { 0.0 })));
    }
    let [x, y, z, w] = std::array::from_fn(|i| n("rotation", i, if i == 3 { 1.0 } else { 0.0 }));
    let e: [f64; 3] = std::array::from_fn(|i| n("scale", i, 1.0));
    [
        [(1.0 - 2.0 * (y * y + z * z)) * e[0], 2.0 * (x * y + z * w) * e[0], 2.0 * (x * z - y * w) * e[0], 0.0],
        [2.0 * (x * y - z * w) * e[1], (1.0 - 2.0 * (x * x + z * z)) * e[1], 2.0 * (y * z + x * w) * e[1], 0.0],
        [2.0 * (x * z + y * w) * e[2], 2.0 * (y * z - x * w) * e[2], (1.0 - 2.0 * (x * x + y * y)) * e[2], 0.0],
        [n("translation", 0, 0.0), n("translation", 1, 0.0), n("translation", 2, 0.0), 1.0],
    ]
}

impl Cena {
    pub fn ler(b: &[u8]) -> Result<Self, String> {
        let g = Arquivo::abrir(b)?;
        let j = &g.j;
        if !lista(j, "skins").is_empty() || !lista(j, "animations").is_empty() {
            return Err("este modelo tem esqueleto ou animação: por enquanto, só dá para otimizar objetos parados".into());
        }
        if let Some(e) = lista(j, "extensionsRequired").first().and_then(Value::as_str) {
            return Err(format!("este .glb usa um recurso que o otimizador não lê ({e}): exporte de novo sem compressão"));
        }
        if b.windows(21).any(|w| w == b"KHR_texture_transform") {
            return Err("este .glb repete ou desloca a textura (KHR_texture_transform), e o otimizador não lê isso: aplique as coordenadas antes de exportar".into());
        }
        let mut c = Cena::default();
        let mut usada: HashMap<u64, usize> = HashMap::new();
        for m in lista(j, "materials") {
            if m["alphaMode"].as_str().unwrap_or("OPAQUE") != "OPAQUE" {
                return Err("este modelo tem partes transparentes: por enquanto, só dá para otimizar objetos opacos".into());
            }
            let mut tex = |t: &Value| -> Result<Option<usize>, String> {
                let Some(i) = t["index"].as_u64() else { return Ok(None) };
                if t["texCoord"].as_u64().unwrap_or(0) != 0 {
                    return Err("este modelo usa mais de um jogo de coordenadas de textura, e o otimizador só lê o primeiro".into());
                }
                let fonte = lista(j, "textures").get(i as usize).and_then(|t| t["source"].as_u64());
                let Some(i) = fonte else { return Err("uma das texturas deste modelo está num formato que o otimizador não lê (use PNG, JPEG ou WebP)".into()) };
                if let Some(k) = usada.get(&i) {
                    return Ok(Some(*k));
                }
                let ruim = || "uma das texturas não está dentro do .glb, ou não abre".to_string();
                let (b, _) = g.vista(&lista(j, "images").get(i as usize).ok_or_else(ruim)?["bufferView"]).ok_or_else(ruim)?;
                let mut l = image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().map_err(|_| ruim())?;
                let mut limites = image::Limits::default();
                (limites.max_image_width, limites.max_image_height) = (Some(16_384), Some(16_384));
                l.limits(limites);
                let im = l.decode().map_err(|_| ruim())?.to_rgba8();
                c.imagens.push(Imagem { largura: im.width() as usize, altura: im.height() as usize, px: im.pixels().map(|p| p.0).collect() });
                usada.insert(i, c.imagens.len() - 1);
                Ok(Some(c.imagens.len() - 1))
            };
            let pbr = &m["pbrMetallicRoughness"];
            let f = |v: &Value, padrao: f32| v.as_f64().map_or(padrao, |x| x as f32);
            c.materiais.push(Material {
                cor: std::array::from_fn(|k| f(&pbr["baseColorFactor"][k], 1.0)),
                metal: f(&pbr["metallicFactor"], 1.0),
                rugosidade: f(&pbr["roughnessFactor"], 1.0),
                emissao: std::array::from_fn(|k| f(&m["emissiveFactor"][k], 0.0) * f(&m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"], 1.0)),
                forca_relevo: f(&m["normalTexture"]["scale"], 1.0),
                forca_oclusao: f(&m["occlusionTexture"]["strength"], 1.0),
                tex_cor: tex(&pbr["baseColorTexture"])?,
                tex_mr: tex(&pbr["metallicRoughnessTexture"])?,
                tex_relevo: tex(&m["normalTexture"])?,
                tex_oclusao: tex(&m["occlusionTexture"])?,
                tex_emissao: tex(&m["emissiveTexture"])?,
            });
        }
        // o último é o de quem não diz qual usa
        c.materiais.push(Material { metal: 0.0, ..Default::default() });

        const UM: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let nos = lista(j, "nodes");
        let cenas = lista(j, "scenes");
        let raizes: Vec<u64> = match cenas.get(j["scene"].as_u64().unwrap_or(0) as usize) {
            Some(s) => lista(s, "nodes").iter().filter_map(Value::as_u64).collect(),
            None => (0..nos.len() as u64).filter(|i| !nos.iter().any(|n| lista(n, "children").iter().any(|f| f.as_u64() == Some(*i)))).collect(),
        };
        let mut pilha: Vec<(u64, M4, u32)> = raizes.into_iter().map(|i| (i, UM, 0)).collect();
        let mut vistos = 0;
        while let Some((i, pai, fundo)) = pilha.pop() {
            let Some(no) = nos.get(i as usize) else { continue };
            vistos += 1;
            if fundo > 256 || vistos > 100_000 {
                return Err(format!("{RUIM} (peças demais, ou em círculo)"));
            }
            let m = produto(&pai, &matriz(no));
            pilha.extend(lista(no, "children").iter().filter_map(Value::as_u64).map(|f| (f, m, fundo + 1)));
            if let Some(malha) = no["mesh"].as_u64().and_then(|k| lista(j, "meshes").get(k as usize)) {
                for p in lista(malha, "primitives") {
                    c.juntar(&g, p, &m)?;
                }
            }
        }
        if c.faces.is_empty() {
            return Err("o .glb não tem nenhuma malha de triângulos".into());
        }
        // o que só uma parte das peças tem vale para todas: o resto fica com o valor neutro
        if c.cor.iter().all(|x| *x == [1.0; 4]) {
            c.cor.clear();
        }
        if c.tan.iter().any(|t| t[3] == 0.0) {
            c.tan.clear();
        }
        Ok(c)
    }

    fn juntar(&mut self, g: &Arquivo<'_>, p: &Value, m: &M4) -> Result<(), String> {
        if p["mode"].as_u64().unwrap_or(4) != 4 {
            return Err("este modelo tem partes que não são triângulos soltos (linhas, pontos ou tiras): exporte de novo como triângulos".into());
        }
        if !lista(p, "targets").is_empty() {
            return Err("este modelo tem formas que mudam (shape keys): por enquanto, só dá para otimizar objetos parados".into());
        }
        let ruim = |o: &str| -> String { format!("{RUIM} ({o})") };
        let at = &p["attributes"];
        let pos = g.ler(&at["POSITION"], [0.0; 3]).ok_or_else(|| ruim("os pontos não abrem"))?;
        let n = pos.len();
        let base = self.pos.len() as u32;
        let indices: Vec<u32> = if p["indices"].is_null() {
            (0..n as u32).collect()
        } else {
            g.ler(&p["indices"], [0.0; 1]).ok_or_else(|| ruim("os triângulos não abrem"))?.iter().map(|x| x[0] as u32).collect()
        };
        if indices.iter().any(|i| *i as usize >= n) {
            return Err(ruim("um triângulo aponta para fora da malha"));
        }
        if pos.iter().flatten().any(|x| !x.is_finite()) {
            return Err(ruim("há pontos sem posição"));
        }
        if self.faces.len() + indices.len() / 3 > MAX_FACES {
            return Err(format!("a malha é grande demais: até {} milhões de triângulos", MAX_FACES / 1_000_000));
        }
        let eixo = |k: usize| [m[k][0], m[k][1], m[k][2]];
        let (a, b, c) = (eixo(0), eixo(1), eixo(2));
        let x = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        // as normais giram pela matriz dos cofatores, que aguenta escala diferente em cada eixo
        let cof = [x(b, c), x(c, a), x(a, b)];
        let espelho = (0..3).map(|k| a[k] * cof[0][k]).sum::<f64>() < 0.0;
        let sinal = if espelho { -1.0 } else { 1.0 };
        let aplicar = |e: &[[f64; 3]; 3], v: [f64; 3]| -> V3 { std::array::from_fn(|l| (e[0][l] * v[0] + e[1][l] * v[1] + e[2][l] * v[2]) as f32) };
        self.pos.extend(pos.iter().map(|v| std::array::from_fn::<f32, 3, _>(|l| (a[l] * v[0] + b[l] * v[1] + c[l] * v[2] + m[3][l]) as f32)));
        let faces: Vec<[u32; 3]> = indices.as_chunks::<3>().0.iter().map(|f| if espelho { [f[0], f[2], f[1]] } else { *f }.map(|i| i + base)).collect();
        match g.ler(&at["NORMAL"], [0.0; 3]).filter(|v| v.len() == n) {
            Some(v) => self.nor.extend(v.iter().map(|v| vezes(unitario(aplicar(&cof, *v)), sinal as f32))),
            None => {
                self.nor.resize(base as usize + n, [0.0; 3]);
                for f in &faces {
                    let v = f.map(|i| self.pos[i as usize]);
                    let q = cruz(menos(v[1], v[0]), menos(v[2], v[0]));
                    for i in f {
                        self.nor[*i as usize] = soma(self.nor[*i as usize], q);
                    }
                }
                self.nor[base as usize..].iter_mut().for_each(|v| *v = unitario(*v));
            }
        }
        let quadro = |v: Vec<[f64; 4]>| v.into_iter().map(|x| x.map(|y| y as f32));
        self.uv.extend(g.ler(&at["TEXCOORD_0"], [0.0; 2]).filter(|v| v.len() == n).unwrap_or_else(|| vec![[0.0; 2]; n]).iter().map(|v| v.map(|x| x as f32)));
        self.cor.extend(quadro(g.ler(&at["COLOR_0"], [1.0; 4]).filter(|v| v.len() == n).unwrap_or_else(|| vec![[1.0; 4]; n])));
        self.tan.extend(g.ler(&at["TANGENT"], [0.0; 4]).filter(|v| v.len() == n).unwrap_or_else(|| vec![[0.0; 4]; n]).iter().map(|t| {
            let d = unitario(aplicar(&[a, b, c], [t[0], t[1], t[2]]));
            [d[0], d[1], d[2], (t[3] * sinal) as f32]
        }));
        let ultimo = self.materiais.len() - 1;
        let mat = p["material"].as_u64().map_or(ultimo, |i| (i as usize).min(ultimo)) as u32;
        self.mat.extend(std::iter::repeat_n(mat, faces.len()));
        self.faces.extend(faces);
        Ok(())
    }

    /// Os cantos da caixa que contém tudo.
    pub fn caixa(&self) -> (V3, V3) {
        self.pos.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), p| (std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))))
    }

    /// Um `.glb` com um material só. Esperadas: tangentes e, nesta ordem, as imagens cor, metal-rugosidade (com a oclusão no
    /// vermelho, se `forca_oclusao` > 0), relevo e, se houver, emissão.
    pub fn gravar(&self, png: &[Vec<u8>], oclusao: bool) -> Vec<u8> {
        let mut bin: Vec<u8> = Vec::new();
        let (mut vistas, mut acessores) = (Vec::new(), Vec::new());
        let mut bloco = |b: &[u8], alvo: Option<u32>| {
            bin.resize(bin.len().next_multiple_of(4), 0);
            let mut v = json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": b.len() });
            if let Some(a) = alvo {
                v["target"] = json!(a);
            }
            bin.extend_from_slice(b);
            vistas.push(v);
            vistas.len() - 1
        };
        fn bytes<const N: usize>(v: &[[f32; N]]) -> Vec<u8> {
            v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect()
        }
        let n = self.pos.len();
        let (min, max) = self.caixa();
        acessores.push(json!({ "bufferView": bloco(&bytes(&self.pos), Some(34962)), "componentType": 5126, "count": n, "type": "VEC3", "min": min, "max": max }));
        for (b, tipo) in [(bytes(&self.nor), "VEC3"), (bytes(&self.tan), "VEC4"), (bytes(&self.uv), "VEC2")] {
            acessores.push(json!({ "bufferView": bloco(&b, Some(34962)), "componentType": 5126, "count": n, "type": tipo }));
        }
        // dois bytes por índice quando cabem: metade da memória
        let curto = n <= 65_535;
        let ind: Vec<u8> = self.faces.iter().flatten().flat_map(|i| if curto { (*i as u16).to_le_bytes().to_vec() } else { i.to_le_bytes().to_vec() }).collect();
        acessores.push(json!({ "bufferView": bloco(&ind, Some(34963)), "componentType": if curto { 5123 } else { 5125 }, "count": self.faces.len() * 3, "type": "SCALAR" }));
        let imagens: Vec<Value> = png.iter().map(|p| json!({ "bufferView": bloco(p, None), "mimeType": "image/png" })).collect();
        let mut mat = json!({
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 }, "metallicRoughnessTexture": { "index": 1 }, "metallicFactor": 1.0, "roughnessFactor": 1.0 },
            "normalTexture": { "index": 2 },
        });
        if oclusao {
            mat["occlusionTexture"] = json!({ "index": 1 });
        }
        if png.len() > 3 {
            mat["emissiveTexture"] = json!({ "index": 3 });
            mat["emissiveFactor"] = json!([1.0, 1.0, 1.0]);
        }
        bin.resize(bin.len().next_multiple_of(4), 0);
        let j = json!({
            "asset": { "version": "2.0", "generator": "EvMach Motor LLM (otimizar para jogo)" },
            "scene": 0,
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1, "TANGENT": 2, "TEXCOORD_0": 3 }, "indices": 4, "material": 0 }] }],
            "materials": [mat],
            "samplers": [{ "magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071 }],
            "textures": (0..png.len()).map(|i| json!({ "sampler": 0, "source": i })).collect::<Vec<_>>(),
            "images": imagens,
            "accessors": acessores,
            "bufferViews": vistas,
            "buffers": [{ "byteLength": bin.len() }],
        });
        let mut j: Vec<u8> = serde_json::to_vec(&j).unwrap_or_default();
        j.resize(j.len().next_multiple_of(4), b' ');
        let mut s = Vec::with_capacity(28 + j.len() + bin.len());
        s.extend_from_slice(b"glTF");
        for x in [2u32, (28 + j.len() + bin.len()) as u32, j.len() as u32] {
            s.extend_from_slice(&x.to_le_bytes());
        }
        s.extend_from_slice(b"JSON");
        s.extend_from_slice(&j);
        s.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        s.extend_from_slice(b"BIN\0");
        s.extend_from_slice(&bin);
        s
    }
}

/// Uma textura com as versões reduzidas (cada uma com metade do lado), em números lineares.
pub struct Textura {
    niveis: Vec<(usize, usize, Vec<[f32; 4]>)>,
}

impl Textura {
    /// `cor`: os valores estão em sRGB.
    pub fn nova(im: &Imagem, cor: bool) -> Self {
        let tabela: Vec<f32> = (0..256).map(|i| if cor { linear(i as f32 / 255.0) } else { i as f32 / 255.0 }).collect();
        let base = im.px.iter().map(|p| [tabela[p[0] as usize], tabela[p[1] as usize], tabela[p[2] as usize], p[3] as f32 / 255.0]).collect();
        let mut niveis = vec![(im.largura, im.altura, base)];
        while let Some((l, a, px)) = niveis.last().filter(|n: &&(usize, usize, Vec<[f32; 4]>)| n.0 > 1 || n.1 > 1) {
            let (nl, na) = ((l / 2).max(1), (a / 2).max(1));
            let novo = (0..nl * na)
                .map(|i| {
                    let (x, y) = (i % nl * 2, i / nl * 2);
                    let p = |dx: usize, dy: usize| px[(y + dy).min(a - 1) * l + (x + dx).min(l - 1)];
                    let q = [p(0, 0), p(1, 0), p(0, 1), p(1, 1)];
                    std::array::from_fn(|k| (q[0][k] + q[1][k] + q[2][k] + q[3][k]) / 4.0)
                })
                .collect();
            niveis.push((nl, na, novo));
        }
        Self { niveis }
    }

    pub fn lados(&self) -> (usize, usize) {
        (self.niveis[0].0, self.niveis[0].1)
    }

    /// `reduzir`: quantos pontos da textura cabem num ponto da tela (1 = tamanho natural).
    pub fn ver(&self, uv: [f32; 2], reduzir: f32) -> [f32; 4] {
        let n = (reduzir.max(1.0).log2().round() as usize).min(self.niveis.len() - 1);
        let (l, a, px) = &self.niveis[n];
        let (x, y) = ((uv[0] - uv[0].floor()) * *l as f32 - 0.5, (uv[1] - uv[1].floor()) * *a as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let volta = |v: f32, n: usize| (v as i64).rem_euclid(n as i64) as usize;
        let (x0, x1, y0, y1) = (volta(x.floor(), *l), volta(x.floor() + 1.0, *l), volta(y.floor(), *a), volta(y.floor() + 1.0, *a));
        let (p, q, r, s) = (px[y0 * l + x0], px[y0 * l + x1], px[y1 * l + x0], px[y1 * l + x1]);
        std::array::from_fn(|k| (p[k] * (1.0 - fx) + q[k] * fx) * (1.0 - fy) + (r[k] * (1.0 - fx) + s[k] * fx) * fy)
    }
}
