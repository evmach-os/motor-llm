use super::cabecalho::{Cabecalho, Tipo, ler};
use super::leitura::{Pedido, formato_do_nome, ler_do_disco, reconhecer};
use super::*;

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-cadastro-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn apontado(id: &str, funcao: &str, caminho: &Path) -> Adicionado {
    let c = caminho.to_string_lossy().to_string();
    Adicionado {
        id: id.into(),
        nome: id.into(),
        funcao: funcao.into(),
        origem: Origem::Local,
        caminho: c.clone(),
        partes: vec![Parte { caminho: c, bytes: caminho.metadata().map_or(0, |m| m.len()), ..Default::default() }],
        ..Default::default()
    }
}

fn texto_gguf(b: &mut Vec<u8>, s: &str) {
    b.extend((s.len() as u64).to_le_bytes());
    b.extend(s.as_bytes());
}

/// Um GGUF mínimo, com textos e tensores.
fn gguf(dados: &[(&str, &str)], tensores: &[&str]) -> Vec<u8> {
    let mut b = b"GGUF".to_vec();
    b.extend(3u32.to_le_bytes());
    b.extend((tensores.len() as u64).to_le_bytes());
    b.extend((dados.len() as u64).to_le_bytes());
    for (k, v) in dados {
        texto_gguf(&mut b, k);
        b.extend(8u32.to_le_bytes());
        texto_gguf(&mut b, v);
    }
    for t in tensores {
        texto_gguf(&mut b, t);
        b.extend(1u32.to_le_bytes());
        b.extend(64u64.to_le_bytes());
        b.extend([0; 12]);
    }
    b
}

