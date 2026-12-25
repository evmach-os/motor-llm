//! Sessão AO VIVO pelo contrato, com o Gemma 4 na GPU:
//! 1. quadros empurrados (pixels RGB crus) com `max_quadros` = 3: os mais antigos saem do contexto e a
//!    pergunta só enxerga os 3 últimos;
//! 2. geração automática (`gerar_a_cada_ms`): roda quando chega quadro novo, responde pelo canal com
//!    `pedido_id` `<sessão>-auto-<n>`, NÃO fica no histórico (o prompt da 2ª cresce só o quadro) e não roda
//!    sem quadro novo;
//! 3. `descartar_se_ocupado`: quadro que chega durante uma geração volta `descartado`.
//!
//! Precisa do Gemma 4 E2B em `MOTOR_MODELOS` (padrão `../portable/dados/modelos`) e de uma placa NVIDIA.

#[path = "../../motor/tests/comum/pular.rs"]
mod pular;

use nucleo::config::{Config, ConfigModelo, Dados, Residencia};
use protocolo::externo as ex;
use protocolo::externo::motor_client::MotorClient;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::Streaming;
use tonic::transport::Endpoint;

const GEMMA: &str = "gemma-4-E2B-it";

fn modelos() -> PathBuf {
    std::env::var("MOTOR_MODELOS").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../portable/dados/modelos"))
}

/// Quadro de uma cor só (RGB cru, 320×240).
fn quadro(rgb: [u8; 3], t_ms: f64) -> ex::Parte {
    let dados: Vec<u8> = std::iter::repeat_n(rgb, 320 * 240).flatten().collect();
    let img = ex::Imagem { dados: Some(ex::imagem::Dados::Pixels(ex::Pixels { largura: 320, altura: 240, passo: 0, formato: ex::FormatoPixel::Rgb8 as i32, dados })), orcamento_tokens: 0 };
    ex::Parte { tipo: Some(ex::parte::Tipo::Quadro(ex::QuadroVideo { imagem: Some(img), t_ms })) }
}

fn texto(t: &str) -> ex::Parte {
    ex::Parte { tipo: Some(ex::parte::Tipo::Texto(t.into())) }
}

struct Canal {
    tx: mpsc::UnboundedSender<ex::DoCliente>,
    rx: Streaming<ex::DoMotor>,
}

impl Canal {
    async fn abrir(c: &mut MotorClient<tonic::transport::Channel>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel::<ex::DoCliente>();
        let rx = c.canal(UnboundedReceiverStream::new(rx)).await.unwrap().into_inner();
        Self { tx, rx }
    }
    fn mandar(&self, m: ex::do_cliente::Conteudo) {
        self.tx.send(ex::DoCliente { conteudo: Some(m) }).unwrap();
    }
    /// A próxima mensagem do motor (falha no erro).
    async fn proxima(&mut self, ate: Duration) -> Option<ex::do_motor::Conteudo> {
        match tokio::time::timeout(ate, self.rx.next()).await {
            Err(_) => None,
            Ok(m) => match m.unwrap().unwrap().conteudo.unwrap() {
                ex::do_motor::Conteudo::Erro(e) => panic!("erro do motor: {e:?}"),
                c => Some(c),
            },
        }
    }
    /// A próxima mensagem que `filtro` aceita (falha se não chegar no prazo).
    async fn esperar<T>(&mut self, o_que: &str, prazo: Duration, filtro: impl Fn(ex::do_motor::Conteudo) -> Option<T>) -> T {
        let ate = tokio::time::Instant::now() + prazo;
        loop {
            let resto = ate.saturating_duration_since(tokio::time::Instant::now());
            let m = self.proxima(resto).await.unwrap_or_else(|| panic!("não chegou {o_que} em {prazo:?}"));
            if let Some(v) = filtro(m) {
                return v;
            }
        }
    }
    async fn esperar_aberta(&mut self) {
        self.esperar("SessaoAberta", Duration::from_secs(300), |m| matches!(m, ex::do_motor::Conteudo::SessaoAberta(_)).then_some(())).await
    }
    async fn esperar_adicionado(&mut self) -> ex::Adicionado {
        self.esperar("Adicionado", Duration::from_secs(60), |m| if let ex::do_motor::Conteudo::Adicionado(a) = m { Some(a) } else { None }).await
    }
    async fn esperar_fim(&mut self) -> ex::Fim {
        self.esperar("Fim", Duration::from_secs(60), |m| if let ex::do_motor::Conteudo::Fim(f) = m { Some(f) } else { None }).await
    }
    fn adicionar(&self, sessao: &str, id: &str, partes: Vec<ex::Parte>) {
        self.mandar(ex::do_cliente::Conteudo::Adicionar(ex::Adicionar { pedido_id: id.into(), sessao_id: sessao.into(), partes, ..Default::default() }));
    }
    fn gerar(&self, sessao: &str, id: &str, pergunta: &str, max_tokens: u32) {
        let parametros = Some(ex::Parametros { max_tokens: Some(max_tokens), temperatura: Some(0.0), ..Default::default() });
        self.mandar(ex::do_cliente::Conteudo::Gerar(ex::Gerar { pedido_id: id.into(), sessao_id: sessao.into(), partes: vec![texto(pergunta)], parametros, ..Default::default() }));
    }
    fn abrir_sessao(&self, sessao: &str, av: ex::AoVivo) {
        let parametros = Some(ex::Parametros { max_tokens: Some(16), temperatura: Some(0.0), ..Default::default() });
        self.mandar(ex::do_cliente::Conteudo::AbrirSessao(ex::AbrirSessao { pedido_id: format!("abrir-{sessao}"), sessao_id: sessao.into(), parametros, ao_vivo: Some(av), ..Default::default() }));
    }
}

