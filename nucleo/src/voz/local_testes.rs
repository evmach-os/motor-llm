//! O motor local com um programa falso: esta própria suíte, chamada de novo como processo filho.

use super::*;
use crate::voz::Emocao;
use std::io::Write as _;
use std::net::TcpListener;

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-vozlocal-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(p.join("voz")).unwrap();
    p
}

/// O filho. As instruções vêm por variáveis de ambiente da linha de comando falsa: `VOZ=<pasta>` depois do `--`.
#[test]
#[ignore = "é o programa falso, aberto pelos outros testes"]
fn servidor_falso() {
    let args: Vec<String> = std::env::args().collect();
    let depois = |n: &str| args.iter().position(|a| a == n).map(|i| args[i + 1].clone());
    // sem os argumentos do motor, alguém rodou os ignorados: nada a fazer
    let (Some(porta), Some(dir)) = (depois("--port"), depois("VOZ")) else { return };
    let dir = PathBuf::from(dir);
    let ritmo: f64 = std::fs::read_to_string(dir.join("ritmo.txt")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0.0);
    let l = TcpListener::bind(("127.0.0.1", porta.parse().unwrap())).unwrap();
    for c in l.incoming() {
        let dir = dir.clone();
        std::thread::spawn(move || atender(c.unwrap(), &dir, ritmo));
    }
}

fn atender(mut c: std::net::TcpStream, dir: &Path, ritmo: f64) {
    let (mut b, mut x) = (Vec::new(), [0u8; 4096]);
    let (cabeca, corpo) = loop {
        let n = c.read(&mut x).unwrap_or(0);
        if n == 0 {
            return;
        }
        b.extend_from_slice(&x[..n]);
        let t = String::from_utf8_lossy(&b).into_owned();
        if let Some((h, corpo)) = t.split_once("\r\n\r\n") {
            let quer: usize =
                h.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse().ok())).unwrap_or(0);
            if corpo.len() >= quer {
                break (h.to_string(), corpo.to_string());
            }
        }
    };
    if cabeca.starts_with("GET") {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        return;
    }
    let q: Value = serde_json::from_str(&corpo).unwrap();
    let texto = q["input"].as_str().unwrap().to_string();
    let anotar = |t: String| {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("pedidos.txt")).unwrap();
        writeln!(f, "{t}").unwrap();
    };
    let (taxa, _) = ler_wav_mono(&std::fs::read(q["voice_ref"].as_str().unwrap()).unwrap()).unwrap();
    anotar(
        json!({ "texto": texto, "ref": q["reference_text"], "taxa": taxa, "opcoes": q["options"], "pid": std::process::id() }).to_string(),
    );
    if texto.contains("cai") && !dir.join("caiu").exists() {
        std::fs::write(dir.join("caiu"), "").unwrap();
        std::process::exit(3);
    }
    if texto.contains("recusa") {
        let m = format!("não gosto de: {texto}");
        let _ = write!(c, "HTTP/1.1 500 X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{m}", m.len());
        return;
    }
    if texto.contains("vazia") {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nX-Audio-Sample-Rate: 48000\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    if texto.contains("trava") {
        std::thread::sleep(Duration::from_secs(5));
        return;
    }
    // 0,16 s por passo de geração; mais lento com mais passos de difusão, como o de verdade
    let max = q["options"]["max_tokens"].as_u64().unwrap();
    let n = if texto.contains("dispara") {
        max
    } else {
        (texto.chars().count() as f64 * SEGUNDOS_POR_LETRA / SEGUNDOS_POR_TOKEN).ceil() as u64
    };
    let _ = c.write_all(b"HTTP/1.1 200 OK\r\nX-Audio-Sample-Rate: 48000\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n");
    let audio = vec![1u8; 15_360];
    for _ in 0..n.min(max) {
        std::thread::sleep(Duration::from_secs_f64(
            SEGUNDOS_POR_TOKEN * ritmo * q["options"]["num_inference_steps"].as_f64().unwrap() / 10.0,
        ));
        if write!(c, "{:x}\r\n", audio.len()).and_then(|()| c.write_all(&audio)).and_then(|()| c.write_all(b"\r\n")).is_err() {
            anotar(json!({ "cortou": texto }).to_string());
            return;
        }
    }
    let _ = c.write_all(b"0\r\n\r\n");
}

