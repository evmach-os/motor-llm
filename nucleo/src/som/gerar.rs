//! Roda o `audiocpp_server` (o mesmo programa da voz) para UMA tarefa: ele abre com o modelo, atende só em 127.0.0.1 e sai ao
//! terminar, devolvendo toda a memória. Cancelar é encerrá-lo; se o motor cair, o *job* do Windows o encerra junto.
//!
//! O texto vai no corpo do pedido HTTP, nunca na linha de comando nem no registro do programa.

use super::modelos::Familia;
use super::onda::Onda;
use super::*;
use crate::trabalho::Trabalho;
use crate::voz::pacote;
use base64::Engine;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};

const PRAZO: Duration = Duration::from_secs(60 * 60);
/// Abrir o programa; os pesos só são lidos no primeiro pedido.
const ABRIR: Duration = Duration::from_secs(120);
/// Um WAV de 4 minutos em estéreo tem 46 MB, e em base64 um terço a mais.
const MAX_RESPOSTA: u64 = 256 << 20;

/// `dados\som\local.json`: no lugar do audio.cpp, outro programa com os mesmos argumentos (só pelo arquivo, para os testes).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ConfigLocal {
    pub comando: Vec<String>,
}

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a geração parou e a memória foi solta")
}

/// O programa aberto. Ao soltar, ele é encerrado.
struct Aberto {
    filho: Child,
    _trabalho: Trabalho,
    porta: u16,
    /// as últimas linhas, para explicar uma queda
    linhas: Arc<Mutex<VecDeque<String>>>,
    /// as etapas terminadas, na ordem em que o programa avisa
    etapas: mpsc::Receiver<String>,
}

impl Drop for Aberto {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Aberto {
    fn caiu(&mut self) -> bool {
        self.filho.try_wait().ok().flatten().is_some()
    }

