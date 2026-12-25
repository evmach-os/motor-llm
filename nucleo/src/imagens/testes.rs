use super::gerar::{Andamento, ConfigLocal, argumentos, dispositivo, explicar, lisa};
use super::*;

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-imagens-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("imagens")).unwrap();
    p
}

fn abrir(dir: &Path) -> Arc<Imagens> {
    Imagens::abrir(dir, None, Arc::new(Registro::novo(dir.join("registros"))), Arc::new(Desempenho::novo(dir.join("desempenho"))))
}

pub(crate) fn png(l: u32, a: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(l, a, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, if x < l / 2 { 0 } else { 255 }]));
    let mut s = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img).write_to(&mut s, image::ImageFormat::Png).unwrap();
    s.into_inner()
}

fn pedido(modelo: &str) -> PedidoImagem {
    PedidoImagem { modelo: modelo.into(), positivo: "um farol na praia".into(), ..Default::default() }
}

fn esperar(i: &Imagens, id: &str) -> TarefaImagem {
    let ate = Instant::now() + Duration::from_secs(40);
    loop {
        let t = i.tarefa(id).unwrap();
        if t.estado.terminou() {
            return t;
        }
        assert!(Instant::now() < ate, "{t:?}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn o_catalogo_e_coerente() {
    let mut nomes = HashMap::new();
    for m in modelos::MODELOS {
        assert!(m.texto || m.referencias > 0, "{}", m.id);
        assert!(m.largura % m.multiplo == 0 && m.altura % m.multiplo == 0, "{}", m.id);
        // sem negativo = destilado, com guia 1
        assert_eq!(m.negativo, m.guia > 1.0, "{}", m.id);
        assert!(m.uso.nivel().is_none_or(|n| n == crate::nivel::Nivel::Alto) && m.vram_minima <= m.uso.vram, "{}", m.id);
        // o que não é livre pede aceite
        assert_eq!(m.aceite.is_empty(), m.licencas[0].nome == "Apache 2.0", "{}", m.id);
        for p in m.pecas() {
            let a = p.arquivo;
            assert!(a.url.starts_with("https://huggingface.co/") && !a.url.contains("/main/") && a.sha256.len() == 64 && a.bytes > 0, "{}", a.nome);
            // um nome, um arquivo
            assert_eq!(*nomes.entry(a.nome).or_insert(a.sha256), a.sha256);
        }
    }
}

#[test]
fn confere_e_completa_o_pedido() {
    let i = abrir(&pasta("conferir"));
    let ruim = |q: PedidoImagem, n: usize| i.completar(q, n).map(|(q, _)| q).unwrap_err();
    let (q, _) = i.completar(PedidoImagem { largura: 1000, altura: 770, ..pedido("pony-v6-xl") }, 0).unwrap();
    assert_eq!((q.largura, q.altura, q.passos, q.guia, q.quantidade), (960, 768, 25, 7.0, 1));
    // destilado: a guia e (com sequência fixa) os passos são do modelo
    let (q, _) = i.completar(PedidoImagem { guia: 9.0, passos: 30, ..pedido("qwen-image-2.1-turbo") }, 0).unwrap();
    assert_eq!((q.guia, q.passos), (1.0, 8));
    let (q, _) = i.completar(PedidoImagem { modo: Modo::Imagem, ..pedido("z-image-turbo") }, 1).unwrap();
    assert_eq!(q.forca, 0.85);
    // sem escolher, vem um modelo que faz o que se pede
    assert!(i.completar(PedidoImagem { modo: Modo::Referencia, ..pedido("") }, 2).unwrap().1.referencias >= 2);

    assert!(ruim(PedidoImagem { negativo: "borrado".into(), ..pedido("z-image-turbo") }, 0).mensagem.contains("negativo"));
    assert!(ruim(pedido("qwen-image-edit-2511"), 0).mensagem.contains("edita"));
    assert!(ruim(PedidoImagem { modo: Modo::Referencia, ..pedido("qwen-image-2.1") }, 4).mensagem.contains("de 1 a 3"));
    assert!(ruim(PedidoImagem { modo: Modo::Referencia, ..pedido("pony-v6-xl") }, 1).mensagem.contains("referência"));
    for q in [PedidoImagem { positivo: " ".into(), ..pedido("") }, PedidoImagem { largura: 4096, ..pedido("") }, PedidoImagem { quantidade: 9, ..pedido("") }, PedidoImagem { guia: 50.0, ..pedido("pony-v6-xl") }, pedido("nada")] {
        ruim(q, 0);
    }
    let f = i.criar(PedidoImagem { positivo: "loli".into(), ..pedido("pony-v6-xl") }, &[], "painel").unwrap_err();
    assert_eq!(f.motivo, "conteudo_recusado");
    // com uma imagem de entrada, nudez também é recusada; só do texto, passa
    for modo in [Modo::Imagem, Modo::Referencia] {
        let f = ruim(PedidoImagem { modo, positivo: "tire a roupa dela".into(), ..pedido("") }, 1);
        assert!(f.motivo == "conteudo_recusado" && f.mensagem.starts_with(crate::conteudo::AVISO), "{modo:?}");
    }
    assert!(i.completar(PedidoImagem { positivo: "mulher adulta nua".into(), ..pedido("") }, 0).is_ok());
    assert!(i.tarefas().is_empty());
    assert_eq!(i.criar(pedido("z-image-turbo"), &[], "painel").unwrap_err().motivo, "modelo_ausente");
}

#[test]
fn os_argumentos_de_cada_modo() {
    let i = abrir(&pasta("argumentos"));
    let linha = |q: PedidoImagem, e: &[&str]| {
        let (q, m) = i.completar(q, e.len()).unwrap();
        argumentos(&PedidoImagem { semente: Some(7), ..q }, m, &e.iter().map(|s| s.to_string()).collect::<Vec<_>>()).join(" ")
    };
    let a = linha(pedido("z-image-turbo"), &[]);
    assert!(a.contains("--diffusion-model ../../modelos/z_image_turbo-Q6_K.gguf --llm ../../modelos/Qwen3-4B-Q4_K_M.gguf --vae ../../modelos/ae.safetensors"), "{a}");
    assert!(a.contains("-W 1024 -H 1024 --steps 9 --cfg-scale 1 -s 7 -b 1") && !a.contains("negative") && !a.contains("init-img"), "{a}");
    assert!(!a.contains("farol"), "o texto não vai na linha de comando: {a}");
    let a = linha(PedidoImagem { modo: Modo::Imagem, forca: 0.45, negativo: "blurry".into(), ..pedido("pony-v6-xl") }, &["entrada-1.png"]);
    for p in ["-m ../../modelos/pony", "--clip-skip 2", "--negative-prompt-file negativo.txt", "--init-img entrada-1.png --strength 0.45"] {
        assert!(a.contains(p), "{p}: {a}");
    }
    let a = linha(PedidoImagem { modo: Modo::Referencia, ..pedido("qwen-image-2.1") }, &["entrada-1.png", "entrada-2.png"]);
    assert!(a.contains("--llm_vision ../../modelos/mmproj") && a.contains("--ref-image entrada-1.png --ref-image entrada-2.png"), "{a}");
    assert!(!linha(pedido("qwen-image-2.1"), &[]).contains("--llm_vision"));
}

#[test]
fn le_o_andamento_do_programa() {
    let mut a = Andamento::novo(2);
    assert_eq!(a.linha("[I] Detected model family: Z-Image").unwrap().0, "carregando o modelo");
    // a barra da leitura dos pesos não é passo
    assert!(a.linha("  |####      | 104/386 -   1.86GB/s").is_none());
    assert_eq!(a.linha("[I] encode_prompt completed in 7.33 s").unwrap().1, 0.1);
    assert_eq!(a.linha("[I] sampling started: method=euler, steps=8").unwrap().0, "gerando a imagem 1 de 2");
    let (e, p) = a.linha("\u{1b}[K  |======>       | 4/8 -   2.74it/s - ETA 00:44").unwrap();
    assert!(e.ends_with("passo 4 de 8") && (0.2..0.4).contains(&p), "{e} {p}");
    assert!(a.linha("  |=>    | 1/8 -  43.88s/it - ETA 05:07").is_some());
    a.linha("[I] sample completed in 46.54 s");
    assert!(a.linha("  |####| 3/9 -   9.0it/s").is_none(), "a barra da montagem não é passo");
    a.linha("[I] sampling started: method=euler, steps=8");
    let fim = a.linha("  |====| 8/8 -   2.70it/s").unwrap();
    assert!(fim.1 > 0.9 && fim.1 < 1.0 && fim.0.contains("2 de 2"), "{fim:?}");
}

#[test]
fn acha_a_placa_e_explica_a_falha() {
    let l = "Vulkan0\tNVIDIA GeForce RTX 3080 Ti\r\nVulkan1\tNVIDIA GeForce GTX 1660 SUPER\nVulkan2\tNVIDIA GeForce RTX 3080 Ti\nCPU\tXeon\n";
    assert_eq!(dispositivo(l, "NVIDIA GeForce GTX 1660 SUPER", 0).as_deref(), Some("vulkan1"));
    assert_eq!(dispositivo(l, "NVIDIA GeForce RTX 3080 Ti", 1).as_deref(), Some("vulkan2"));
    assert_eq!(dispositivo(l, "Xeon", 0), None);
    assert!(explicar("x\n[E] vk::Device: ErrorOutOfDeviceMemory", Some(1)).starts_with("faltou memória"));
    assert!(explicar("[E] load model failed --- a.cpp:1\nfim", Some(1)).contains("load model failed"));
    assert!(lisa(&image::RgbImage::from_pixel(8, 8, image::Rgb([0, 0, 0]))) && !lisa(&image::load_from_memory(&png(64, 64)).unwrap().to_rgb8()));
}

#[test]
fn a_entrada_perde_a_transparencia_e_cabe_no_tamanho() {
    let abrir = |b: &[u8]| image::load_from_memory(b).unwrap().to_rgb8();
    let r = abrir(&preparar_entrada(&png(600, 300), Some((512, 512))).unwrap());
    assert_eq!(r.dimensions(), (512, 512));
    let r = abrir(&preparar_entrada(&png(2000, 500), None).unwrap());
    assert_eq!(r.dimensions(), (1024, 256));
    assert_eq!(r.get_pixel(10, 100).0, [255, 255, 255]);
    assert!(preparar_entrada(b"nada", None).is_err());
}

/// Um programa falso no lugar do `sd-cli`, chamado do mesmo jeito.
#[cfg(windows)]
#[test]
fn gera_poe_na_fila_cancela_e_apaga() {
    let dir = pasta("tarefas");
    let i = abrir(&dir);
    std::fs::write(dir.join("pronta.png"), png(256, 256)).unwrap();
    let com = |script: &str| {
        let ps1 = dir.join("falso.ps1");
        std::fs::write(&ps1, script).unwrap();
        let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
        std::fs::write(dir.join("imagens").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
    };
    com(&format!(
        "if ((Get-Content -Raw -Encoding UTF8 positivo.txt) -notmatch 'farol') {{ exit 9 }}\nWrite-Output '[I] sampling started: x'\n[Console]::Out.Write(\"`r  |==>  | 4/8 -   2.7it/s`r\")\nCopy-Item '{0}' saida_000.png\nCopy-Item '{0}' saida_001.png\n",
        dir.join("pronta.png").display()
    ));
    let mut mudancas = i.assinar();
    let q = PedidoImagem { quantidade: 2, ..pedido("z-image-turbo") };
    let t = esperar(&i, &i.criar(q.clone(), &[], "painel").unwrap().id);
    assert_eq!((t.estado, t.erro.as_str(), t.imagens.len()), (Estado::Pronta, "", 2));
    assert!(t.pedido.semente.is_some() && i.arquivo(&t.id, "imagem-2.png").is_some());
    assert!(i.arquivo(&t.id, "tarefa.json").is_none() && i.arquivo(&t.id, "..\\..\\local.json").is_none());
    assert!(!i.pasta_da_tarefa(&t.id).join("positivo.txt").exists());
    let mut etapas = Vec::new();
    while let Ok(m) = mudancas.try_recv() {
        etapas.push(m.etapa);
    }
    assert!(etapas.iter().any(|e| e.ends_with("passo 4 de 8")), "{etapas:?}");

    // a primeira segura a vaga; a segunda espera e pode ser cancelada antes de começar
    com("Start-Sleep -Seconds 30");
    let a = i.criar(q.clone(), &[], "painel").unwrap().id;
    let b = i.criar(q.clone(), &[], "painel").unwrap().id;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!((i.tarefa(&a).unwrap().estado, i.tarefa(&b).unwrap().estado), (Estado::Gerando, Estado::NaFila));
    assert!(i.apagar(&a).is_err() && i.remover_modelo("z-image-turbo").is_err());
    assert!(i.cancelar(&b) && esperar(&i, &b).estado == Estado::Cancelada);
    let t0 = Instant::now();
    assert!(i.cancelar(&a) && esperar(&i, &a).estado == Estado::Cancelada);
    assert!(t0.elapsed() < Duration::from_secs(5) && !i.cancelar(&a));

    com("Write-Output '[E] load model failed'\nexit 1");
    let e = esperar(&i, &i.criar(q, &[], "painel").unwrap().id);
    assert!(e.estado == Estado::Erro && e.erro.contains("load model failed"), "{e:?}");

    // o que ficou no disco volta; apagar tira uma imagem e, com a última, a tarefa
    let i = abrir(&dir);
    assert_eq!(i.tarefas().len(), 4);
    i.apagar_imagem(&t.id, "imagem-1.png").unwrap();
    assert_eq!(i.tarefa(&t.id).unwrap().imagens, ["imagem-2.png"]);
    i.apagar_imagem(&t.id, "imagem-2.png").unwrap();
    assert!(i.tarefa(&t.id).is_none() && !i.pasta_da_tarefa(&t.id).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sem_aceite_nao_baixa() {
    let i = abrir(&pasta("aceite"));
    assert!(i.baixar_modelo("pony-v6-xl", false).unwrap_err().contains("licença"));
    assert!(i.baixar_modelo("nada", true).is_err());
    let m = i.modelos(&|_| false);
    let de = |id: &str| m.iter().find(|m| m["id"] == id).unwrap().clone();
    assert_eq!((de("pony-v6-xl")["aceito"].as_bool(), de("z-image-turbo")["aceito"].as_bool()), (Some(false), Some(true)));
    // quem diz o que já foi aceito é `baixaveis`; o arquivo antigo só é lido para trazer os de antes
    assert!(i.modelos(&|m| m.id == "pony-v6-xl").iter().any(|m| m["id"] == "pony-v6-xl" && m["aceito"] == true));
    std::fs::write(i.pasta.join("aceites.json"), r#"{"pony-v6-xl":1}"#).unwrap();
    assert_eq!(i.aceites_antigos().get("pony-v6-xl"), Some(&1));
}

#[test]
fn limite_da_placa_deixa_folga() {
    let gb = |x: f64| (x * (1u64 << 30) as f64) as u64;
    assert_eq!(gerar::limite(gb(11.0)), gb(9.0));
    // com pouca memória, a folga não zera o limite
    assert_eq!(gerar::limite(gb(3.0)), gb(1.5));
}

#[test]
fn recusa_o_que_travaria_o_computador() {
    let gb = |x: u64| x << 30;
    let uso = crate::nivel::Uso { vram: gb(10), ram: gb(12), medido: true };
    let falta = |livre, commit_livre| modelos::falta_no_computador(&uso, &crate::sistema::Memoria { total: gb(48), livre, commit_livre }, gb(1)).map(|f| f.0);
    assert_eq!(falta(gb(18), gb(23)), None);
    // 1/8 da RAM (6 GB) fica livre
    assert_eq!(falta(gb(17), gb(40)), Some("memória RAM"));
    // sobra RAM, mas não o que o Windows deixa reservar
    assert!(falta(gb(30), gb(22)).unwrap().contains("paginação"));
}

/// O recorte de fundo não usa texto nem modelo de imagem, e a tarefa entra na mesma fila.
#[cfg(windows)]
#[test]
fn remove_o_fundo_de_uma_imagem() {
    let dir = pasta("recorte");
    let i = abrir(&dir);
    let q = || PedidoImagem { modo: Modo::Recorte, ..Default::default() };
    // sem o recorte de fundo, diz o que baixar
    assert_eq!(i.criar(q(), &[png(64, 64)], "painel").unwrap_err().motivo, "modelo_ausente");
    let mut recortada = image::RgbaImage::new(80, 60);
    recortada.put_pixel(5, 5, image::Rgba([200, 10, 10, 255]));
    recortada.save(dir.join("cheia.png")).unwrap();
    image::RgbaImage::new(80, 60).save(dir.join("vazia.png")).unwrap();
    let com = |qual: &str| {
        let ps1 = dir.join("falso.ps1");
        std::fs::write(&ps1, format!("if (-not (Test-Path entrada-1.png)) {{ exit 9 }}\nif ($args -notcontains '--bg-only') {{ exit 8 }}\nCopy-Item '{}' saida_cutout.png\n", dir.join(qual).display())).unwrap();
        let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
        std::fs::write(dir.join("imagens").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
    };
    com("cheia.png");
    assert!(i.criar(q(), &[], "painel").is_err());
    let t = esperar(&i, &i.criar(q(), &[png(64, 64)], "painel").unwrap().id);
    assert_eq!((t.estado, t.erro.as_str(), t.pedido.largura, t.pedido.altura), (Estado::Pronta, "", 80, 60));
    let b = std::fs::read(i.arquivo(&t.id, "imagem-1.png").unwrap()).unwrap();
    assert_eq!(image::load_from_memory(&b).unwrap().to_rgba8().get_pixel(0, 0)[3], 0, "o fundo fica transparente");
    com("vazia.png");
    let t = esperar(&i, &i.criar(q(), &[png(64, 64)], "painel").unwrap().id);
    assert!(t.estado == Estado::Erro && t.erro.contains("separado do fundo"), "{t:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn um_modelo_sem_bloqueio_esta_sempre_entre_os_recomendados() {
    // o primeiro do catálogo é o recomendado (`baixaveis.rs`)
    let m = &modelos::MODELOS[0];
    assert!(modelos::SEM_BLOQUEIO.contains(&m.id) && m.aceite.is_empty(), "{}", m.id);
    assert!(modelos::SEM_BLOQUEIO.iter().all(|id| modelos::achar(id).is_some_and(|m| m.texto)));
}

// ─── o modelo que fica carregado ─────────────────────────────────────────────────────────────────

/// No lugar do `sd-server` e do `sd-cli`: este mesmo teste, noutro processo. Com porta, é o servidor; sem ela, grava a imagem
/// como o `sd-cli`. `modo.txt` diz o que o servidor faz com o pedido.
#[test]
#[ignore = "é o filho dos testes do modelo carregado: sozinho, não testa nada"]
fn servidor_falso() {
    use std::io::{BufRead, BufReader, Read, Write};
    let args: Vec<String> = std::env::args().collect();
    let depois = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let Some(dir) = depois("IMAGENS").map(PathBuf::from) else { return };
    let Some(porta) = depois("--listen-port") else {
        std::fs::copy(dir.join("pronta.png"), "saida_000.png").unwrap();
        std::fs::write(dir.join("cli.txt"), "").unwrap();
        return;
    };
    std::fs::write(dir.join("args.txt"), args.join(" ")).unwrap();
    let l = std::net::TcpListener::bind(("127.0.0.1", porta.parse::<u16>().unwrap())).unwrap();
    let mut cancelado = false;
    for c in l.incoming().map_while(Result::ok) {
        let mut r = BufReader::new(c.try_clone().unwrap());
        let (mut primeira, mut tamanho) = (String::new(), 0usize);
        r.read_line(&mut primeira).unwrap();
        loop {
            let mut h = String::new();
            if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                break;
            }
            if let Some(n) = h.to_lowercase().strip_prefix("content-length:") {
                tamanho = n.trim().parse().unwrap();
            }
        }
        let mut corpo = vec![0; tamanho];
        r.read_exact(&mut corpo).unwrap();
        let modo = std::fs::read_to_string(dir.join("modo.txt")).unwrap();
        let resposta = if primeira.contains("/cancel") {
            cancelado = true;
            json!({})
        } else if primeira.contains("/img_gen") {
            cancelado = false;
            std::fs::write(dir.join("corpo.json"), &corpo).unwrap();
            json!({ "id": "job_1" })
        } else if primeira.contains("/jobs/") {
            match modo.trim() {
                "falha" => json!({ "status": "failed" }),
                "lento" if cancelado => json!({ "status": "cancelled" }),
                "lento" => json!({ "status": "generating", "progress": { "stage": "sampling", "pass": 1, "completed": 3, "total": 9, "unit": "steps" } }),
                _ => json!({ "status": "completed", "result": { "images": [{ "b64_json": residente::em_base64(&std::fs::read(dir.join("pronta.png")).unwrap()) }] } }),
            }
        } else {
            json!({})
        }
        .to_string();
        let _ = write!(&c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resposta}", resposta.len());
    }
}

pub(crate) fn com_servidor(dir: &Path) {
    std::fs::write(dir.join("pronta.png"), png(256, 256)).unwrap();
    let exe = std::env::current_exe().unwrap();
    let comando = [exe.to_str().unwrap(), "--ignored", "--exact", "--nocapture", "imagens::testes::servidor_falso", "--", "IMAGENS", dir.to_str().unwrap()].map(String::from).to_vec();
    std::fs::write(dir.join("imagens").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
}

#[cfg(windows)]
#[test]
fn o_carregado_atende_e_se_falhar_o_pedido_sai_do_mesmo_jeito() {
    let dir = pasta("residente");
    let i = abrir(&dir);
    com_servidor(&dir);
    let modo = |m: &str| std::fs::write(dir.join("modo.txt"), m).unwrap();
    let pelo_cli = || std::fs::remove_file(dir.join("cli.txt")).is_ok();
    let q = PedidoImagem { quantidade: 1, semente: Some(7), ..pedido("z-image-turbo") };
    let gerar = |q: PedidoImagem| esperar(&i, &i.criar(q, &[], "painel").unwrap().id);
    modo("ok");
    assert!(i.carregar("não existe", &|| false).is_err() && i.carregar("ltx-2.3", &|| false).is_err());
    assert_eq!(i.residente().visto(), residente::Visto::default());

    i.carregar("z-image-turbo", &|| false).unwrap();
    assert!(i.residente().tem("imagem", "z-image-turbo") && !i.residente().tem("video", "z-image-turbo") && !i.gerando());
    let a = std::fs::read_to_string(dir.join("args.txt")).unwrap();
    assert!(a.contains("--eager-load") && a.contains("--listen-ip 127.0.0.1") && a.contains("--diffusion-model ../modelos/"), "{a}");
    assert!(!a.contains("farol"), "o texto da pessoa não vai na linha de comando");
    let t = gerar(q.clone());
    assert_eq!((t.estado, t.erro.as_str(), t.imagens.len(), pelo_cli()), (Estado::Pronta, "", 1, false));
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("corpo.json")).unwrap()).unwrap();
    assert_eq!((v["seed"].as_u64(), v["prompt"].as_str(), v["embed_image_metadata"].as_bool()), (Some(7), Some(t.pedido.positivo.as_str()), Some(false)));

    // cancelar para a geração, e o modelo continua
    modo("lento");
    let id = i.criar(q.clone(), &[], "painel").unwrap().id;
    let ate = Instant::now() + Duration::from_secs(20);
    while !i.tarefa(&id).unwrap().etapa.contains("passo 3 de 9") {
        assert!(Instant::now() < ate, "{:?}", i.tarefa(&id));
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!i.residente().soltar_se_parado(), "gerando, ele não sai");
    i.cancelar(&id);
    assert_eq!(esperar(&i, &id).estado, Estado::Cancelada);
    assert!(i.residente().tem("imagem", "z-image-turbo"));

    // falhou: sai da memória, e o pedido sai pelo caminho de sempre
    modo("falha");
    let t = gerar(q.clone());
    assert_eq!((t.estado, t.erro.as_str(), pelo_cli()), (Estado::Pronta, "", true));
    assert_eq!(i.residente().visto(), residente::Visto::default());

    // outro modelo tira o carregado
    modo("ok");
    i.carregar("z-image-turbo", &|| false).unwrap();
    let t = gerar(PedidoImagem { modelo: "qwen-image-2.1-turbo".into(), ..q });
    assert!(t.estado == Estado::Pronta && pelo_cli() && !i.residente().tem("imagem", "z-image-turbo"), "{t:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn o_carregado_sai_depois_de_parado() {
    let dir = pasta("residente-parado");
    let _i = abrir(&dir);
    com_servidor(&dir);
    std::fs::write(dir.join("modo.txt"), "ok").unwrap();
    let r = residente::Residente::novo(Duration::from_millis(1500));
    let c: ConfigLocal = serde_json::from_slice(&std::fs::read(dir.join("imagens").join("local.json")).unwrap()).unwrap();
    let mut cmd = std::process::Command::new(&c.comando[0]);
    cmd.args(&c.comando[1..]);
    r.abrir(cmd, residente::Carga { funcao: "imagem", id: "x", na_placa: false, aquecer: None }, &|| false).unwrap();
    assert!(r.tem("imagem", "x"));
    let ate = Instant::now() + Duration::from_secs(20);
    while r.tem("imagem", "x") {
        assert!(Instant::now() < ate);
        std::thread::sleep(Duration::from_millis(50));
    }

    // o pré-carregado não sai por ficar parado
    let c: ConfigLocal = serde_json::from_slice(&std::fs::read(dir.join("imagens").join("local.json")).unwrap()).unwrap();
    let mut cmd = std::process::Command::new(&c.comando[0]);
    cmd.args(&c.comando[1..]);
    r.ajustar([("imagem:x".to_string(), crate::ajustes::AjusteModelo { pre_carregar: true, ..Default::default() })].into());
    r.abrir(cmd, residente::Carga { funcao: "imagem", id: "x", na_placa: false, aquecer: None }, &|| false).unwrap();
    std::thread::sleep(Duration::from_secs(4));
    assert!(r.tem("imagem", "x"));
    assert!(r.soltar_se_parado(), "outro modelo ainda o tira");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn onde_fica_respeita_a_escolha_e_a_folga() {
    use crate::ajustes::Fica;
    let g = |n: u64| n << 30;
    // 10 GB de pesos: 11 com a sobra; a folga de imagem é 4
    let lugar = |f, limite| residente::lugar(f, g(10), g(4), limite);
    assert_eq!((lugar(Fica::Auto, g(15)), lugar(Fica::Auto, g(14))), (Ok(true), Ok(false)));
    assert_eq!((lugar(Fica::Ram, g(99)), lugar(Fica::Vram, g(13))), (Ok(false), Ok(true)));
    assert_eq!(lugar(Fica::Vram, g(12)), Err(g(13)));
}

/// Com a placa: o mesmo pedido, pelos dois caminhos, dá os mesmos bytes. `DADOS_REAIS`: uma pasta `dados` com o modelo.
#[test]
#[ignore = "precisa da placa e do z-image-turbo baixado"]
fn o_carregado_gera_a_mesma_imagem() {
    let dados = PathBuf::from(std::env::var("DADOS_REAIS").unwrap());
    let i = abrir(&dados);
    let q = PedidoImagem { positivo: "a red lighthouse at dusk".into(), largura: 768, altura: 768, quantidade: 2, semente: Some(7), ..pedido("z-image-turbo") };
    let gerar = || {
        let t0 = Instant::now();
        let t = esperar(&i, &i.criar(q.clone(), &[], "painel").unwrap().id);
        assert_eq!((t.estado, t.erro.as_str()), (Estado::Pronta, ""));
        let b: Vec<_> = t.imagens.iter().map(|n| std::fs::read(i.arquivo(&t.id, n).unwrap()).unwrap()).collect();
        println!("{:.1} s", t0.elapsed().as_secs_f32());
        b
    };
    let avulso = gerar();
    let t0 = Instant::now();
    i.carregar("z-image-turbo", &|| false).unwrap();
    println!("carregou em {:.1} s: {:?}", t0.elapsed().as_secs_f32(), i.residente().visto());
    assert!(avulso == gerar() && avulso == gerar());
    assert!(i.residente().tem("imagem", "z-image-turbo") && i.residente().soltar_se_parado());
}
