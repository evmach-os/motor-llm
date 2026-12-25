use super::gerar::{ConfigLocal, andamento, argumentos, corpo, etapa_da_linha, idioma};
use super::modelos::{Familia, MODELOS, achar, conferir_nome};
use super::onda::Onda;
use super::*;

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-som-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("som")).unwrap();
    p
}

fn abrir(dir: &Path) -> Arc<Som> {
    Som::abrir(dir, Arc::new(Registro::novo(dir.join("registros"))), Arc::new(Desempenho::novo(dir.join("desempenho"))))
}

fn musica(prompt: &str) -> PedidoSom {
    PedidoSom { tipo: Tipo::Musica, prompt: prompt.into(), ..Default::default() }
}

fn efeito(prompt: &str) -> PedidoSom {
    PedidoSom { tipo: Tipo::Efeito, prompt: prompt.into(), ..Default::default() }
}

fn esperar(s: &Som, id: &str) -> TarefaSom {
    let ate = Instant::now() + Duration::from_secs(40);
    loop {
        let t = s.tarefa(id).unwrap();
        if t.estado.terminou() {
            return t;
        }
        assert!(Instant::now() < ate, "{t:?}");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn o_catalogo_e_coerente() {
    for m in MODELOS {
        assert!(m.musica || m.efeito, "{}", m.id);
        assert!(m.segundos_min > 0.0 && m.segundos >= m.segundos_min && m.segundos + m.sobra <= m.segundos_max, "{}", m.id);
        // a mistura cabe no menor trecho, e o que se gera basta para `Onda::emendar` (mais que o dobro da sobra)
        let sobra = m.sobra_de(m.segundos_min);
        assert!(sobra > 0.0 && sobra * 2.0 <= m.segundos_min && m.segundos_min + sobra > sobra * 2.0, "{}", m.id);
        // só licenças que deixam vender o que se gera
        assert!(["MIT", "Apache-2.0"].contains(&m.licencas[0].nome), "{}", m.id);
    }
    for t in [Tipo::Musica, Tipo::Efeito] {
        let m = MODELOS.iter().find(|m| m.faz(t)).unwrap();
        assert!(conferir_nome(t, m.id).is_ok() && conferir_nome(t, "@medio").is_ok() && conferir_nome(t, "nada").is_err());
    }
    assert!(conferir_nome(Tipo::Efeito, "ace-step-1.5-turbo").is_err());
    assert_eq!((Tipo::ler("efeito"), Tipo::ler("ruido")), (Some(Tipo::Efeito), None));
}

#[test]
fn confere_e_completa_o_pedido() {
    let s = abrir(&pasta("conferir"));
    let ok = |q: PedidoSom| s.completar(q).map(|(q, _)| q).unwrap();
    let q = ok(musica(" lo-fi calmo "));
    assert_eq!((q.modelo.as_str(), q.prompt.as_str(), q.segundos, q.quantidade), ("ace-step-1.5-turbo", "lo-fi calmo", 30.0, 1));
    assert_eq!(ok(efeito("rain")).modelo, "moss-soundeffect-v2");
    // repetindo com ritmo, o trecho fecha em compassos de 4 tempos: a 120 bpm, 2 s cada
    let q = ok(PedidoSom { repetir: true, bpm: 120, segundos: 15.1, ..musica("rock") });
    assert!((q.segundos - 16.0).abs() < 1e-4, "{}", q.segundos);
    let q = ok(PedidoSom { bpm: 120, segundos: 15.1, ..musica("rock") });
    assert_eq!(q.segundos, 15.1, "sem repetir, a duração é a pedida");

    for (q, trecho) in [
        (musica(" "), "descreva"),
        (PedidoSom { modelo: "nada".into(), ..musica("x") }, "desconhecido"),
        (PedidoSom { modelo: "moss-soundeffect-v2".into(), ..musica("x") }, "não faz música"),
        (PedidoSom { letra: "la la".into(), ..efeito("x") }, "só para música"),
        (PedidoSom { bpm: 9, ..musica("x") }, "bpm"),
        (PedidoSom { tom: "H".into(), ..musica("x") }, "tom"),
        (PedidoSom { segundos: 31.0, ..efeito("x") }, "duração"),
        (PedidoSom { segundos: 30.0, repetir: true, ..efeito("x") }, "repete"),
        (PedidoSom { quantidade: 9, ..efeito("x") }, "até 8"),
    ] {
        let f = s.completar(q.clone()).map(|_| ()).unwrap_err();
        assert!(f.mensagem.contains(trecho), "{q:?}: {}", f.mensagem);
    }
    assert_eq!(s.criar(efeito("rain"), "painel").unwrap_err().motivo, "modelo_ausente");
    assert!(s.tarefas().is_empty());
}

#[test]
fn le_o_tom() {
    for (de, para) in [("C", "C major"), ("Am", "A minor"), ("F#", "F# major"), ("Bbm", "Bb minor"), (" E minor ", "E minor")] {
        assert_eq!(ler_tom(de).unwrap(), para);
    }
    for ruim in ["", "H", "am", "A7", "C##"] {
        assert!(ler_tom(ruim).is_err(), "{ruim}");
    }
}

#[test]
fn o_pedido_que_vai_para_o_programa() {
    let m = achar("ace-step-1.5-turbo").unwrap();
    let q = PedidoSom { segundos: 10.0, repetir: true, bpm: 96, tom: "Am".into(), semente: Some(7), ..musica("trilha de taverna") };
    let c = corpo(&q, m, 2);
    let o = &c["request"]["options"];
    assert_eq!((c["model"].as_str(), c["request"]["text"].as_str()), (Some("som"), Some("trilha de taverna")));
    // o trecho mais o que se mistura na emenda; a semente anda com o lote
    assert_eq!((o["duration_sec"].as_f64(), o["seed"].as_u64(), o["bpm"].as_u64()), (Some(12.0), Some(9), Some(96)));
    assert_eq!(
        (o["keyscale"].as_str(), o["timesignature"].as_str(), o["lyrics"].as_str()),
        (Some("A minor"), Some("4"), Some("[Instrumental]"))
    );
    assert_eq!((o["enable_thinking"].as_bool(), o.get("language")), (Some(true), None));

    let o = corpo(&PedidoSom { letra: "Não vá embora".into(), ..q.clone() }, m, 0)["request"]["options"].clone();
    assert_eq!(
        (o["lyrics"].as_str(), o["language"].as_str(), o["use_cot_caption"].as_bool()),
        (Some("Não vá embora"), Some("pt"), Some(false))
    );
    let o = corpo(&q, achar("ace-step-1.5-turbo-leve").unwrap(), 0)["request"]["options"].clone();
    assert_eq!((o["enable_thinking"].as_bool(), o["use_cot_metas"].as_bool()), (Some(false), Some(false)));
    let o = corpo(&PedidoSom { segundos: 1.23, semente: Some(1), ..efeito("rain") }, achar("moss-soundeffect-v2").unwrap(), 0)["request"]["options"].clone();
    assert_eq!(o, json!({ "duration_sec": 1.3, "seed": 1 }));

    let a = argumentos(m, 5001).join(" ");
    assert!(
        a.contains("--host 127.0.0.1 --port 5001") && a.contains("--model ../../modelos/ace-step-1.5-turbo-q8_0.gguf --family ace_step"),
        "{a}"
    );
    assert!(a.contains("--task gen --mode offline") && !a.contains("taverna"), "{a}");
}

#[test]
fn reconhece_o_idioma_da_letra() {
    for (l, i) in [
        ("O sol não vem", Some("pt")),
        ("¿Dónde estás?", Some("es")),
        ("さくら", Some("ja")),
        ("사랑", Some("ko")),
        ("月亮", Some("zh")),
        ("We rise again", None),
        ("", None),
    ] {
        assert_eq!(idioma(l), i, "{l}");
    }
}

#[test]
fn le_as_etapas_do_programa() {
    let e = etapa_da_linha("[TIMING ts=20261223-101010] ace_step.session.diffusion_generate_ms 812.5").unwrap();
    assert_eq!(andamento(Familia::AceStep { planeja: true }, e), Some(("montando o áudio", 0.85)));
    assert_eq!(andamento(Familia::MossEfeitos, e), None);
    assert!(etapa_da_linha("[TRACE ts=1] x 1").is_none() && etapa_da_linha("qualquer coisa").is_none());
    // o andamento só cresce
    for (f, etapas) in [
        (
            Familia::AceStep { planeja: true },
            &[
                "ace_step.session.ensure_planner_ms",
                "ace_step.session.pre_dit_prepare_ms",
                "ace_step.session.diffusion_generate_ms",
                "ace_step.session.vae_decode_ms",
            ][..],
        ),
        (
            Familia::AceStep { planeja: false },
            &["ace_step.session.pre_dit_prepare_ms", "ace_step.session.diffusion_generate_ms", "ace_step.session.vae_decode_ms"],
        ),
        (Familia::MossEfeitos, &["moss_soundeffect.text.total_ms", "moss_soundeffect.dit.sample_ms"]),
    ] {
        let p: Vec<f32> = etapas.iter().map(|e| andamento(f, e).unwrap().1).collect();
        assert!(p.is_sorted() && p.iter().all(|x| (0.0..1.0).contains(x)), "{p:?}");
    }
}

/// Um programa falso no lugar do audio.cpp: este mesmo teste, noutro processo. `modo.txt` diz o que ele faz.
#[test]
#[ignore = "é o filho dos testes de geração: sozinho, não testa nada"]
fn servidor_falso() {
    use base64::Engine;
    use std::io::{BufRead, BufReader, Read, Write};
    let args: Vec<String> = std::env::args().collect();
    let Some(dir) = args.iter().position(|a| a == "SOM").and_then(|i| args.get(i + 1)).map(PathBuf::from) else { return };
    let porta: u16 = args.iter().position(|a| a == "--port").and_then(|i| args.get(i + 1)).unwrap().parse().unwrap();
    let modo = std::fs::read_to_string(dir.join("modo.txt")).unwrap();
    let l = std::net::TcpListener::bind(("127.0.0.1", porta)).unwrap();
    println!();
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
        let responder = |status: &str, corpo: &str| {
            let mut c = &c;
            let _ = write!(
                c,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                corpo.len()
            );
        };
        if primeira.contains("/health") {
            responder("200 OK", "{}");
            continue;
        }
        std::fs::write(dir.join("corpo.json"), &corpo).unwrap();
        match modo.trim() {
            "lento" => std::thread::sleep(Duration::from_secs(60)),
            "cai" => {
                eprintln!("ggml_cuda: out of memory");
                std::process::exit(3);
            }
            "vaza" => {
                let v: Value = serde_json::from_slice(&corpo).unwrap();
                eprintln!("fatal: cannot tokenize '{}'", v["request"]["text"].as_str().unwrap());
                std::process::exit(4);
            }
            "recusa" => responder("400 Bad Request", r#"{"error":"o pedido secreto"}"#),
            _ => {
                println!("[TIMING ts=1] moss_soundeffect.text.total_ms 10");
                println!("[TIMING ts=1] moss_soundeffect.dit.sample_ms 10");
                std::thread::sleep(Duration::from_millis(400));
                let v: Value = serde_json::from_slice(&corpo).unwrap();
                let segundos = v["request"]["options"]["duration_sec"].as_f64().unwrap();
                let n = (segundos * 8000.0) as usize;
                let mudo = modo.trim() == "mudo";
                let o = Onda {
                    taxa_hz: 8000,
                    canais: 1,
                    amostras: (0..n).map(|i| if mudo { 0 } else { ((i as f64 * 0.137).sin() * 9000.0) as i16 }).collect(),
                };
                responder("200 OK", &json!({ "audio": base64::engine::general_purpose::STANDARD.encode(o.wav()), "sample_rate": 8000, "channels": 1, "timing": null }).to_string());
            }
        }
    }
}

fn com(dir: &Path, modo: &str) {
    let exe = std::env::current_exe().unwrap();
    let comando =
        [exe.to_str().unwrap(), "--ignored", "--exact", "--nocapture", "som::testes::servidor_falso", "--", "SOM", dir.to_str().unwrap()]
            .map(String::from)
            .to_vec();
    std::fs::write(dir.join("som").join("local.json"), serde_json::to_vec(&ConfigLocal { comando }).unwrap()).unwrap();
    std::fs::write(dir.join("modo.txt"), modo).unwrap();
}

#[test]
fn gera_o_lote_emenda_e_grava_wav() {
    let dir = pasta("gera");
    let s = abrir(&dir);
    com(&dir, "ok");
    let mut mudancas = s.assinar();
    let t = esperar(
        &s,
        &s.criar(PedidoSom { segundos: 2.0, repetir: true, quantidade: 2, semente: Some(40), ..efeito("rain on a roof") }, "painel")
            .unwrap()
            .id,
    );
    assert_eq!((t.estado, t.erro.as_str(), t.taxa_hz, t.canais), (Estado::Pronta, "", 8000, 1));
    assert_eq!(t.arquivos, ["som-1.wav", "som-2.wav"]);
    let o = Onda::ler(&std::fs::read(s.arquivo(&t.id, "som-2.wav").unwrap()).unwrap()).unwrap();
    assert_eq!(o.quadros(), 16_000, "o que se gerou a mais virou emenda");
    // o segundo do lote usa a semente seguinte
    let c: Value = serde_json::from_slice(&std::fs::read(dir.join("corpo.json")).unwrap()).unwrap();
    assert_eq!((c["request"]["options"]["seed"].as_u64(), c["request"]["options"]["duration_sec"].as_f64()), (Some(41), Some(3.0)));
    let mut etapas = Vec::new();
    while let Ok(m) = mudancas.try_recv() {
        etapas.push(m.etapa);
    }
    assert!(etapas.iter().any(|e| e == "montando o áudio 1 de 2"), "{etapas:?}");
    // só o que a tarefa declara sai pelo contrato
    assert!(s.arquivo(&t.id, "tarefa.json").is_none() && s.arquivo(&t.id, "..\\..\\local.json").is_none());

    // o que ficou no disco volta; apagar tira tudo
    let s = abrir(&dir);
    assert_eq!(s.tarefas().len(), 1);
    s.apagar(&t.id).unwrap();
    assert!(s.tarefas().is_empty() && !s.pasta_da_tarefa(&t.id).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// O menor trecho que o modelo aceita também emenda: a mistura encolhe junto.
#[test]
fn emenda_o_menor_trecho() {
    let dir = pasta("curto");
    let s = abrir(&dir);
    com(&dir, "ok");
    let t = esperar(&s, &s.criar(PedidoSom { segundos: 0.5, repetir: true, ..efeito("click") }, "painel").unwrap().id);
    assert_eq!((t.estado, t.erro.as_str()), (Estado::Pronta, ""));
    assert_eq!(Onda::ler(&std::fs::read(s.arquivo(&t.id, "som-1.wav").unwrap()).unwrap()).unwrap().quadros(), 4000);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fila_respeita_a_prioridade_e_o_cancelamento_e_na_hora() {
    let dir = pasta("fila");
    let s = abrir(&dir);
    com(&dir, "lento");
    let a = s.criar(efeito("a"), "painel").unwrap().id;
    // só depois de o primeiro começar: senão a urgente passaria na frente dele também
    let ate = Instant::now() + Duration::from_secs(20);
    while s.tarefa(&a).unwrap().estado == Estado::NaFila {
        assert!(Instant::now() < ate);
        std::thread::sleep(Duration::from_millis(10));
    }
    let b = s.criar(efeito("b"), "painel").unwrap().id;
    let urgente = s.criar(PedidoSom { prioridade: 5, ..efeito("c") }, "grpc").unwrap().id;
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!((s.tarefa(&a).unwrap().estado, s.gerando()), (Estado::Gerando, true));
    assert!(s.apagar(&a).is_err() && s.remover_modelo("moss-soundeffect-v2").is_err());
    let t0 = Instant::now();
    assert!(s.cancelar(&a) && esperar(&s, &a).estado == Estado::Cancelada);
    assert!(t0.elapsed() < Duration::from_secs(5) && !s.cancelar(&a));
    // a urgente chegou por último e passa na frente
    let ate = Instant::now() + Duration::from_secs(20);
    while s.tarefa(&urgente).unwrap().estado == Estado::NaFila {
        assert!(Instant::now() < ate);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert_eq!(s.tarefa(&b).unwrap().estado, Estado::NaFila);
    for id in [&b, &urgente] {
        assert!(s.cancelar(id) && esperar(&s, id).estado == Estado::Cancelada);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explica_as_falhas_sem_repetir_o_pedido() {
    let dir = pasta("falhas");
    let s = abrir(&dir);
    for (modo, motivo, trecho) in
        [("cai", "sem_memoria", "faltou memória"), ("recusa", "", "código 400"), ("mudo", "", "mudo"), ("vaza", "", "foi omitida")]
    {
        com(&dir, modo);
        let t = esperar(&s, &s.criar(PedidoSom { segundos: 1.0, ..efeito("um segredo do cliente") }, "painel").unwrap().id);
        assert!(t.estado == Estado::Erro && t.motivo == motivo && t.erro.contains(trecho), "{modo}: {t:?}");
        assert!(!t.erro.contains("secreto") && !t.erro.contains("segredo") && t.arquivos.is_empty(), "{modo}: {}", t.erro);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