    /// A conexão cai um instante antes de o Windows dar o processo por encerrado: espera um pouco antes de concluir que não caiu.
    fn caiu_agora(&mut self) -> bool {
        let ate = Instant::now() + Duration::from_secs(1);
        while !self.caiu() {
            if Instant::now() >= ate {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    /// Por que o programa caiu, sem repetir o que a pessoa pediu.
    fn explicar(&self, q: &PedidoSom) -> Falha {
        // o fim da saída ainda pode estar chegando
        std::thread::sleep(Duration::from_millis(100));
        let l = self.linhas.lock().unwrap();
        let tudo = l.iter().cloned().collect::<Vec<_>>().join("\n").to_lowercase();
        if ["out of memory", "failed to allocate", "bad_alloc", "min-free-memory", "not enough"].iter().any(|m| tudo.contains(m)) {
            return interno("faltou memória: feche programas que usam a placa, ou escolha um som mais curto ou um modelo mais leve")
                .com_motivo("sem_memoria");
        }
        let ultima = l.iter().rev().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| "sem explicação".into());
        if [&q.prompt, &q.letra].into_iter().any(|t| crate::voz::repete(&ultima, t)) {
            return interno("o programa de som parou sem terminar; a explicação dele repetia o seu pedido e foi omitida");
        }
        interno(format!("o programa de som parou sem terminar: {ultima}"))
    }
}

impl Som {
    fn config_local(&self) -> ConfigLocal {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub(super) fn comando_de_teste(&self) -> bool {
        !self.config_local().comando.is_empty()
    }

    fn andar(&self, id: &str, etapa: &str, p: f32) {
        if self.tarefa(id).is_some_and(|t| t.etapa != etapa || p - t.progresso >= 0.01) {
            self.mudar(id, |t| {
                t.etapa = etapa.into();
                t.progresso = p.max(t.progresso);
            });
        }
    }

    pub(super) fn gerar(&self, t: &TarefaSom, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let m = modelos::achar(&t.pedido.modelo).ok_or_else(|| invalido("modelo de som desconhecido"))?;
        let r = self.gerar_todos(t, m, parar);
        if r.is_err() {
            // o que saiu antes da falha vale: fica declarado na tarefa; o resto não deixa arquivo
            let prontos = self.tarefa(&t.id).map(|t| t.arquivos).unwrap_or_default();
            for i in 1..=t.pedido.quantidade {
                let nome = format!("som-{i}.wav");
                if !prontos.contains(&nome) {
                    let _ = std::fs::remove_file(self.pasta_da_tarefa(&t.id).join(nome));
                }
            }
        }
        r
    }

    fn gerar_todos(&self, t: &TarefaSom, m: &'static ModeloSom, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let ate = Instant::now() + PRAZO;
        let mut a = self.subir(t, m, parar)?;
        let quantos = t.pedido.quantidade;
        for i in 0..quantos {
            let qual = if quantos > 1 { format!(" {} de {quantos}", i + 1) } else { String::new() };
            self.andar(&t.id, &format!("lendo o modelo{qual}"), i as f32 / quantos as f32);
            let mut onda = self.pedir(&mut a, t, m, i, &qual, ate, parar)?;
            if onda.muda() {
                return Err(interno("o som saiu mudo: tente outra semente ou outra descrição"));
            }
            let segundos = f64::from(t.pedido.segundos);
            if t.pedido.repetir {
                onda.emendar(segundos, f64::from(m.sobra_de(t.pedido.segundos))).map_err(interno)?;
            } else {
                onda.cortar(segundos);
            }
            let nome = format!("som-{}.wav", i + 1);
            std::fs::write(pasta.join(&nome), onda.wav())
                .map_err(|e| interno(format!("não deu para gravar em {}: {e}", pasta.display())))?;
            self.mudar(&t.id, |t| {
                t.arquivos.push(nome);
                (t.taxa_hz, t.canais) = (onda.taxa_hz, u32::from(onda.canais));
            });
        }
        Ok(())
    }

    /// Escolhe a placa, confere o programa e o abre com o modelo.
    fn subir(&self, t: &TarefaSom, m: &'static ModeloSom, parar: &dyn Fn() -> bool) -> Result<Aberto, Falha> {
        let comando = self.config_local().comando;
        let mut cmd = if let Some((programa, args)) = comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            c
        } else {
            let placa = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_placa(m))?;
            self.andar(&t.id, "conferindo o programa", 0.0);
            let ruins = pacote::alterados(&self.programa());
            if !ruins.is_empty() {
                return Err(interno(format!(
                    "o programa de som foi alterado ou está incompleto ({}): remova o modelo e baixe de novo",
                    ruins.join(", ")
                )));
            }
            self.mudar(&t.id, |t| t.placa = placa.nome.clone());
            let mut c = Command::new(self.programa().join(pacote::EXECUTAVEL));
            // só a placa escolhida existe para o filho
            c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").env("CUDA_VISIBLE_DEVICES", placa.indice.to_string());
            c
        };
        let porta = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map_err(|e| interno(format!("sem porta livre: {e}")))?
            .port();
        let (mut leitura, escrita) = std::io::pipe().map_err(|e| interno(e.to_string()))?;
        cmd.current_dir(self.pasta_da_tarefa(&t.id))
            .args(argumentos(m, porta))
            .stdin(Stdio::null())
            .stdout(escrita.try_clone().map_err(|e| interno(e.to_string()))?)
            .stderr(escrita);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // sem janela
        }
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de som não abriu: {e}")))?;
        // solta a ponta de escrita daqui: o fim do cano passa a ser o fim do filho
        drop(cmd);
        let Some(trabalho) = Trabalho::com(&filho) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o programa de som ao motor"));
        };
        let linhas = Arc::new(Mutex::new(VecDeque::new()));
        let (tx, etapas) = mpsc::channel();
        std::thread::spawn({
            let linhas = linhas.clone();
            move || {
                for l in BufReader::new(&mut leitura).split(b'\n').map_while(Result::ok) {
                    let l: String = String::from_utf8_lossy(&l).trim().chars().take(200).collect();
                    if let Some(e) = etapa_da_linha(&l) {
                        let _ = tx.send(e.to_string());
                        continue;
                    }
                    let mut s = linhas.lock().unwrap();
                    s.push_back(l);
                    if s.len() > 20 {
                        s.pop_front();
                    }
                }
            }
        });
        let mut a = Aberto { filho, _trabalho: trabalho, porta, linhas, etapas };
        let ate = Instant::now() + ABRIR;
        loop {
            if parar() {
                return Err(cancelada());
            }
            if a.caiu() {
                return Err(a.explicar(&t.pedido));
            }
            if agente(Duration::from_secs(2)).get(format!("http://127.0.0.1:{porta}/health")).call().is_ok_and(|r| r.status() == 200) {
                return Ok(a);
            }
            if Instant::now() > ate {
                return Err(interno("o programa de som demorou demais para abrir").com_motivo("tempo_esgotado"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Um som. A leitura fica numa thread: parada, ela não segura o cancelamento.
    #[allow(clippy::too_many_arguments)]
    fn pedir(
        &self,
        a: &mut Aberto,
        t: &TarefaSom,
        m: &'static ModeloSom,
        i: u32,
        qual: &str,
        ate: Instant,
        parar: &dyn Fn() -> bool,
    ) -> Result<Onda, Falha> {
        let (url, corpo) = (format!("http://127.0.0.1:{}/v1/tasks/run", a.porta), corpo(&t.pedido, m, i).to_string());
        let (tx, rx) = mpsc::channel::<Result<Onda, String>>();
        std::thread::spawn(move || {
            let ler = || -> Result<Onda, String> {
                let mut r = agente(PRAZO)
                    .post(url)
                    .header("Content-Type", "application/json")
                    .send(corpo)
                    .map_err(|e| format!("não respondeu: {e}"))?;
                let status = r.status().as_u16();
                let mut b = Vec::new();
                r.body_mut().as_reader().take(MAX_RESPOSTA).read_to_end(&mut b).map_err(|e| format!("cortou a resposta: {e}"))?;
                if status != 200 {
                    // a mensagem pode repetir o pedido: só o número sai daqui
                    return Err(format!("recusou o pedido (código {status})"));
                }
                let v: Value = serde_json::from_slice(&b).map_err(|_| "respondeu algo que não é JSON".to_string())?;
                let audio = v["audio"].as_str().ok_or("não devolveu áudio")?;
                let wav = base64::engine::general_purpose::STANDARD.decode(audio).map_err(|_| "devolveu um áudio cortado".to_string())?;
                Onda::ler(&wav)
            };
            let _ = tx.send(ler());
        });
        let (fatia, base) = (1.0 / t.pedido.quantidade as f32, i as f32 / t.pedido.quantidade as f32);
        loop {
            while let Ok(e) = a.etapas.try_recv() {
                if let Some((frase, p)) = andamento(m.familia, &e) {
                    self.andar(&t.id, &format!("{frase}{qual}"), base + fatia * p);
                }
            }
            if parar() {
                return Err(cancelada());
            }
            if Instant::now() > ate {
                return Err(interno("a geração passou de 1 hora e foi encerrada").com_motivo("tempo_esgotado"));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(o)) => return Ok(o),
                Ok(Err(e)) => return Err(if a.caiu_agora() { a.explicar(&t.pedido) } else { interno(format!("o programa de som {e}")) }),
                Err(RecvTimeoutError::Timeout) if a.caiu() => return Err(a.explicar(&t.pedido)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(interno("o programa de som parou")),
            }
        }
    }
}

fn agente(prazo: Duration) -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).proxy(None).timeout_global(Some(prazo)).build().into()
}

/// Caminhos relativos à pasta da tarefa: o programa não abre nomes com letras fora da página de código do Windows.
pub(super) fn argumentos(m: &ModeloSom, porta: u16) -> Vec<String> {
    let threads = (crate::sistema::nucleos_fisicos() / 4).clamp(2, 4).to_string();
    let (familia, opcoes): (&str, &[&str]) = match m.familia {
        // solta as memórias de cada etapa antes da seguinte
        Familia::AceStep { .. } => ("ace_step", &["--session-option", "ace_step.mem_saver=true"]),
        Familia::MossEfeitos => ("moss_soundeffect", &[]),
    };
    let mut a: Vec<String> =
        ["--host", "127.0.0.1", "--port", &porta.to_string(), "--backend", "cuda", "--device", "0", "--threads", &threads]
            .map(String::from)
            .to_vec();
    a.extend(
        [
            "--model",
            &crate::cadastro::argumento("../../modelos/", m.arquivo()),
            "--family",
            familia,
            "--model-id",
            "som",
            "--task",
            "gen",
            "--mode",
            "offline",
        ]
        .map(String::from),
    );
    // o registro traz só os tempos das etapas: sem ele não há andamento
    a.extend(["--no-ui", "--log", "--min-free-memory-mb", "512"].map(String::from));
    a.extend(opcoes.iter().map(|s| s.to_string()));
    a
}

/// O corpo do pedido do som `i` do lote.
pub(super) fn corpo(q: &PedidoSom, m: &ModeloSom, i: u32) -> Value {
    let pedir = f64::from(q.segundos) + if q.repetir { f64::from(m.sobra_de(q.segundos)) } else { 0.0 };
    let semente = q.semente.unwrap_or(1) + i;
    let opcoes = match m.familia {
        Familia::AceStep { planeja } => {
            // o planejador conta em segundos inteiros: pede para cima, e o motor corta
            let mut o = json!({
                "route": "text2music", "duration_sec": pedir.ceil(), "seed": semente, "enable_thinking": planeja,
                "lyrics": if q.letra.is_empty() { "[Instrumental]" } else { q.letra.as_str() },
            });
            if !planeja {
                for k in ["use_cot_metas", "use_cot_caption", "use_cot_language"] {
                    o[k] = json!(false);
                }
            }
            if !q.letra.is_empty() {
                // o planejador reescreveria a descrição, e uma descrição instrumental apaga a voz
                o["use_cot_caption"] = json!(false);
            }
            if let Some(l) = idioma(&q.letra) {
                o["language"] = json!(l);
            }
            if q.bpm > 0 {
                o["bpm"] = json!(q.bpm);
                if q.repetir {
                    // o trecho foi acertado em compassos de 4 tempos
                    o["timesignature"] = json!("4");
                }
            }
            if let Ok(tom) = ler_tom(&q.tom) {
                o["keyscale"] = json!(tom);
            }
            o
        }
        // uma casa decimal, para cima: é o que ele aceita
        Familia::MossEfeitos => json!({ "duration_sec": (pedir * 10.0).ceil() / 10.0, "seed": semente }),
    };
    json!({ "model": "som", "request": { "text": q.prompt, "options": opcoes } })
}

/// O idioma da letra, quando a escrita o denuncia; senão o programa decide (e supõe inglês).
pub(super) fn idioma(letra: &str) -> Option<&'static str> {
    let baixo = letra.to_lowercase();
    let tem = |f: fn(char) -> bool| baixo.chars().any(f);
    let palavra = |l: &[&str]| baixo.split(|c: char| !c.is_alphabetic()).any(|p| l.contains(&p));
    match () {
        _ if tem(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) => Some("ja"),
        _ if tem(|c| ('\u{ac00}'..='\u{d7af}').contains(&c)) => Some("ko"),
        _ if tem(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) => Some("zh"),
        _ if tem(|c| ('\u{0400}'..='\u{04ff}').contains(&c)) => Some("ru"),
        _ if tem(|c| matches!(c, 'ñ' | '¿' | '¡')) => Some("es"),
        _ if tem(|c| matches!(c, 'ã' | 'õ')) || palavra(&["você", "não", "é", "também", "à"]) => Some("pt"),
        _ => None,
    }
}

/// `[TIMING ts=…] ace_step.session.vae_decode_ms 123.4` → o nome da etapa que terminou.
pub(super) fn etapa_da_linha(l: &str) -> Option<&str> {
    let (_, resto) = l.strip_prefix("[TIMING ")?.split_once("] ")?;
    resto.split_whitespace().next()
}

/// A etapa que terminou → a que começa e quanto já foi. A divisão do tempo é aproximada; as etapas são as do programa.
pub(super) fn andamento(f: Familia, etapa: &str) -> Option<(&'static str, f32)> {
    Some(match (f, etapa) {
        (Familia::AceStep { planeja: true }, "ace_step.session.ensure_planner_ms") => ("compondo", 0.15),
        (Familia::AceStep { .. }, "ace_step.session.pre_dit_prepare_ms") => {
            ("gerando o som", if matches!(f, Familia::AceStep { planeja: true }) { 0.6 } else { 0.3 })
        }
        (Familia::AceStep { .. }, "ace_step.session.diffusion_generate_ms") => ("montando o áudio", 0.85),
        (Familia::AceStep { .. }, "ace_step.session.vae_decode_ms") => ("gravando", 0.98),
        (Familia::MossEfeitos, "moss_soundeffect.text.total_ms") => ("gerando o som", 0.15),
        (Familia::MossEfeitos, "moss_soundeffect.dit.sample_ms") => ("montando o áudio", 0.9),
        _ => return None,
    })
}
