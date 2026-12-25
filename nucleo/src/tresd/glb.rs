//! O mínimo do formato `.glb` (glTF 2.0 binário) que o motor precisa: conferir que o arquivo é mesmo um modelo (o que
//! vem da internet não é confiável), contar vértices e triângulos e tirar as texturas embutidas.

use serde_json::Value;

/// O que a tela mostra do arquivo.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Resumo {
    pub malhas: u32,
    pub vertices: u64,
    pub triangulos: u64,
    pub texturas: u32,
}

/// Uma imagem embutida: para que serve (cor, normal…), extensão e bytes.
pub struct Textura {
    pub nome: String,
    pub extensao: &'static str,
    pub bytes: Vec<u8>,
}

pub(super) struct Glb<'a> {
    pub json: Value,
    pub bin: &'a [u8],
}

fn u32_le(b: &[u8], i: usize) -> Option<usize> {
    b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
}

pub(super) fn abrir(b: &[u8]) -> Result<Glb<'_>, String> {
    let ruim = |m: &str| format!("o arquivo não é um .glb válido ({m})");
    if !b.starts_with(b"glTF") {
        return Err(ruim("sem o cabeçalho glTF"));
    }
    if u32_le(b, 4) != Some(2) {
        return Err(ruim("não é a versão 2"));
    }
    let (mut pos, mut json, mut bin) = (12, None, &b[0..0]);
    while let (Some(n), Some(tipo)) = (u32_le(b, pos), b.get(pos + 4..pos + 8)) {
        let ini = pos + 8;
        let bloco = ini.checked_add(n).and_then(|fim| b.get(ini..fim)).ok_or_else(|| ruim("cortado no meio"))?;
        match tipo {
            b"JSON" if json.is_none() => json = Some(serde_json::from_slice::<Value>(bloco).map_err(|_| ruim("o JSON não abre"))?),
            b"BIN\0" if bin.is_empty() => bin = bloco,
            _ => {}
        }
        pos = ini + n;
    }
    Ok(Glb { json: json.ok_or_else(|| ruim("sem o bloco JSON"))?, bin })
}

fn lista<'a>(v: &'a Value, campo: &str) -> &'a [Value] {
    v[campo].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Confere e resume. Erro = não é um modelo que dê para usar.
pub fn conferir(b: &[u8]) -> Result<Resumo, String> {
    let g = abrir(b)?;
    let acessores = lista(&g.json, "accessors");
    let quantos = |i: &Value| i.as_u64().and_then(|i| acessores.get(i as usize)).and_then(|a| a["count"].as_u64()).unwrap_or(0);
    let malhas = lista(&g.json, "meshes");
    let mut r = Resumo { malhas: malhas.len() as u32, texturas: lista(&g.json, "images").len() as u32, ..Default::default() };
    for p in malhas.iter().flat_map(|m| lista(m, "primitives")) {
        let v = quantos(&p["attributes"]["POSITION"]);
        r.vertices += v;
        // modo 4 (o padrão) = triângulos soltos; sem índices, cada 3 vértices são um
        if p["mode"].as_u64().unwrap_or(4) == 4 {
            r.triangulos += if p["indices"].is_u64() { quantos(&p["indices"]) } else { v } / 3;
        }
    }
    if r.vertices == 0 { Err("o .glb não tem nenhuma malha".into()) } else { Ok(r) }
}

/// Para que serve cada imagem, pelo primeiro material que a usa.
fn papeis(j: &Value) -> std::collections::HashMap<u64, &'static str> {
    let mut m = std::collections::HashMap::new();
    let imagem = |t: &Value| t["index"].as_u64().and_then(|i| lista(j, "textures").get(i as usize)).and_then(|t| t["source"].as_u64());
    for mat in lista(j, "materials") {
        let pbr = &mat["pbrMetallicRoughness"];
        for (t, nome) in [
            (&pbr["baseColorTexture"], "cor"),
            (&pbr["metallicRoughnessTexture"], "metal-rugosidade"),
            (&mat["normalTexture"], "normal"),
            (&mat["occlusionTexture"], "oclusao"),
            (&mat["emissiveTexture"], "emissao"),
        ] {
            if let Some(i) = imagem(t) {
                m.entry(i).or_insert(nome);
            }
        }
    }
    m
}

/// As texturas PNG/JPEG/WebP embutidas (as que apontam para fora do arquivo são ignoradas).
pub fn texturas(b: &[u8]) -> Vec<Textura> {
    let Ok(g) = abrir(b) else { return Vec::new() };
    let papeis = papeis(&g.json);
    let vistas = lista(&g.json, "bufferViews");
    let mut usados: std::collections::HashMap<String, u32> = Default::default();
    lista(&g.json, "images")
        .iter()
        .enumerate()
        .filter_map(|(i, im)| {
            let v = vistas.get(im["bufferView"].as_u64()? as usize)?;
            let ini = v["byteOffset"].as_u64().unwrap_or(0) as usize;
            let bytes = g.bin.get(ini..ini.checked_add(v["byteLength"].as_u64()? as usize)?)?;
            // a extensão vem do conteúdo, não do que o arquivo diz
            let extensao = match bytes {
                [0x89, b'P', b'N', b'G', ..] => "png",
                [0xFF, 0xD8, 0xFF, ..] => "jpg",
                [b'R', b'I', b'F', b'F', ..] => "webp",
                _ => return None,
            };
            let base = papeis.get(&(i as u64)).copied().unwrap_or("outra").to_string();
            let n = usados.entry(base.clone()).and_modify(|n| *n += 1).or_insert(1);
            let nome = if *n == 1 { base } else { format!("{base}-{n}") };
            Some(Textura { nome, extensao, bytes: bytes.to_vec() })
        })
        .collect()
}

/// Um `.glb` mínimo e válido (um triângulo, com uma textura): para os testes e o executor falso.
#[doc(hidden)]
pub fn exemplo() -> Vec<u8> {
    let png: &[u8] = &[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0];
    let mut bin: Vec<u8> = [0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0].iter().flat_map(|x| x.to_le_bytes()).collect();
    bin.extend_from_slice(png);
    let json = serde_json::json!({
        "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [{ "buffer": 0, "byteLength": 36 }, { "buffer": 0, "byteOffset": 36, "byteLength": png.len() }],
        "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 1, 0] }],
        "images": [{ "bufferView": 1, "mimeType": "image/png" }], "textures": [{ "source": 0 }],
        "materials": [{ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "material": 0 }] }],
    });
    let mut json = json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut b = b"glTF".to_vec();
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(&((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    for (tipo, dados) in [(b"JSON", &json), (b"BIN\0", &bin)] {
        b.extend_from_slice(&(dados.len() as u32).to_le_bytes());
        b.extend_from_slice(tipo);
        b.extend_from_slice(dados);
    }
    b
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn confere_resume_e_tira_texturas() {
        let b = exemplo();
        assert_eq!(conferir(&b).unwrap(), Resumo { malhas: 1, vertices: 3, triangulos: 1, texturas: 1 });
        let t = texturas(&b);
        assert_eq!((t.len(), t[0].nome.as_str(), t[0].extensao), (1, "cor", "png"));
        // o que não é um modelo é recusado, sem pânico
        for ruim in [&b"<html>erro</html>"[..], &b"glTF"[..], &b[..60], &b[..b.len() - 8]] {
            assert!(conferir(ruim).is_err());
            assert!(texturas(ruim).is_empty());
        }
    }
}