fn registro(dir: &Path) -> Arc<Registro> {
    Arc::new(Registro::novo(dir.join("registros")))
}

struct Caso {
    m: Arc<VoxCpm>,
    dir: PathBuf,
}

const RAPIDOS: Tempos = Tempos { abrir: Duration::from_secs(20), silencio: Duration::from_secs(2), parado: Duration::from_secs(600) };

fn caso(nome: &str, ritmo: f64, qualidade: &str, tempos: Tempos) -> Caso {
    caso_de(&Q8, nome, ritmo, qualidade, tempos)
}

fn caso_de(modelo: &'static Modelo, nome: &str, ritmo: f64, qualidade: &str, tempos: Tempos) -> Caso {
    let dir = pasta(nome);
    let exe = std::env::current_exe().unwrap();
    let comando = [
        exe.to_str().unwrap(),
        "--ignored",
        "--exact",
        "--nocapture",
        "voz::local::testes::servidor_falso",
        "--",
        "VOZ",
        dir.to_str().unwrap(),
    ];
    std::fs::write(dir.join("voz").join("local.json"), json!({ "qualidade": qualidade, "comando": comando }).to_string()).unwrap();
    std::fs::write(dir.join("ritmo.txt"), ritmo.to_string()).unwrap();
    for (nome, taxa) in [("neutra-a.wav", 48_000), ("raiva-b.wav", 16_000)] {
        std::fs::write(dir.join(nome), crate::voz::wav(taxa, &vec![1; taxa as usize * 2 * 6])).unwrap();
    }
    Caso { m: VoxCpm::com_tempos(modelo, &dir, registro(&dir), tempos), dir }
}

impl Caso {
    /// Quantos segundos de áudio saíram, e quando saiu o primeiro som.
    fn falar(&self, texto: &str, cancelado: &dyn Fn() -> bool) -> (f64, f64, Result<(), Falha>) {
        let f = Fala {
            texto,
            idioma: "pt-BR",
            emocao: Emocao::Neutra,
            intensidade: 0.4,
            semente: 7,
            referencias: vec![(self.dir.join("neutra-a.wav"), "texto da neutra")],
            outras: vec![vec![(self.dir.join("raiva-b.wav"), "texto da raiva")]],
            referencia_da_emocao: true,
        };
        let (t, mut s, mut primeiro) = (Instant::now(), 0.0, 0.0);
        let r = self.m.falar(&f, cancelado, &mut |p| {
            if s == 0.0 {
                primeiro = t.elapsed().as_secs_f64();
            }
            assert_eq!(p.taxa_hz, 48_000);
            s += p.pcm.len() as f64 / 96_000.0;
        });
        (s, primeiro, r)
    }

    fn pedidos(&self) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("pedidos.txt"))
            .unwrap_or_default()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn ate(&self, o_que: &str, f: impl Fn(&Self) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(10), "{o_que}: {:?}", self.pedidos());
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

const NUNCA: &dyn Fn() -> bool = &|| false;

#[test]
fn abre_mede_fala_e_prepara_as_outras_emocoes() {
    // 25 passos dão 0,25 s por segundo: sobra folga
    let c = caso("abre", 0.1, "automatico", RAPIDOS);
    assert!(!c.m.carregado() && c.m.pronto().is_ok());
    let (s, _, r) = c.falar("Você voltou, eu estava esperando.", NUNCA);
    r.unwrap();
    assert!((1.9..3.0).contains(&s), "{s}");
    let e = c.m.estado();
    assert_eq!((e["em_uso"].as_str(), e["aberto"].as_bool(), c.m.variante()), (Some("qualidade"), Some(true), BOM), "{e}");
    c.ate("aquecer a raiva", |c| c.pedidos().iter().any(|p| p["ref"] == "texto da raiva"));
    let p = c.pedidos();
    let fala = p.iter().find(|p| p["texto"].as_str().unwrap().starts_with("Você voltou")).unwrap();
    // a gravação chega em 16 kHz, e os ajustes são sempre os mesmos
    assert_eq!((fala["taxa"].as_u64(), fala["ref"].as_str()), (Some(16_000), Some("texto da neutra")));
    let o = &fala["opcoes"];
    assert_eq!(
        (o["num_inference_steps"].as_u64(), o["seed"].as_u64(), o["ultimate_clone"].as_bool(), o["retry_badcase"].as_bool()),
        (Some(25), Some(7), Some(true), Some(false))
    );
    // o mesmo processo atende a segunda fala
    c.falar("De novo.", NUNCA).2.unwrap();
    assert_eq!(c.pedidos().iter().map(|p| p["pid"].as_u64()).collect::<BTreeSet<_>>().len(), 1);
    // mudar a qualidade fecha; a próxima fala abre com ela
    c.m.gravar_qualidade(Qualidade::Rapido).unwrap();
    assert!(!c.m.carregado());
    assert!(!c.m.trabalho().exists(), "as cópias das gravações saem com o programa");
    c.falar("Mais uma.", NUNCA).2.unwrap();
    assert_eq!(c.m.variante(), RAPIDO);
    c.m.soltar();
}