const VERMELHO: [u8; 3] = [220, 20, 20];
const VERDE: [u8; 3] = [20, 180, 40];
const AZUL: [u8; 3] = [20, 40, 220];
const AMARELO: [u8; 3] = [240, 220, 20];
const PRETO: [u8; 3] = [0, 0, 0];

async fn sessao_ao_vivo() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-ao-vivo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: GEMMA.into(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(GEMMA.into(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());

    // ── 1) janela de quadros: 5 entram, ficam os 3 últimos ──
    let mut k = Canal::abrir(&mut c).await;
    k.abrir_sessao("janela", ex::AoVivo { max_quadros: 3, ..Default::default() });
    k.esperar_aberta().await;
    let mut ultimo = 0;
    for (i, cor) in [VERMELHO, VERDE, AZUL, AMARELO, PRETO].into_iter().enumerate() {
        k.adicionar("janela", &format!("q{i}"), vec![quadro(cor, i as f64 * 1000.0)]);
        let a = k.esperar_adicionado().await;
        assert!(!a.descartado);
        println!("quadro {i}: {} tokens no contexto · {:.0} ms", a.tokens_no_contexto, a.ms);
        ultimo = a.tokens_no_contexto;
    }
    k.gerar("janela", "g1", "Quantos quadros você vê e de que cor é cada um? Responda numa linha.", 40);
    let f = k.esperar_fim().await;
    let resp = f.texto.to_lowercase();
    println!("janela: {:?} · {:?}", f.texto, f.metricas);
    let m = f.metricas.unwrap();
    assert!(m.tokens_reusados + 2 >= ultimo, "a pergunta reaproveita os quadros já processados ({} de {ultimo})", m.tokens_reusados);
    assert!(resp.contains("azul") && resp.contains("amarel"), "vê os quadros que ficaram: {resp:?}");
    assert!(!resp.contains("vermelh") && !resp.contains("verde"), "não vê os que saíram: {resp:?}");
    k.gerar("janela", "g2", "Em que instante (mm:ss) aparece o quadro amarelo? Responda só o instante.", 12);
    let f = k.esperar_fim().await;
    println!("instante: {:?}", f.texto);
    assert!(f.texto.contains("00:03"), "o instante do quadro entra no contexto: {:?}", f.texto);

    // ── 2) geração automática, efêmera ──
    let mut k2 = Canal::abrir(&mut c).await;
    k2.abrir_sessao("auto", ex::AoVivo { max_quadros: 4, gerar_a_cada_ms: 300, pergunta: "Qual é a cor do último quadro? Responda numa palavra.".into(), ..Default::default() });
    k2.esperar_aberta().await;
    k2.adicionar("auto", "a0", vec![quadro(VERMELHO, 0.0)]);
    let t1 = k2.esperar_adicionado().await.tokens_no_contexto;
    let f1 = k2.esperar_fim().await;
    println!("auto 1: {} {:?}", f1.pedido_id, f1.texto);
    assert_eq!(f1.pedido_id, "auto-auto-1");
    assert!(f1.texto.to_lowercase().contains("vermelh"), "{:?}", f1.texto);
    k2.adicionar("auto", "a1", vec![quadro(AZUL, 1000.0)]);
    let t2 = k2.esperar_adicionado().await.tokens_no_contexto;
    let f2 = k2.esperar_fim().await;
    println!("auto 2: {} {:?}", f2.pedido_id, f2.texto);
    assert_eq!(f2.pedido_id, "auto-auto-2");
    assert!(f2.texto.to_lowercase().contains("azul"), "{:?}", f2.texto);
    let (p1, p2) = (f1.metricas.unwrap().tokens_prompt, f2.metricas.unwrap().tokens_prompt);
    assert_eq!(p2 - p1, t2 - t1, "a pergunta/resposta automática não fica no histórico (prompt {p1} → {p2}, contexto {t1} → {t2})");
    // sem quadro novo, não gera
    let ate = tokio::time::Instant::now() + Duration::from_millis(1500);
    while let Some(m) = k2.proxima(ate.saturating_duration_since(tokio::time::Instant::now())).await {
        assert!(matches!(m, ex::do_motor::Conteudo::EstadoModelo(_)), "gerou sem quadro novo: {m:?}");
    }

    println!("2) ok");
    // ── 3) descartar se ocupado ──
    let mut k3 = Canal::abrir(&mut c).await;
    k3.abrir_sessao("ocupada", ex::AoVivo { descartar_se_ocupado: true, ..Default::default() });
    k3.esperar_aberta().await;
    k3.adicionar("ocupada", "o0", vec![quadro(VERDE, 0.0)]);
    assert!(!k3.esperar_adicionado().await.descartado);
    println!("3) descartar se ocupado");
    k3.gerar("ocupada", "longa", "Escreva um poema de oito versos sobre a cor da imagem.", 96);
    k3.adicionar("ocupada", "o1", vec![quadro(AZUL, 500.0)]);
    // o descarte é respondido na hora; o fim da geração vem depois (a ordem entre os dois não importa)
    let (mut descarte, mut fim) = (None, None);
    while descarte.is_none() || fim.is_none() {
        match k3.esperar("Adicionado e Fim", Duration::from_secs(60), Some).await {
            ex::do_motor::Conteudo::Adicionado(a) => descarte = Some(a),
            ex::do_motor::Conteudo::Fim(f) => fim = Some(f),
            _ => {}
        }
    }
    let (a, f) = (descarte.unwrap(), fim.unwrap());
    println!("descarte: {a:?} · fim: {:?}", f.texto);
    assert!(a.descartado, "quadro durante a geração é descartado");
    assert_eq!(f.pedido_id, "longa");
    k3.adicionar("ocupada", "o2", vec![quadro(AZUL, 1000.0)]);
    assert!(!k3.esperar_adicionado().await.descartado, "livre de novo, o quadro entra");
}

/// Critério do plano para o ao vivo: 60 s empurrando quadros a 2 fps (cada um diferente: a torre de visão roda
/// em todos) numa janela de 8. Memória do processo e VRAM estáveis, contexto parado no tamanho da janela, e a
/// pergunta no fim responde sobre o último quadro. Longo (~70 s):
///   cargo test --release -p nucleo --test ao_vivo -- --ignored --nocapture
async fn sessenta_segundos_a_dois_quadros_por_segundo() {
    nucleo::preparar_processo();
    let dados = std::env::temp_dir().join(format!("motor-llm-ao-vivo-60s-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dados);
    let dados = Dados::resolver(Some(dados)).unwrap();
    let mut cfg = Config { pasta_modelos: modelos().canonicalize().unwrap().to_string_lossy().into(), modelo_padrao: GEMMA.into(), ..Config::default() };
    cfg.modelos.clear();
    cfg.modelos.insert(GEMMA.into(), ConfigModelo { dispositivo: "gpu:0".into(), residencia: Residencia::Vram, pre_carregar: false, ..ConfigModelo::default() });
    dados.gravar_config(&cfg).unwrap();
    let n = nucleo::Nucleo::iniciar(dados).unwrap();
    let acessos = nucleo::transporte::abrir(n.clone(), "127.0.0.1:0", "").await.unwrap();
    let mut c = MotorClient::new(Endpoint::from_shared(format!("http://{}", acessos.tcp.unwrap())).unwrap().connect().await.unwrap());

    let cores: [([u8; 3], &str); 6] = [(VERMELHO, "vermelh"), (VERDE, "verde"), (AZUL, "azul"), (AMARELO, "amarel"), (PRETO, "pret"), ([250, 250, 250], "branc")];
    let mut k = Canal::abrir(&mut c).await;
    k.abrir_sessao("longa", ex::AoVivo { max_quadros: 8, descartar_se_ocupado: true, ..Default::default() });
    k.esperar_aberta().await;
    let vram = || motor::placas().first().map(|_| nucleo::sistema::placas()[0].vram_livre).unwrap_or(0);
    let (mut ram0, mut vram0, mut ctx0) = (0u64, 0u64, 0u32);
    let (mut descartados, mut tempos, mut ctx_max) = (0, Vec::new(), 0u32);
    let total = 120;
    let inicio = tokio::time::Instant::now();
    for i in 0..total {
        let alvo = inicio + Duration::from_millis(500 * i as u64);
        tokio::time::sleep_until(alvo).await;
        // quadro de uma cor, com o número dele em alguns pixels (cada quadro é uma imagem nova)
        let (cor, _) = cores[i % cores.len()];
        let mut q = quadro(cor, i as f64 * 500.0);
        if let Some(ex::parte::Tipo::Quadro(qv)) = &mut q.tipo
            && let Some(ex::imagem::Dados::Pixels(p)) = qv.imagem.as_mut().and_then(|im| im.dados.as_mut())
        {
            p.dados[..8].copy_from_slice(&(i as u64).to_le_bytes());
        }
        k.adicionar("longa", &format!("q{i}"), vec![q]);
        let a = k.esperar_adicionado().await;
        if a.descartado {
            descartados += 1;
        } else {
            tempos.push(a.ms);
            ctx_max = ctx_max.max(a.tokens_no_contexto);
        }
        if i == 20 {
            (ram0, vram0, ctx0) = (nucleo::sistema::memoria_processo(), vram(), ctx_max);
        }
    }
    let duracao = inicio.elapsed();
    let (ram1, vram1) = (nucleo::sistema::memoria_processo(), vram());
    let mib = |b: i64| b as f64 / (1 << 20) as f64;
    tempos.sort_by(f64::total_cmp);
    println!(
        "{total} quadros em {:.1} s · processados {} (descartados {descartados}) · por quadro: mediana {:.0} ms, pior {:.0} ms",
        duracao.as_secs_f64(),
        tempos.len(),
        tempos[tempos.len() / 2],
        tempos[tempos.len() - 1]
    );
    println!(
        "do quadro 20 ao 120: RAM do processo {:+.1} MiB · VRAM livre {:+.1} MiB · contexto máx. {ctx0} → {ctx_max} tokens",
        mib(ram1 as i64 - ram0 as i64),
        mib(vram1 as i64 - vram0 as i64)
    );
    assert!(duracao < Duration::from_secs(62), "os quadros acompanharam 2 fps");
    assert!(ram1 < ram0 + (64 << 20), "RAM estável");
    assert!(vram1 + (64 << 20) > vram0, "VRAM estável");
    assert!(ctx_max <= ctx0 + 2, "o contexto fica no tamanho da janela (os mais antigos saem)");
    k.gerar("longa", "fim", "Qual é a cor do último quadro? Uma palavra.", 8);
    let f = k.esperar_fim().await;
    let esperado = cores[(total - 1) % cores.len()].1;
    println!("último quadro: {:?} (esperado {esperado}…)", f.texto);
    assert!(f.texto.to_lowercase().contains(esperado), "responde sobre o último quadro: {:?}", f.texto);
}

/// O que falta nesta máquina para estes testes.
fn falta() -> Option<String> {
    pular::falta_placa().or_else(|| pular::falta_modelo(&modelos().join(GEMMA)))
}

/// Roda um teste assíncrono até o fim (o que o `#[tokio::test]` faria).
fn bloquear(f: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap().block_on(f)
}

fn main() -> std::process::ExitCode {
    pular::rodar(vec![
        pular::teste("sessao_ao_vivo", falta, || bloquear(sessao_ao_vivo())),
        // longo (60 s de quadros): só com --ignored
        pular::teste("sessenta_segundos_a_dois_quadros_por_segundo", falta, || bloquear(sessenta_segundos_a_dois_quadros_por_segundo())).with_ignored_flag(true),
    ])
}
