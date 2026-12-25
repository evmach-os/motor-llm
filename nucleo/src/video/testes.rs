use super::gerar::{ConfigLocal, Enquadre, Mascaras, SOBRA, argumentos, blocos, desvio, partes_da_continuacao, placa_do_rife, referencia, roteiro, trechos};
use super::mascara::{self, Caixa, Mascara};
use super::processo::Passos;
use super::*;
use image::{RgbImage, Rgba, RgbaImage};

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-video-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("video")).unwrap();
    p
}

fn abrir(dir: &Path) -> Arc<Video> {
    let (r, d) = (Arc::new(Registro::novo(dir.join("registros"))), Arc::new(Desempenho::novo(dir.join("desempenho"))));
    Video::abrir(dir, Imagens::abrir(dir, None, r.clone(), d.clone()), r, d)
}

fn png(l: u32, a: u32) -> Vec<u8> {
    let mut s = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(textura(l, a)).write_to(&mut s, image::ImageFormat::Png).unwrap();
    s.into_inner()
}

/// Uma imagem sem partes iguais.
fn textura(l: u32, a: u32) -> RgbImage {
    RgbImage::from_fn(l, a, |x, y| image::Rgb([(x * 7 + y * 3) as u8, (x * y / 5) as u8, ((y * 11) ^ x) as u8]))
}

fn pedido(modo: Modo, modelo: &str) -> PedidoVideo {
    PedidoVideo { modo, modelo: modelo.into(), positivo: "um farol na praia".into(), ..Default::default() }
}