#[test]
fn numa_placa_lenta_o_automatico_fica_no_rapido_e_a_qualidade_junta_audio_antes() {
    assert_eq!((escolher_passos(0.4), escolher_passos(0.6), escolher_passos(0.61)), (BOM, BOM, RAPIDO));
    assert_eq!(adiantamento(100, 0.8), 0.0);
    // 6,6 s de fala a 2 s por segundo: metade precisa estar pronta
    assert!((3.3..4.5).contains(&adiantamento(100, 2.0)));
    let texto = "Fica aqui comigo, por favor.";
    let c = caso("lenta", 0.45, "automatico", RAPIDOS);
    c.falar(texto, NUNCA).2.unwrap();
    assert_eq!(c.m.variante(), RAPIDO, "{}", c.m.estado());
    c.m.soltar();
    // escolhida à mão, a Qualidade é respeitada (1,1 s por segundo), com aviso
    c.m.gravar_qualidade(Qualidade::Qualidade).unwrap();
    c.falar(texto, NUNCA).2.unwrap();
    let e = c.m.estado();
    assert_eq!((e["em_uso"].as_str(), e["devagar"].as_bool()), (Some("qualidade"), Some(true)), "{e}");
    let (s, primeiro, r) = c.falar(texto, NUNCA);
    r.unwrap();
    assert!(primeiro > 0.35 && s > 1.8, "o primeiro som saiu cedo demais: {primeiro} s");
    c.m.soltar();
}

#[test]
fn cancelar_derruba_o_pedido_e_o_programa_continua() {
    let c = caso("cancela", 0.5, "rapido", RAPIDOS);
    c.falar("Oi.", NUNCA).2.unwrap();
    let longo = "Uma frase bem comprida que leva um bom tempo para ser gerada até o fim, com muita coisa.";
    let ate = Instant::now() + Duration::from_millis(500);
    let (_, _, r) = c.falar(longo, &|| Instant::now() > ate);
    assert_eq!(r.unwrap_err().codigo, ex::CodigoErro::Cancelado);
    c.ate("o programa ver o corte", |c| c.pedidos().iter().any(|p| p["cortou"].as_str().is_some_and(|t| t == longo)));
    assert!(c.m.carregado());
    c.falar("Oi de novo.", NUNCA).2.unwrap();
    c.m.soltar();
}

#[test]
fn quedas_travas_e_disparos() {
    let c = caso("quedas", 0.0, "rapido", RAPIDOS);
    // caiu antes do som: abre de novo e fala
    let (s, _, r) = c.falar("Esta cai uma vez.", NUNCA);
    r.unwrap();
    assert!(s > 0.5);
    let pids: BTreeSet<u64> = c.pedidos().iter().filter_map(|p| p["pid"].as_u64()).collect();
    assert_eq!(pids.len(), 2);
    // a recusa não repete a fala
    let e = c.falar("Esta ele recusa.", NUNCA).2.unwrap_err();
    assert!(!e.mensagem.contains("recusa") && e.mensagem.contains("500"), "{}", e.mensagem);
    assert!(c.m.carregado());
    // "certo" e sem nenhum som é erro
    let (s, _, r) = c.falar("Esta sai vazia.", NUNCA);
    assert!(s == 0.0 && r.unwrap_err().mensagem.contains("a voz não saiu"));
    // desembestou: para no limite, e a fala não conta como boa
    let texto = "Esta dispara.";
    let (s, _, r) = c.falar(texto, NUNCA);
    assert!(r.unwrap_err().mensagem.contains("cortada"));
    assert!(s <= f64::from(limite_de_tokens(texto.len())) * SEGUNDOS_POR_TOKEN + 0.01, "{s}");
    // travou: o programa é encerrado, e a próxima fala abre outro
    assert!(c.falar("Esta trava.", NUNCA).2.unwrap_err().mensagem.contains("parou de responder"));
    assert!(!c.m.carregado());
    c.falar("Voltou.", NUNCA).2.unwrap();
    c.m.soltar();
}