#[test]
fn nada_apaga_o_que_a_pessoa_apontou() {
    let dir = pasta("proteger");
    let dela = dir.join("Meus Modelos");
    std::fs::create_dir_all(dela.join("dentro")).unwrap();
    let arquivo = dela.join("dentro").join("modelo.gguf");
    std::fs::write(&arquivo, [1; 10]).unwrap();
    let (c, _) = Cadastro::abrir(&dir.join("dados-que-nao-existem"));
    assert!(c.incluir(apontado("x", "imagem", &arquivo)).is_err(), "sem onde gravar, não entra");
    std::fs::create_dir_all(dir.join("dados")).unwrap();
    let (c, _) = Cadastro::abrir(&dir.join("dados"));
    c.incluir(apontado("x", "imagem", &arquivo)).unwrap();

    // o arquivo, a pasta dele, a pasta-pai, com `..` e, no Windows, com outra caixa
    assert!(apagar_arquivo(&arquivo).is_err());
    let torto = dela.join("dentro").join("..").join("dentro");
    let mut alvos = vec![dela.join("dentro"), dela.clone(), dir.clone(), torto];
    if cfg!(windows) {
        alvos.push(PathBuf::from(dela.to_string_lossy().to_uppercase()));
    }
    for p in alvos {
        assert!(apagar_pasta(&p).is_err(), "{}", p.display());
    }
    assert!(arquivo.exists());

    // um link para a pasta dela: sai o link, e só ele
    let link = dir.join("link");
    #[cfg(windows)]
    let ligou =
        std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&dela).output().is_ok_and(|o| o.status.success());
    #[cfg(not(windows))]
    let ligou = false;
    if ligou {
        assert!(apagar_pasta(&link.join("dentro")).is_err(), "por dentro do link é a mesma pasta");
        apagar_pasta(&link).unwrap();
        assert!(!link.exists() && arquivo.exists());
    }

    // fora da lista, volta a ser um arquivo comum; e a vizinha nunca foi protegida
    std::fs::create_dir_all(dir.join("Meus Modelos 2")).unwrap();
    apagar_pasta(&dir.join("Meus Modelos 2")).unwrap();
    c.excluir("imagem", "x").unwrap();
    assert!(arquivo.exists(), "tirar da lista não toca no disco");
    apagar_arquivo(&arquivo).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn o_cadastro_volta_igual_e_nao_repete() {
    let dir = pasta("volta");
    let arquivo = dir.join("ggml-x.bin");
    std::fs::write(&arquivo, [1; 10]).unwrap();
    let (c, aviso) = Cadastro::abrir(&dir);
    assert!(aviso.is_none());
    let a = apontado("ggml-x", "transcricao", &arquivo);
    c.incluir(a.clone()).unwrap();
    assert!(c.incluir(Adicionado { id: "outro".into(), ..a.clone() }).unwrap_err().contains("já está na lista"));
    assert!(a.problema().is_none());
    std::fs::write(&arquivo, [1; 11]).unwrap();
    assert!(a.problema().unwrap().contains("mudou"));
    std::fs::remove_file(&arquivo).unwrap();
    assert!(a.problema().unwrap().contains("não achei"));
    assert_eq!(Cadastro::abrir(&dir).0.lista(), [a]);
    // ilegível: avisa e guarda a cópia
    std::fs::write(dir.join("cadastro.json"), "{").unwrap();
    let (c, aviso) = Cadastro::abrir(&dir);
    assert!(c.lista().is_empty() && aviso.is_some() && dir.join("cadastro.json.ruim").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn so_marca_o_que_o_motor_executa() {
    let mut a = Adicionado { possiveis: vec!["texto".into(), "visao".into()], ..Default::default() };
    a.trocar_habilidades(&["visao".into()]).unwrap();
    assert_eq!(a.habilidades, ["texto", "visao"], "a principal fica sempre");
    a.trocar_habilidades(&[]).unwrap();
    assert_eq!(a.habilidades, ["texto"]);
    assert!(a.trocar_habilidades(&["imagem".into()]).unwrap_err().contains("não executa"));
}

#[test]
fn le_o_comeco_dos_arquivos() {
    let b = gguf(&[("general.architecture", "qwen_image")], &["img_in.weight", "outro"]);
    let c = ler(&b);
    assert!(c.tipo == Tipo::Gguf && c.inteiro && c.dado("general.architecture") == "qwen_image" && c.tensor("img_in.weight").is_some());
    // cortado em qualquer ponto: nunca quebra, e diz que falta
    for n in 0..b.len() {
        assert!(!ler(&b[..n]).inteiro, "{n}");
    }
    // tamanhos absurdos
    let mut ruim = b"GGUF".to_vec();
    ruim.extend([0xFF; 60]);
    assert!(!ler(&ruim).inteiro);
    let j = r#"{"cap_embedder.0.weight":{"dtype":"F16","shape":[2,3],"data_offsets":[0,1]},"__metadata__":{"x":"y"}}"#;
    let mut s = (j.len() as u64).to_le_bytes().to_vec();
    s.extend(j.as_bytes());
    let c = ler(&s);
    assert!(c.tipo == Tipo::Safetensors && c.inteiro && c.dado("x") == "y");
    assert_eq!(c.tensor("cap_embedder.0.weight").unwrap(), [2, 3]);
    assert!(ler(b"PK\x03\x04aa").tipo == Tipo::Pytorch && ler(b"").tipo == Tipo::Desconhecido);
}

#[test]
fn reconhece_as_familias_e_recusa_o_resto() {
    let de = |dados: &[(&str, &str)], tensores: &[&str], bytes: u64, dica: &str| {
        reconhecer(&ler(&gguf(dados, tensores)), bytes, dica).map(|r| (r.funcao, r.base))
    };
    let audio = |f: &'static str, j: &'static str| {
        [("general.architecture", "audiocpp"), ("audiocpp.model_spec.family", f), ("audiocpp.model_spec.json", j)]
    };
    assert_eq!(de(&audio("voxcpm2", ""), &[], 3 << 30, ""), Ok(("voz", "voxcpm2")));
    assert_eq!(de(&audio("voxcpm2", ""), &[], 1 << 30, ""), Ok(("voz", "voxcpm2-leve")));
    assert_eq!(de(&audio("ace_step", "{\"dit_turbo\":1}"), &[], 0, ""), Ok(("musica", "ace-step-1.5-turbo")));
    assert!(de(&audio("ace_step", "{}"), &[], 0, "").unwrap_err().contains("Turbo"));
    assert!(de(&audio("moss_tts_local", ""), &[], 0, "").unwrap_err().contains("moss_tts_local"));
    assert_eq!(de(&[], &["cap_embedder.0.weight", "context_refiner.0.x"], 0, "z-image-turbo"), Ok(("imagem", "z-image-turbo")));
    assert_eq!(de(&[("general.architecture", "qwen_image")], &[], 0, "qwen-image-edit-2511"), Ok(("imagem", "qwen-image-edit-2511")));
    let sdxl = ["model.diffusion_model.input_blocks.0.0.weight", "conditioner.embedders.1.model.x"];
    assert_eq!(de(&[], &sdxl, 0, "juggernaut"), Ok(("imagem", "pony-v6-xl")));
    assert!(de(&[], &sdxl[..1], 0, "").is_err());
    assert!(de(&[], &["lora_unet_x.lora_down.weight"], 0, "z-image").unwrap_err().contains("LoRA"));
    assert!(de(&[("general.architecture", "llama")], &["blk.0.x"], 0, "").unwrap_err().contains("safetensors"));
    assert!(de(&[("general.architecture", "trellis2-ss-flow")], &[], 0, "").unwrap_err().contains("pasta"));
    // o nome sozinho não faz de um arquivo qualquer um TripoSR
    assert!(reconhecer(&Cabecalho::default(), 0, "triposr").is_err());
    let w = |n: [i32; 11]| reconhecer(&Cabecalho { tipo: Tipo::Ggml, whisper: n.to_vec(), ..Default::default() }, 0, "");
    let small = [51_865, 1500, 768, 12, 12, 448, 768, 12, 12, 80, 1009];
    assert_eq!(w(small).unwrap().funcao, "transcricao");
    let mut ruim = small;
    ruim[4] = 9_999;
    assert!(w(ruim).is_err());
}

#[test]
fn os_nomes() {
    for (n, f) in [
        ("x-Q8_0.gguf", "q8"),
        ("x-Q4_K_S.gguf", "q4"),
        ("a_bf16.safetensors", "bf16"),
        ("a-fp16.safetensors", "f16"),
        ("qwen3.gguf", ""),
        ("ggml-small-q5_1.bin", "q5"),
    ] {
        assert_eq!(formato_do_nome(n), f, "{n}");
    }
    assert_eq!(como_id("Meu Modelo (v2)..gguf"), "Meu-Modelo-v2-.gguf");
    assert_eq!(como_id("../.."), "modelo");
    assert_eq!(argumento("../../modelos/", "a/b.gguf"), "../../modelos/a/b.gguf");
}

#[test]
fn o_que_e_do_motor_nao_se_aponta() {
    let dir = pasta("do-motor");
    let dados = dir.join("dados");
    std::fs::create_dir_all(dados.join("modelos")).unwrap();
    let ler = |p: &Path| {
        ler_do_disco(
            &Pedido { origem: Origem::Local, endereco: p.to_string_lossy().into(), ..Default::default() },
            &dados,
            &dados.join("modelos"),
        )
        .unwrap_err()
    };
    assert!(ler(&dados.join("modelos")).contains("já é do motor"));
    assert!(ler(&dir.join("nada")).contains("não achei"));
    assert!(ler(Path::new("relativo")).contains("caminho inteiro"));
    let _ = std::fs::remove_dir_all(&dir);
}