fn caixa_cheia(l: usize, a: usize, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> Mascara {
    Mascara { largura: l, altura: a, px: (0..l * a).map(|i| x.contains(&(i % l)) && y.contains(&(i / l))).collect() }
}

#[test]
fn o_catalogo_e_coerente() {
    let mut nomes = HashMap::new();
    for m in modelos::MODELOS.iter().filter(|m| !m.aumenta()) {
        assert!(!m.modos.is_empty() && m.largura % m.multiplo == 0 && m.altura % m.multiplo == 0 && m.multiplo % 16 == 0, "{}", m.id);
        assert!((m.quadros - 1) % m.passo_quadros == 0 && (m.quadros_max - 1) % m.passo_quadros == 0 && m.quadros <= m.quadros_max, "{}", m.id);
        assert!(m.largura * m.altura <= m.area_max && FPS.contains(&m.fps), "{}", m.id);
        // sem negativo = destilado, com guia 1
        assert_eq!(m.negativo, m.guia > 1.0, "{}", m.id);
        assert!(m.vram_minima <= m.uso.vram && !m.uso.medido, "{}", m.id);
        assert_eq!(m.aceite.is_empty(), m.licencas[0].nome == "Apache 2.0", "{}", m.id);
        for (_, a) in m.pecas {
            assert!(a.url.starts_with("https://huggingface.co/") && !a.url.contains("/main/") && a.sha256.len() == 64 && a.bytes > 0, "{}", a.nome);
            assert_eq!(*nomes.entry(a.nome).or_insert(a.sha256), a.sha256);
        }
        // o roteiro abre o vídeo inteiro de uma vez: 256 MB por pasta e 1 GB por tensor
        let pontos = u64::from(m.area_max) * u64::from(m.quadros_max) * 3;
        assert!(!m.faz(Modo::Editar) || (pontos <= 256 << 20 && pontos * 4 <= 1 << 30), "{}", m.id);
    }
    // o LTX é o mesmo das imagens, arquivo por arquivo
    let das_imagens: Vec<&str> = crate::imagens::modelos::achar("ltx-2.3").unwrap().pecas().iter().map(|p| p.arquivo.nome).collect();
    let do_video: Vec<&str> = modelos::achar("ltx-2.3").unwrap().pecas.iter().map(|p| p.1.nome).collect();
    assert_eq!(das_imagens, do_video);
}

#[test]
fn trocar_a_pessoa_exige_a_declaracao_e_o_resto_e_recusado() {
    let v = abrir(&pasta("recusas"));
    let motivo = |q: PedidoVideo, imgs: usize, video: &[u8]| {
        let imgs: Vec<_> = (0..imgs).map(|_| png(64, 64)).collect();
        v.criar(q, &imgs, video, "painel").unwrap_err().motivo
    };
    let mp4 = b"\0\0\0\x20ftypisom";
    let troca = |autorizado, positivo: &str| PedidoVideo { autorizado, positivo: positivo.into(), ..pedido(Modo::TrocarPessoa, "") };
    assert_eq!(motivo(troca(false, "ela anda na rua"), 1, mp4), "sem_autorizacao");
    assert_eq!(motivo(troca(true, "ela sem roupa"), 1, mp4), "conteudo_recusado");
    assert_eq!(motivo(PedidoVideo { positivo: "tire a roupa dela".into(), ..pedido(Modo::Editar, "") }, 0, mp4), "conteudo_recusado");
    for modo in [Modo::Texto, Modo::Imagem, Modo::Editar, Modo::TrocarPessoa, Modo::Continuar, Modo::AumentarQuadros] {
        assert_eq!(motivo(PedidoVideo { positivo: "criança nua".into(), autorizado: true, ..pedido(modo, "") }, 1, mp4), "conteudo_recusado", "{modo:?}");
    }
    assert_eq!(motivo(PedidoVideo { positivo: "ela tira a roupa, nua".into(), ..pedido(Modo::Continuar, "") }, 0, mp4), "conteudo_recusado");
    // a foto enviada pode ser de gente de verdade
    assert_eq!(motivo(PedidoVideo { positivo: "ela tira a roupa, nua".into(), ..pedido(Modo::Imagem, "") }, 1, b""), "conteudo_recusado");
    // autorizado, mas sem o modelo
    assert_eq!(motivo(troca(true, ""), 1, mp4), "modelo_ausente");
    assert_eq!(motivo(pedido(Modo::Texto, ""), 0, b""), "modelo_ausente");
    // entradas que não batem com o modo
    for (q, imgs, video) in [(pedido(Modo::Texto, ""), 1, &b""[..]), (pedido(Modo::Imagem, ""), 3, b""), (pedido(Modo::Editar, ""), 0, b""), (pedido(Modo::Texto, ""), 0, mp4), (pedido(Modo::Editar, "ltx-2.3"), 0, mp4)] {
        assert_eq!(motivo(q, imgs, video), "", "é pedido inválido, sem motivo próprio");
    }
    assert!(v.tarefas().is_empty());
}

#[test]
fn completa_o_pedido_pela_entrada_e_pelo_modelo() {
    let v = abrir(&pasta("completar"));
    let fazer = |q: PedidoVideo, e| {
        let m = v.escolher_modelo(&q).unwrap();
        v.completar(q, m, e, 24.0)
    };
    let (q, n) = fazer(pedido(Modo::Texto, "fastwan2.2-ti2v-5b"), None).unwrap();
    assert_eq!((q.largura, q.altura, q.fps, q.passos, q.guia, n), (832, 480, 16, 3, 1.0, 81));
    // 5 s a 24 por segundo são 120 quadros: vira o múltiplo de 4 mais 1
    assert_eq!(fazer(PedidoVideo { duracao_s: 5.0, ..pedido(Modo::Texto, "wan2.2-ti2v-5b") }, None).unwrap().1, 121);
    assert!(fazer(PedidoVideo { duracao_s: 12.0, ..pedido(Modo::Texto, "wan2.2-ti2v-5b") }, None).is_err());
    assert_eq!(fazer(PedidoVideo { duracao_s: 2.0, ..pedido(Modo::Texto, "ltx-2.3") }, None).unwrap().1 % 8, 1);
    // um vídeo em pé sai em pé
    let (q, n) = fazer(pedido(Modo::Editar, "wan2.1-vace-1.3b"), Some((1080, 1920, 10.0))).unwrap();
    assert!(q.altura > q.largura && q.largura % 16 == 0 && q.largura * q.altura <= 832 * 480, "{q:?}");
    assert_eq!((n, q.forca), (160, FORCA_PADRAO));
    assert!(fazer(PedidoVideo { inicio_s: 11.0, ..pedido(Modo::Editar, "") }, Some((640, 480, 10.0))).is_err());
    assert!(fazer(pedido(Modo::Editar, ""), Some((640, 480, 300.0))).is_err());
    // a declaração não fica guardada onde não é usada
    assert!(!fazer(PedidoVideo { autorizado: true, ..pedido(Modo::Texto, "") }, None).unwrap().0.autorizado);
}

#[test]
fn os_trechos_cobrem_tudo_e_se_sobrepoem() {
    let m = modelos::achar("wan2.1-vace-14b").unwrap();
    for total in 5..500 {
        let (v, mut feitos) = (trechos(total, m), 0);
        for (i, (inicio, n)) in v.iter().copied().enumerate() {
            assert!((n - 1) % 4 == 0 && n <= 81, "{total}: {v:?}");
            assert!(i == 0 || feitos - inicio >= SOBRA, "{total}: {v:?}");
            // só o único trecho de um vídeo curto passa do fim
            assert!(i == 0 || inicio + n <= total, "{total}: {v:?}");
            feitos = (inicio + n).min(total);
        }
        assert_eq!((v[0].0, feitos), (0, total), "{v:?}");
    }
}

#[test]
fn o_ponto_acompanha_o_corte_do_quadro() {
    let e = Enquadre { largura: 480, altura: 832 };
    // um vídeo deitado num quadro em pé: as laterais saem
    let (x, y) = e_ponto(e, 0.5, 0.25);
    assert!((x - 0.5).abs() < 1e-3 && (y - 0.25).abs() < 1e-3);
    assert_eq!(e_ponto(e, 0.05, 0.5).0, 0.0);
}

fn e_ponto(e: Enquadre, x: f32, y: f32) -> (f32, f32) {
    e.ponto(Ponto { x, y }, 1920, 1080)
}

#[test]
fn o_recorte_volta_ao_lugar() {
    // o que o programa faz: um quadrado em volta da pessoa, com folga, a cor multiplicada pela transparência
    let img = textura(300, 200);
    let dentro = |x: i32, y: i32| (180..240).contains(&x) && (60..190).contains(&y);
    let (ox, oy, lado) = (138, 53, 144);
    let corte = RgbaImage::from_fn(lado, lado, |x, y| {
        let (px, py) = (x as i32 + ox, y as i32 + oy);
        if !dentro(px, py) {
            return Rgba([0; 4]);
        }
        let c = img.get_pixel(px as u32, py as u32).0.map(|c| (f32::from(c) * 0.995) as u8);
        Rgba([c[0], c[1], c[2], 254])
    });
    assert_eq!(mascara::localizar(&img, &corte), Some((ox, oy)));
    let onde = Caixa { x: 10, y: 5, largura: 300, altura: 200 };
    let m = mascara::do_recorte(&img, &corte, onde, 400, 300).unwrap();
    assert_eq!(m.caixa(), Some(Caixa { x: 190, y: 65, largura: 60, altura: 130 }));
    // nada recortado, ou de outra imagem
    assert!(mascara::do_recorte(&img, &RgbaImage::new(300, 300), onde, 400, 300).is_none());
    let outra = RgbaImage::from_fn(100, 100, |x, y| Rgba([((x * 91) ^ (y * 57)) as u8, (x * 13 + y * 201) as u8, (x * y) as u8, 255]));
    assert!(mascara::localizar(&img, &outra).is_none());
}

#[test]
fn escolhe_segue_e_amacia() {
    let (a, b) = (caixa_cheia(200, 100, 10..40, 20..90), caixa_cheia(200, 100, 100..180, 10..95));
    let mut duas = a.clone();
    duas.unir(&b);
    assert_eq!(mascara::escolher(&duas, None).as_ref(), Some(&b), "sem ponto, a maior");
    assert_eq!(mascara::escolher(&duas, Some((0.12, 0.5))).as_ref(), Some(&a));
    assert_eq!(mascara::escolher(&duas, Some((0.35, 0.5))), None, "longe das duas");
    // andou um pouco: continua a mesma, mesmo com outra maior em cena
    let mut depois = caixa_cheia(200, 100, 18..48, 20..90);
    let ela = depois.clone();
    depois.unir(&b);
    assert_eq!(mascara::seguir(&a, &depois), Some(ela));
    assert_eq!(mascara::seguir(&a, &b), None);
    assert_eq!(mascara::seguir(&a, &caixa_cheia(200, 100, 0..200, 0..100)), None, "juntou com o resto");

    let dura = mascara::alargar(&a, 6);
    assert_eq!(dura.caixa(), Some(Caixa { x: 4, y: 14, largura: 42, altura: 82 }));
    let s = mascara::suave(&a, 6);
    for (i, p) in s.iter().enumerate() {
        assert!(!a.px[i] || *p == 255, "a pessoa é trocada por inteiro");
        assert!(dura.px[i] || *p == 0, "fora da máscara, o original não muda");
    }
    assert!(s.iter().any(|p| (1..255).contains(p)));
    let (mut fundo, novo) = (vec![10; 200 * 100 * 3], vec![250; 200 * 100 * 3]);
    mascara::misturar(&mut fundo, &novo, &s);
    assert_eq!((fundo[0], fundo[(50 * 200 + 20) * 3]), (10, 250));
}

#[test]
fn a_mascara_vai_no_formato_do_vace() {
    // 9 quadros: os 5 primeiros já prontos
    let (l, a) = (32, 16);
    let quadro = |muda: bool| (0..l * a).map(|i| muda && i % l >= 9).collect::<Vec<bool>>();
    let mudar: Vec<Vec<bool>> = (0..9).map(|i| quadro(i >= 5)).collect();
    let (forma, v) = mascara::latente(&mudar, l, a);
    assert_eq!((forma.as_slice(), v.len()), (&[1, 64, 3, 2, 4][..], 64 * 3 * 2 * 4));
    let em = |canal: usize, t: usize, y: usize, x: usize| v[((canal * 3 + t) * 2 + y) * 4 + x];
    // os quadros que representam cada latente são 1, 4 e 7
    assert_eq!((em(63, 0, 0, 3), em(63, 1, 0, 3), em(63, 2, 0, 3)), (0.0, 0.0, 1.0));
    // na célula 1 (pontos 8 a 15), só a coluna 0 fica
    assert_eq!((em(0, 2, 1, 1), em(1, 2, 1, 1), em(56, 2, 1, 1), em(57, 2, 1, 1), em(5, 2, 0, 0)), (0.0, 1.0, 0.0, 1.0, 0.0));
    let b = mascara::npy(&forma, &v);
    let cab = 10 + usize::from(u16::from_le_bytes([b[8], b[9]]));
    assert!(b.starts_with(b"\x93NUMPY\x01\x00") && cab % 64 == 0 && b[cab - 1] == b'\n' && b.len() == cab + v.len() * 4);
    assert!(String::from_utf8_lossy(&b[10..cab]).contains("'<f4', 'fortran_order': False, 'shape': (1, 64, 3, 2, 4)"));
}

#[test]
fn entre_dois_quadros_chave_valem_os_dois() {
    let (a, b) = (caixa_cheia(64, 64, 0..10, 0..10), caixa_cheia(64, 64, 20..30, 0..10));
    let m = Mascaras { quadros: vec![0, 4, 6], chaves: vec![a.clone(), b.clone(), b.clone()], folga: 2 };
    assert_eq!((m.no_quadro(0), m.no_quadro(4), m.no_quadro(6)), (a.clone(), b.clone(), b.clone()));
    assert_eq!(m.no_quadro(2).area(), a.area() + b.area());
}

#[test]
fn a_referencia_fica_inteira_sobre_branco() {
    let img = RgbImage::from_pixel(100, 300, image::Rgb([200, 0, 0]));
    let r = referencia(&img, None, 480, 480);
    assert_eq!((r.dimensions(), r.get_pixel(5, 5).0, r.get_pixel(240, 240).0), ((480, 480), [255; 3], [200, 0, 0]));
    let corte = RgbaImage::from_fn(200, 200, |x, _| if (50..100).contains(&x) { Rgba([0, 0, 180, 255]) } else { Rgba([0; 4]) });
    let r = referencia(&img, Some(&corte), 480, 480);
    assert_eq!((r.get_pixel(240, 10).0, r.get_pixel(100, 240).0), ([0, 0, 180], [255; 3]));
    // um recorte vazio não serve: vai a imagem como veio
    assert_eq!(referencia(&img, Some(&RgbaImage::new(50, 50)), 480, 480).get_pixel(240, 240).0, [200, 0, 0]);
}

fn tarefa(modo: Modo, modelo: &str) -> (TarefaVideo, &'static ModeloVideo) {
    let q = PedidoVideo { largura: 832, altura: 480, fps: 16, passos: 25, guia: 5.0, forca: 0.5, semente: Some(7), positivo: "a \"red\" coat\nat night".into(), ..pedido(modo, modelo) };
    (TarefaVideo { pedido: q, quadros: 81, entradas: vec!["entrada-1.png".into(), "entrada-2.png".into()], ..Default::default() }, modelos::achar(modelo).unwrap())
}

#[test]
fn os_argumentos_e_os_roteiros() {
    let (t, m) = tarefa(Modo::Imagem, "wan2.2-ti2v-5b");
    let a = argumentos(&t, m).join(" ");
    for p in [
        "-M vid_gen --diffusion-model ../../../imagens/modelos/Wan2.2-TI2V-5B-Q8_0.gguf --t5xxl ../../../imagens/modelos/umt5",
        "--video-frames 81 --fps 16 --steps 25 --cfg-scale 5 -s 7 --init-img entrada-1.png --end-img entrada-2.png",
        "-o obra/saida/%05d.png",
    ] {
        assert!(a.contains(p), "{p}: {a}");
    }
    assert!(!a.contains("coat"), "o texto não vai na linha de comando");
    assert!(!argumentos(&TarefaVideo { pedido: PedidoVideo { modo: Modo::Texto, ..t.pedido.clone() }, ..t }, m).contains(&"--init-img".to_string()));

    for (modo, tem, nao_tem) in [(Modo::TrocarPessoa, "referencia = \"obra/referencia.png\"", "forca ="), (Modo::Editar, "forca = 0.5", "referencia = \"")] {
        let (t, m) = tarefa(modo, "wan2.1-vace-1.3b");
        let r = roteiro(&t, m, 81);
        assert!(r.starts_with("# version: 0.0.0") && !r.contains("{{") && r.contains(tem) && !r.contains(nao_tem), "{r}");
        // o texto da pessoa é um literal numa linha só: não vira código
        assert!(r.contains(r#"positivo = "a \"red\" coat\nat night""#) && r.contains("guia = 5.0") && r.contains("caminho_vae = \"../../../imagens/modelos/wan_2.1_vae"), "{r}");
        assert_eq!(r.matches('(').count(), r.matches(')').count());
        assert_eq!(r.matches('{').count(), r.matches('}').count());
    }
}

#[test]
fn le_o_andamento() {
    let mut p = Passos::default();
    assert_eq!(p.linha("[I] Detected model family: Wan2.x (a.gguf)").unwrap().0, "carregando o modelo");
    assert!(p.linha("  |####      | 104/386 -   1.86GB/s").is_none());
    p.linha("[I] sampling started: method=euler, steps=25").unwrap();
    let (e, f) = p.linha("\u{1b}[K  |======>       | 5/25 -   9.74s/it - ETA 03:14").unwrap();
    assert!(e.ends_with("passo 5 de 25") && (0.2..0.4).contains(&f), "{e} {f}");
    p.linha("[I] sample completed in 46.54 s").unwrap();
    assert!(p.linha("  |####| 3/9 -   9.0it/s").is_none(), "a barra da montagem não é passo");
}

#[test]
fn um_arquivo_dividido_so_sai_com_o_ultimo() {
    let (vae, wan, rapido) = ("wan2.2_vae.safetensors", "wan2.2-ti2v-5b", "fastwan2.2-ti2v-5b");
    let com = |prontos: &[&str], nome: &str, fora: &str| modelos::usa_com(nome, fora, &|m| prontos.contains(&m.id));
    assert!(com(&[wan, rapido], vae, wan) && !com(&[wan], vae, wan));
    assert!(!com(&[wan, rapido], "Wan2.2-TI2V-5B-Q8_0.gguf", wan));
    // o LTX das imagens e o do vídeo são o mesmo: um não segura os arquivos do outro
    let ltx = modelos::achar("ltx-2.3").unwrap().pecas[0].1.nome;
    assert!(com(&["ltx-2.3"], ltx, "z-image-turbo") && !com(&["ltx-2.3"], ltx, "ltx-2.3"));
    let vazia = pasta("dividido");
    assert!(!modelos::usa(&vazia, vae, "") && !modelos::algum_no_disco(&vazia));
}

/// Um programa falso no lugar do `sd-cli`: grava os quadros que o pedido espera. Usa o Media Foundation para o MP4.
#[cfg(windows)]
#[test]
fn gera_e_marca_o_video_com_um_programa_falso() {
    let dir = pasta("tarefas");
    let v = abrir(&dir);
    std::fs::write(dir.join("quadro.png"), png(256, 256)).unwrap();
    let ps1 = dir.join("falso.ps1");
    let script = format!("if ($args -notcontains 'vid_gen') {{ exit 9 }}\n0..8 | ForEach-Object {{ Copy-Item '{}' ('obra/saida/{{0:d5}}.png' -f $_) }}\n", dir.join("quadro.png").display());
    std::fs::write(&ps1, script).unwrap();
    let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
    std::fs::write(dir.join("video").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
    let q = PedidoVideo { largura: 256, altura: 256, duracao_s: 9.0 / 16.0, ..pedido(Modo::Texto, "fastwan2.2-ti2v-5b") };
    let id = v.criar(q, &[], b"", "painel").unwrap().id;
    let ate = Instant::now() + Duration::from_secs(60);
    let t = loop {
        let t = v.tarefa(&id).unwrap();
        if t.estado.terminou() {
            break t;
        }
        assert!(Instant::now() < ate, "{t:?}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((t.estado, t.erro.as_str(), t.quadros), (Estado::Pronta, "", 9));
    let b = std::fs::read(v.arquivo(&id, "video.mp4").unwrap()).unwrap();
    assert!(String::from_utf8_lossy(&b).contains("digitalsourcetype/trainedAlgorithmicMedia"));
    assert!(v.arquivo(&id, "capa.jpg").is_some() && v.arquivo(&id, "tarefa.json").is_none());
    assert!(!v.pasta_da_tarefa(&id).join("obra").exists());
    v.apagar(&id).unwrap();
    assert!(v.tarefas().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn continuar_e_aumentar_completam_o_pedido() {
    let v = abrir(&pasta("completar-novos"));
    let fazer = |q: PedidoVideo, e, fps| v.completar(q.clone(), v.escolher_modelo(&q).unwrap(), Some(e), fps);
    // o mesmo tamanho e o mesmo ritmo do vídeo; 5 s a mais
    let (q, n) = fazer(PedidoVideo { mais_s: 5.0, ..pedido(Modo::Continuar, "wan2.2-ti2v-5b") }, (832, 480, 5.0), 16.0).unwrap();
    assert_eq!((q.largura, q.altura, q.fps, n), (832, 480, 16, 160));
    let (q, n) = fazer(pedido(Modo::Continuar, "fastwan2.2-ti2v-5b"), (1920, 1080, 2.0), 60.0).unwrap();
    assert_eq!((q.fps, q.mais_s, n), (16, 5.0, 32 + 80), "60 por segundo não serve ao modelo: vale o padrão dele");
    assert!(q.largura * q.altura <= modelos::achar(&q.modelo).unwrap().area_max);
    assert!(fazer(PedidoVideo { mais_s: 61.0, ..pedido(Modo::Continuar, "") }, (832, 480, 5.0), 16.0).is_err());
    assert!(fazer(pedido(Modo::Continuar, ""), (832, 480, 121.0), 16.0).is_err());

    let (q, n) = fazer(pedido(Modo::AumentarQuadros, ""), (833, 481, 5.0), 15.0).unwrap();
    assert_eq!((q.modelo.as_str(), q.largura, q.altura, q.fps, n), ("rife-4.26", 832, 480, 60, 300));
    assert_eq!(fazer(pedido(Modo::AumentarQuadros, ""), (832, 480, 5.0), 59.94).unwrap().0.fps, 120);
    for fps in [15, 121] {
        assert!(fazer(PedidoVideo { fps, ..pedido(Modo::AumentarQuadros, "") }, (832, 480, 5.0), 15.0).is_err());
    }
    for modo in [Modo::Continuar, Modo::AumentarQuadros] {
        let q = PedidoVideo { positivo: "criança nua".into(), ..pedido(modo, "") };
        assert_eq!(v.criar(q, &[], b"\0\0\0\x20ftypisom", "painel").unwrap_err().motivo, "conteudo_recusado");
    }
    // nunca é o padrão de quem gera
    assert!(modelos::conferir_nome("rife-4.26").is_err() && v.candidatos(None).iter().all(|c| c.nome != "rife-4.26"));
    assert!(Modo::ler("continuar") == Some(Modo::Continuar) && Modo::ler("aumentar_quadros") == Some(Modo::AumentarQuadros));
}

#[test]
fn as_partes_e_os_blocos_fecham_a_conta() {
    let m = modelos::achar("wan2.2-ti2v-5b").unwrap();
    for novos in 1..700 {
        let v = partes_da_continuacao(novos, m);
        assert_eq!(v.iter().sum::<u32>(), novos);
        assert!(v.iter().all(|n| m.quadros_validos(n + 1) > *n) && (novos < 121 || v.iter().all(|n| *n >= 60)), "{novos}: {v:?}");
    }
    for tem in 1..120 {
        for quer in tem + 1..=120 {
            for pontos in [256 * 256, 832 * 480, 3840 * 2160] {
                let (bloco, passo) = blocos(tem, quer, pontos);
                assert!(bloco >= 2 && bloco % passo == 0 && bloco > passo && (passo * quer) % tem == 0, "{tem} {quer}: {bloco} {passo}");
            }
        }
    }
    assert_eq!((blocos(15, 60, 832 * 480), blocos(16, 60, 832 * 480)), ((64, 1), (64, 4)));
    let l = "[0 NVIDIA GeForce RTX 5090]  queueC=2[8]\n[0 NVIDIA GeForce RTX 5090]  bug=0\n[1 Intel UHD]  queueC=1\r\n[2 NVIDIA GeForce RTX 5090]  queueC=2[8]";
    assert_eq!((placa_do_rife(l, "NVIDIA GeForce RTX 5090", 1), placa_do_rife(l, "Intel UHD", 0), placa_do_rife(l, "outra", 0)), (Some(2), Some(1), None));
    let cor = |c| RgbImage::from_pixel(8, 8, image::Rgb(c));
    assert_eq!(desvio(&cor([100, 50, 200]), &cor([96, 55, 100])), [4.0, -5.0, 12.0]);
}

#[test]
fn abre_so_um_pedaco_do_pacote() {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, c) in [("a/um.txt", "primeiro"), ("a/dois.txt", "segundo")] {
        z.start_file(n, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated)).unwrap();
        z.write_all(c.repeat(50).as_bytes()).unwrap();
    }
    let b = z.finish().unwrap().into_inner();
    let de = b.windows(4).enumerate().filter(|(_, w)| *w == b"PK\x03\x04").nth(1).unwrap().0;
    let p = |nome| super::arquivos::Pedaco { nome, de: 0, comprimido: 0, bytes: 350, sha256: "" };
    assert_eq!(modelos::abrir_pedaco(&b[de..], &p("dois.txt")).unwrap(), "segundo".repeat(50).as_bytes());
    assert!(modelos::abrir_pedaco(&b[de..], &p("um.txt")).is_err() && modelos::abrir_pedaco(b"nada", &p("um.txt")).is_err());
}

#[cfg(windows)]
fn esperar(v: &Arc<Video>, id: &str) -> TarefaVideo {
    let ate = Instant::now() + Duration::from_secs(90);
    loop {
        let t = v.tarefa(id).unwrap();
        if t.estado.terminou() {
            return t;
        }
        assert!(Instant::now() < ate, "{t:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Uma barra clara que anda 1,5 ponto por quadro, sobre um fundo parado.
#[cfg(windows)]
fn filme(p: &Path, quadros: u32, fps: u32) {
    let mut e = midia::EscritorMp4::criar(p, 256, 256, fps, None).unwrap();
    for i in 0..quadros {
        let de = 8.0 + 1.5 * i as f32;
        let img = RgbImage::from_fn(256, 256, |x, _| {
            let dentro = ((x as f32 + 1.0).min(de + 16.0) - (x as f32).max(de)).clamp(0.0, 1.0);
            image::Rgb([(30.0 + 200.0 * dentro) as u8; 3])
        });
        e.quadro(img.as_raw()).unwrap();
    }
    e.fechar(midia::MarcaDeIa::Gerado).unwrap();
}

/// O número do quadro que `filme` desenhou, pela posição da barra.
#[cfg(windows)]
fn qual_quadro(q: &midia::Quadro) -> f32 {
    let (soma, peso) = (0..256).fold((0.0, 0.0), |(s, p), x| {
        let c = (f32::from(q.rgb[(128 * 256 + x) * 3]) - 60.0).max(0.0);
        (s + c * (x as f32 + 0.5), p + c)
    });
    (soma / peso - 16.0) / 1.5
}

#[cfg(windows)]
#[test]
fn ler_um_video_nao_perde_nem_repete_quadro() {
    let dir = pasta("leitura");
    for fps in [15, 24, 60] {
        let p = dir.join(format!("{fps}.mp4"));
        filme(&p, 40, fps);
        for comeco in [0, 17] {
            let v: Vec<f32> = midia::abrir(&p, f64::from(comeco) / f64::from(fps), 0.0, fps, 0).unwrap().map(|q| qual_quadro(&q.unwrap())).collect();
            // o arquivo pode dizer que dura um quadro a mais: ali o último se repete
            assert!(v.len() >= (40 - comeco) as usize && v.len() <= (41 - comeco) as usize, "{fps}: {}", v.len());
            for (i, tem) in v.iter().enumerate() {
                assert!((tem - ((comeco as usize + i).min(39)) as f32).abs() < 0.2, "{fps}, de {comeco}, no {i}: {v:?}");
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Um programa falso que faz tantos quadros quantos o pedido manda, com o nome que cada um dos de verdade usa.
#[cfg(windows)]
#[test]
fn continua_e_aumenta_com_um_programa_falso() {
    let dir = pasta("novos");
    let v = abrir(&dir);
    std::fs::write(dir.join("quadro.png"), png(256, 256)).unwrap();
    filme(&dir.join("entrada.mp4"), 20, 15);
    let ps1 = dir.join("falso.ps1");
    let script = format!(
        "$i = [array]::IndexOf($args, '--video-frames'); $p = 'obra/saida'\nif ($i -lt 0) {{ $i = [array]::IndexOf($args, '-n'); $p = 'obra/pronto' }} elseif ($args -notcontains 'obra/ultimo.png') {{ exit 9 }}\n1..([int]$args[$i + 1]) | ForEach-Object {{ Copy-Item '{}' ($p + ('/{{0:d5}}.png' -f $_)) }}\n",
        dir.join("quadro.png").display()
    );
    std::fs::write(&ps1, script).unwrap();
    let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
    std::fs::write(dir.join("video").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
    let entrada = dir.join("entrada.mp4").display().to_string();
    // 20 quadros e mais 150 (duas partes); 20 quadros a 15 por segundo viram 80 a 60
    for (q, quadros, fps) in [
        (PedidoVideo { largura: 256, altura: 256, mais_s: 10.0, ..pedido(Modo::Continuar, "fastwan2.2-ti2v-5b") }, 170, 15.0),
        (PedidoVideo { positivo: String::new(), ..pedido(Modo::AumentarQuadros, "") }, 80, 60.0),
    ] {
        let id = v.criar(PedidoVideo { video_caminho: entrada.clone(), ..q }, &[], b"", "painel").unwrap().id;
        let t = esperar(&v, &id);
        assert_eq!((t.estado, t.erro.as_str(), t.quadros), (Estado::Pronta, "", quadros), "{t:?}");
        let i = midia::informacoes(&v.arquivo(&id, "video.mp4").unwrap()).unwrap();
        assert!((i.fps - fps).abs() < 0.1 && (i.duracao_s - f64::from(quadros) / fps).abs() < 0.1, "{i:?}");
        assert!((t.pedido.duracao_s - 20.0 / 15.0).abs() < 0.02, "a do trecho: {t:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Baixa o RIFE (13 MB) e o roda na placa: `cargo test -p nucleo rife_de_verdade -- --ignored`.
#[cfg(windows)]
#[test]
#[ignore = "baixa da rede e usa a placa de vídeo"]
fn rife_de_verdade() {
    let dir = pasta("rife");
    let v = abrir(&dir);
    v.baixar_modelo("rife-4.26").unwrap();
    let m = modelos::achar("rife-4.26").unwrap();
    let ate = Instant::now() + Duration::from_secs(120);
    while v.andamento_do_download(m).andando {
        assert!(Instant::now() < ate);
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(v.modelo_baixado(m), "{}", v.andamento_do_download(m).erro);
    // mais de um bloco, em duas proporções: 4 para 1 e 15 para 4
    for (tem, n) in [(15, 150), (16, 100)] {
        let entrada = dir.join(format!("entrada-{tem}.mp4"));
        filme(&entrada, n, tem);
        let q = PedidoVideo { video_caminho: entrada.display().to_string(), positivo: String::new(), ..pedido(Modo::AumentarQuadros, "") };
        let t = esperar(&v, &v.criar(q, &[], b"", "painel").unwrap().id);
        assert_eq!((t.estado, t.erro.as_str(), t.quadros), (Estado::Pronta, "", n * 60 / tem), "{t:?}");
        // o instante que a barra mostra, em quadros de entrada: um fora do lugar, numa emenda, seria 1
        let mut pior = (0.0, 0);
        for (i, q) in midia::abrir(&v.arquivo(&t.id, "video.mp4").unwrap(), 0.0, 0.0, 60, 0).unwrap().enumerate() {
            // depois do último quadro de entrada não há para onde andar
            let certo = (i as f32 * tem as f32 / 60.0).min((n - 1) as f32);
            let erro = (qual_quadro(&q.unwrap()) - certo).abs();
            if erro > pior.0 {
                pior = (erro, i);
            }
        }
        println!("{tem} → 60: o maior erro é de {:.2} quadro de entrada, no quadro {}", pior.0, pior.1);
        assert!(pior.0 < 0.5, "{tem}: {pior:?}");
    }
    v.remover_modelo("rife-4.26").unwrap();
    assert!(!v.modelo_baixado(m) && !v.pasta_rife().exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn o_pedido_ao_carregado_diz_o_mesmo_que_a_linha_de_comando() {
    let m = modelos::achar("wan2.2-ti2v-5b").unwrap();
    let t = TarefaVideo { quadros: 17, pedido: PedidoVideo { largura: 480, altura: 288, semente: Some(7), ..pedido(Modo::Imagem, m.id) }, ..TarefaVideo::default() };
    let v = residente::corpo(&t, m, &[vec![1], vec![2]]);
    assert_eq!((v["video_frames"].as_u64(), v["seed"].as_u64(), v["output_format"].as_str()), (Some(17), Some(7), Some("webp")));
    assert!(v["init_image"].is_string() && v["end_image"].is_string() && v["negative_prompt"] == modelos::NEGATIVO_WAN);
    // sem negativo e só com texto, nada a mais
    let r = modelos::achar("fastwan2.2-ti2v-5b").unwrap();
    let v = residente::corpo(&TarefaVideo { pedido: PedidoVideo { modo: Modo::Texto, ..t.pedido.clone() }, ..t }, r, &[vec![1]]);
    assert!(v.get("init_image").is_none() && v.get("negative_prompt").is_none());
    // o aquecimento e o roteiro abrem as partes pelo mesmo caminho: é o que faz o segundo reaproveitar
    let m = modelos::achar("wan2.1-vace-14b").unwrap();
    let a = residente::aquecer(m);
    assert!(["--diffusion-model", "--t5xxl", "--vae"].iter().all(|o| a.contains(&format!("\"../modelos/{}\"", m.arquivo(o)))), "{a}");
}

/// Com a placa: gerar e editar no modelo carregado. `DADOS_REAIS`: uma pasta `dados` com os dois modelos.
#[cfg(windows)]
#[test]
#[ignore = "precisa da placa, do Wan 2.2 5B e do VACE 14B baixados"]
fn o_carregado_gera_e_edita_video() {
    let dados = PathBuf::from(std::env::var("DADOS_REAIS").unwrap());
    let v = abrir(&dados);
    let rodar = |q: &PedidoVideo| {
        let t0 = Instant::now();
        let t = esperar(&v, &v.criar(q.clone(), &[], b"", "painel").unwrap().id);
        assert_eq!((t.estado, t.erro.as_str()), (Estado::Pronta, ""));
        println!("{} em {:.1} s, {} quadros", q.modelo, t0.elapsed().as_secs_f32(), t.quadros);
        v.arquivo(&t.id, "video.mp4").unwrap()
    };
    let quadros = |p: &Path| midia::abrir(p, 0.0, 10.0, 16, 0).unwrap().map(|q| q.unwrap().imagem().unwrap()).collect::<Vec<_>>();
    let diferenca = |a: &Path, b: &Path| {
        let (a, b) = (quadros(a), quadros(b));
        assert_eq!(a.len(), b.len());
        let (mut soma, mut n) = (0u64, 0u64);
        a.iter().zip(&b).for_each(|(x, y)| x.as_raw().iter().zip(y.as_raw()).for_each(|(p, q)| (soma, n) = (soma + u64::from(p.abs_diff(*q)), n + 1)));
        soma as f64 / n as f64
    };
    let gerar = PedidoVideo { positivo: "a boat on a lake".into(), largura: 480, altura: 288, duracao_s: 1.0, fps: 16, passos: 6, semente: Some(7), ..pedido(Modo::Texto, "wan2.2-ti2v-5b") };
    let a = rodar(&gerar);
    v.carregar("wan2.2-ti2v-5b", &|| false).unwrap();
    println!("{:?}", v.imagens.residente().visto());
    let b = rodar(&gerar);
    assert!(v.imagens.residente().tem("video", "wan2.2-ti2v-5b"), "atendeu sem cair");
    println!("diferença ao gerar: {:.3}", diferenca(&a, &b));
    let editar = PedidoVideo { positivo: "a red boat on a frozen lake".into(), video_caminho: a.display().to_string(), largura: 480, altura: 288, fps: 16, passos: 4, semente: Some(7), ..pedido(Modo::Editar, "wan2.1-vace-14b") };
    let c = rodar(&editar);
    assert!(!v.imagens.residente().tem("video", "wan2.2-ti2v-5b"), "outro modelo tira o carregado");
    v.carregar("wan2.1-vace-14b", &|| false).unwrap();
    let d = rodar(&editar);
    assert!(v.imagens.residente().tem("video", "wan2.1-vace-14b"), "atendeu sem cair");
    println!("diferença ao editar: {:.3}", diferenca(&c, &d));
    assert!(v.imagens.residente().soltar_se_parado());
}