#[test]
fn carregar_antes_abre_uma_vez_e_a_fala_ja_encontra_aberto() {
    let c = caso("carregar", 0.0, "rapido", RAPIDOS);
    let mut f = Fala {
        texto: "",
        idioma: "pt-BR",
        emocao: Emocao::Neutra,
        intensidade: 0.4,
        semente: 7,
        referencias: vec![],
        outras: vec![vec![(c.dir.join("raiva-b.wav"), "texto da raiva")]],
        referencia_da_emocao: true,
    };
    assert!(c.m.carregar(&f, NUNCA).unwrap_err().mensagem.contains("referência"));
    assert!(!c.m.carregado());
    f.referencias = vec![(c.dir.join("neutra-a.wav"), "texto da neutra")];
    c.m.carregar(&f, NUNCA).unwrap();
    assert!(c.m.carregado());
    // já aberto: nada é gerado de novo, e a fala é o único pedido novo
    let antes = c.pedidos().len();
    c.m.carregar(&f, NUNCA).unwrap();
    assert_eq!(c.pedidos().len(), antes);
    c.falar("Oi.", NUNCA).2.unwrap();
    assert_eq!(c.pedidos()[antes]["texto"], "Oi.");
    c.m.soltar();
    assert!(!c.m.carregado());
}

#[test]
fn parado_solta_a_memoria_e_abertura_ruim_diz_por_que() {
    let c = caso("parado", 0.0, "rapido", Tempos { parado: Duration::from_millis(600), ..RAPIDOS });
    c.falar("Oi.", NUNCA).2.unwrap();
    c.ate("fechar sozinho", |c| !c.m.carregado());
    // um comando que não é o programa: termina logo
    let exe = std::env::current_exe().unwrap();
    std::fs::write(c.dir.join("voz").join("local.json"), json!({ "comando": [exe, "--opcao-que-nao-existe"] }).to_string()).unwrap();
    let e = c.falar("Oi.", NUNCA).2.unwrap_err();
    assert!(e.mensagem.contains("fechou ao abrir"), "{}", e.mensagem);
    assert!(!c.m.estado()["erro"].as_str().unwrap().is_empty());
}

#[test]
fn sem_baixar_nao_esta_pronto_e_remover_so_apaga_o_modelo() {
    let dir = pasta("remover");
    let m = VoxCpm::com_tempos(&Q8, &dir, registro(&dir), RAPIDOS);
    assert!(!m.instalado() && m.pronto().unwrap_err().contains("não foi baixado"));
    std::fs::create_dir_all(m.programa()).unwrap();
    std::fs::write(m.programa().join("ggml.dll"), "x").unwrap();
    std::fs::write(dir.join("voz").join("outra.txt"), "fica").unwrap();
    assert!(pacote::alterados(&m.programa()).contains(&"ggml.dll"));
    m.remover().unwrap();
    assert!(!m.programa().exists() && dir.join("voz").join("outra.txt").exists());
    // o pacote só entrega o que confere
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("ggml.dll", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(b"outra coisa").unwrap();
    std::fs::write(dir.join("p.zip"), z.finish().unwrap().into_inner()).unwrap();
    assert!(pacote::abrir_zip(&dir.join("p.zip"), &dir.join("aberto")).unwrap_err().contains("não confere"));
    assert!(!dir.join("aberto").join("ggml.dll").exists());
}

#[test]
fn os_dois_modelos_dividem_o_programa_e_a_reserva_segue_a_maior_gravacao() {
    let dir = pasta("dois");
    let l = VoxCpm::abrir(&dir, &registro(&dir));
    assert_eq!(l.iter().map(|m| m.modelo.nome).collect::<Vec<_>>(), [Q4.nome, Q8.nome]);
    std::fs::create_dir_all(l[0].programa()).unwrap();
    for m in &l {
        std::fs::write(m.pesos(), "x").unwrap();
    }
    l[0].remover().unwrap();
    assert!(!l[0].pesos().exists() && l[1].pesos().exists() && l[1].programa().exists(), "o outro ainda usa o programa");
    l[1].remover().unwrap();
    assert!(!l[1].programa().exists());

    // a gravação de 48 kHz conta pelo tamanho em 16 kHz
    let c = caso_de(&Q4, "reserva", 0.0, "rapido", RAPIDOS);
    let longa = c.dir.join("raiva-longa.wav");
    std::fs::write(&longa, crate::voz::wav(48_000, &vec![1; 48_000 * 2 * 12])).unwrap();
    assert_eq!((amostras(&c.dir.join("neutra-a.wav")), amostras(&longa)), (96_000, 192_000));
    c.falar("Oi.", NUNCA).2.unwrap();
    let cabe = |c: &Caso| c.m.processo.lock().unwrap().as_ref().unwrap().cabe;
    assert_eq!(cabe(&c), 184_320);
    // com uma maior que a reserva, ele reabre sem limite
    std::fs::rename(&longa, c.dir.join("raiva-b.wav")).unwrap();
    c.falar("Oi.", NUNCA).2.unwrap();
    assert_eq!(cabe(&c), usize::MAX);
    c.m.soltar();
}

/// De ponta a ponta, com o programa e os pesos de verdade, na placa. `VOZ_REAL` = uma pasta com os
/// arquivos de [`pacote`] já baixados, `referencia.wav` e `referencia.txt`.
#[test]
#[ignore = "usa a placa e o modelo de verdade (VOZ_REAL)"]
fn voxcpm2_de_verdade() {
    let Some(real) = std::env::var_os("VOZ_REAL").map(PathBuf::from) else { return };
    for modelo in [&Q8, &Q4] {
        de_verdade(modelo, &real);
    }
}

fn de_verdade(modelo: &'static Modelo, real: &Path) {
    println!("{}", modelo.nome);
    let inicio = Instant::now();
    let dir = pasta(&format!("real-{}", modelo.nome));
    let m = VoxCpm::com_tempos(modelo, &dir, registro(&dir), TEMPOS);
    std::fs::create_dir_all(m.modelos()).unwrap();
    // como se o download tivesse acabado de chegar: confere, abre os pacotes e põe no lugar
    for a in m.arquivos() {
        std::fs::hard_link(real.join(a.nome), m.novo(a)).unwrap();
    }
    m.baixar().unwrap();
    while m.estado()["baixando"] == true {
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("instalado em {:?}: {}", inicio.elapsed(), m.estado()["erro"]);
    assert!(m.baixado());
    m.pronto().unwrap();
    let texto = std::fs::read_to_string(real.join("referencia.txt")).unwrap();
    let falar = |frase: &str| {
        let f = Fala {
            texto: frase,
            idioma: "pt-BR",
            emocao: Emocao::Neutra,
            intensidade: 0.4,
            semente: 20,
            referencias: vec![(real.join("referencia.wav"), texto.trim())],
            outras: Vec::new(),
            referencia_da_emocao: true,
        };
        let (t, mut s, mut primeiro, mut pico) = (Instant::now(), 0.0, 0.0, 0i32);
        m.falar(&f, NUNCA, &mut |p| {
            if s == 0.0 {
                primeiro = t.elapsed().as_secs_f64();
            }
            s += p.pcm.len() as f64 / 2.0 / f64::from(p.taxa_hz);
            pico = p.pcm.as_chunks::<2>().0.iter().map(|b| i32::from(i16::from_le_bytes(*b)).abs()).max().unwrap_or(0).max(pico);
        })
        .unwrap();
        println!("primeiro som {primeiro:.2} s · {s:.2} s de áudio em {:.2} s · {}", t.elapsed().as_secs_f64(), m.estado());
        assert!(s > 1.0 && pico > 1000);
    };
    falar("Eu passei no mercado antes de vir pra cá.");
    falar("Comprei pão, café e umas frutas. Depois a gente resolve o resto.");
    m.soltar();
}
