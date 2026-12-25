//! Tira o movimento do vídeo. O modelo livre roda aqui mesmo (`extrair_livre`); o GEM-X, no `movimento.exe`: um processo por etapa, com um modelo só na placa por vez. Ao fim de cada etapa toda a memória volta;
//! cancelar é encerrá-lo e, se o motor cair, o *job* do Windows o encerra junto.
//!
//! Os quadros vão pela entrada do processo, em RGB; o vídeo é lido de novo em cada etapa, para nunca ficar inteiro na memória.
//! O programa é o de ferramentas/movimento/main.cpp, onde está o formato de cada arquivo.

use super::seguir::{Caixa, seguir};
use super::*;
use crate::trabalho::Trabalho;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;

const PRAZO: Duration = Duration::from_secs(3 * 60 * 60);
/// A cadência em que o modelo foi treinado; a pedida sai no fim, por interpolação.
const FPS_MODELO: u32 = 30;
const LADO: u32 = 1280;
/// Quadros em que ainda vale o ponto marcado pela pessoa.
const PROCURAR_NO_PONTO: usize = 15;
/// Do GEM-X.
const JUNTAS: usize = 77;
/// Quadros de suavização para `suavizar` = 1.
const SUAVIZAR_MAX: f32 = 4.0;

/// O vídeo que chegou em bytes, na pasta da tarefa.
pub(super) const ENTRADA: &str = "entrada.video";
const PESSOAS: &str = "pessoas.bin";
const CAIXAS: &str = "caixas.bin";
const PONTOS: &str = "pontos.bin";
const CORPO: &str = "corpo.bin";
const BRUTO: &str = "bruto.bin";

/// O que só serve durante a tarefa.
pub(super) fn limpar(pasta: &Path) {
    for n in [ENTRADA, PESSOAS, CAIXAS, PONTOS, CORPO, BRUTO] {
        let _ = std::fs::remove_file(pasta.join(n));
    }
}

/// `dados\movimento\local.json`: no lugar do programa, outro com os mesmos argumentos (só pelo arquivo, para os testes).
#[derive(Default, Deserialize)]
#[serde(default)]
struct ConfigLocal {
    comando: Vec<String>,
}

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a extração parou e a memória foi solta")
}

fn demorou() -> Falha {
    interno("a extração passou de 3 horas e foi encerrada").com_motivo("tempo_esgotado")
}

fn video_de(t: &TarefaMovimento, pasta: &Path) -> PathBuf {
    if t.pedido.video.is_empty() { pasta.join(ENTRADA) } else { PathBuf::from(&t.pedido.video) }
}

fn capa(q: crate::midia::Quadro) -> Result<Vec<u8>, Falha> {
    let (largura, altura) = (q.largura, q.altura);
    let i = q.imagem().ok_or_else(cortado)?;
    jpeg(&image::imageops::thumbnail(&i, 640, (640 * altura / largura.max(1)).max(1))).map_err(interno)
}

/// O programa aberto. Ao soltar, ele é encerrado.
struct Aberto {
    filho: Child,
    _trabalho: Trabalho,
}

impl Drop for Aberto {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

/// O que é igual nas etapas de uma tarefa.
struct Contexto<'a> {
    id: &'a str,
    pasta: PathBuf,
    comando: Vec<String>,
    placa: Option<String>,
    video: PathBuf,
    inicio_s: f64,
    duracao_s: f64,
    ate: Instant,
    parar: &'a dyn Fn() -> bool,
}

struct Etapa<'a> {
    frase: &'a str,
    args: Vec<String>,
    /// lê o vídeo?
    com_video: bool,
    quadros: u64,
    /// de quanto a quanto do progresso
    de: f32,
    ate: f32,
}

/// O que se soube do vídeo ao passá-lo a uma etapa.
#[derive(Default)]
struct Passado {
    quadros: u64,
    primeiro: Option<crate::midia::Quadro>,
}

impl Movimento {
    fn comando_local(&self) -> Vec<String> {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice::<ConfigLocal>(&b).ok()).unwrap_or_default().comando
    }

    pub(super) fn comando_de_teste(&self) -> bool {
        !self.comando_local().is_empty()
    }

    fn andar(&self, id: &str, etapa: &str, p: f32) {
        if self.tarefa(id).is_some_and(|t| t.etapa != etapa || p - t.progresso >= 0.01) {
            self.mudar(id, |t| {
                t.etapa = etapa.into();
                t.progresso = p.max(t.progresso);
            });
        }
    }

    pub(super) fn extrair(&self, t: &TarefaMovimento, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let q = &t.pedido;
        let m = modelos::achar(&q.modelo).ok_or_else(|| invalido("modelo de movimento desconhecido"))?;
        let pasta = self.pasta_da_tarefa(&t.id);
        if m.livre() {
            return self.extrair_livre(t, m, pasta, parar);
        }
        let mut comando = self.comando_local();
        let mut nome_da_placa = None;
        if comando.is_empty() {
            let placa = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_lugar(m))?.unwrap_or_default();
            self.andar(&t.id, "abrindo o programa", 0.0);
            comando = vec![self.programa().map_err(interno)?.to_string_lossy().into_owned()];
            // com uma placa só, não há o que escolher
            nome_da_placa = (crate::sistema::placas().len() > 1).then(|| placa.clone());
            self.mudar(&t.id, |t| t.placa = placa);
        }
        let c = Contexto {
            id: &t.id,
            comando,
            placa: nome_da_placa,
            video: video_de(t, &pasta),
            inicio_s: q.inicio_s.into(),
            duracao_s: q.duracao_s.into(),
            ate: Instant::now() + PRAZO,
            parar,
            pasta,
        };
        let peso = |a: &pacote::Arquivo| self.pesos(a).to_string_lossy().into_owned();
        use crate::voz::pacote;
        use modelos::{CORPO_IMAGEM, CORPO_MHR, CORPO_POSE, GEMX, Tipo, VITPOSE, YOLOX};
        let completo = m.tipo == Tipo::Completo;

        // 1. quem é a pessoa, em cada quadro
        let previstos = (c.duracao_s * f64::from(FPS_MODELO)).ceil() as u64;
        let etapa = |frase, args, com_video, quadros, de, ate| Etapa { frase, args, com_video, quadros, de, ate };
        let passado = self.etapa(&c, &etapa("procurando a pessoa", vec!["detectar".into(), peso(&YOLOX), PESSOAS.into()], true, previstos, 0.0, 0.15))?;
        let n = passado.quadros;
        let primeiro = passado.primeiro.filter(|_| n > 1).ok_or_else(|| Falha::nova(ex::CodigoErro::MidiaInvalida, "o trecho não tem quadros que dê para ler"))?;
        let (largura, altura) = (primeiro.largura as f32, primeiro.altura as f32);
        let pessoas = ler_pessoas(&self.ler(&c, PESSOAS)?).filter(|p| p.len() as u64 == n).ok_or_else(cortado)?;
        let ponto = q.pessoa.map(|p| (p.x * largura, p.y * altura));
        let (caixas, vistas) = seguir(&pessoas, ponto, largura, altura).map_err(|e| invalido(e).com_motivo("sem_pessoa"))?;
        let b: Vec<u8> = caixas.iter().flat_map(|c| [c.x1, c.y1, c.x2, c.y2]).flat_map(f32::to_le_bytes).collect();
        std::fs::write(c.pasta.join(CAIXAS), b).map_err(|e| interno(format!("não deu para gravar em {}: {e}", c.pasta.display())))?;
        let capa = capa(primeiro)?;

        // 2. os pontos do corpo
        let fim_dos_pontos = if completo { 0.45 } else { 0.85 };
        self.etapa(&c, &etapa("lendo os pontos do corpo", vec!["pontos".into(), peso(&VITPOSE), CAIXAS.into(), PONTOS.into()], true, n, 0.15, fim_dos_pontos))?;
        let confianca = confianca(&floats(&self.ler(&c, PONTOS)?), &vistas).ok_or_else(cortado)?;

        // 3. a forma do corpo em cada quadro
        if completo {
            let args = vec!["corpo".into(), peso(&CORPO_IMAGEM), peso(&CORPO_POSE), peso(&CORPO_MHR), CAIXAS.into(), CORPO.into()];
            self.etapa(&c, &etapa("lendo a forma do corpo", args, true, n, 0.45, 0.85))?;
        }

        // 4. o movimento
        let args = vec![
            "animar".into(),
            peso(&GEMX),
            PONTOS.into(),
            CAIXAS.into(),
            if completo { CORPO } else { "-" }.into(),
            largura.to_string(),
            altura.to_string(),
            u8::from(q.pes_no_chao).to_string(),
            (q.suavizar * SUAVIZAR_MAX).to_string(),
            BRUTO.into(),
        ];
        self.etapa(&c, &etapa("montando o movimento", args, false, n, 0.85, 0.98))?;
        self.andar(&t.id, "gravando a animação", 0.98);
        let a = esqueleto::Animacao::ler(&self.ler(&c, BRUTO)?).ok_or_else(cortado)?;
        self.gravar_animacao(t, &c.pasta, a, capa, confianca)
    }

    /// O BlazePose, quadro a quadro, no processador.
    fn extrair_livre(&self, t: &TarefaMovimento, m: &ModeloMovimento, pasta: PathBuf, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let (q, ate) = (&t.pedido, Instant::now() + PRAZO);
        crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_lugar(m))?;
        self.mudar(&t.id, |t| t.placa = "processador".into());
        self.andar(&t.id, "abrindo o modelo", 0.0);
        let pesos = self.pesos(&modelos::BLAZEPOSE);
        let b = std::fs::read(&pesos).map_err(|e| interno(format!("{}: {e}", pesos.display())))?;
        let pose = pose::Pose::abrir(&b).map_err(interno)?;
        drop(b);
        let ruim = |e: String| Falha::nova(ex::CodigoErro::MidiaInvalida, e);
        let previstos = (f64::from(q.duracao_s) * f64::from(FPS_MODELO)).ceil().max(1.0) as f32;
        let mut primeiro = None;
        let (mut largura, mut altura) = (0.0, 0.0);
        // onde a pessoa está, e há quantos quadros não é vista
        let mut onde: Option<(pose::Recorte, u32)> = None;
        let mut vistos = Vec::new();
        self.andar(&t.id, "procurando a pessoa", 0.0);
        for quadro in crate::midia::abrir(&video_de(t, &pasta), q.inicio_s.into(), q.duracao_s.into(), FPS_MODELO, LADO).map_err(ruim)? {
            if parar() {
                return Err(cancelada());
            }
            if Instant::now() > ate {
                return Err(demorou());
            }
            let quadro = quadro.map_err(ruim)?;
            if quadro.rgb.len() != quadro.largura as usize * quadro.altura as usize * 3 {
                return Err(ruim("um quadro do vídeo veio incompleto".into()));
            }
            (largura, altura) = (quadro.largura as f32, quadro.altura as f32);
            if onde.is_none() {
                // o ponto vale para o começo do trecho: depois disso ele pode cair sobre outra pessoa
                if q.pessoa.is_some() && vistos.len() >= PROCURAR_NO_PONTO {
                    break;
                }
                onde = pose.escolher(&quadro, q.pessoa.map(|p| [p.x * largura, p.y * altura])).map(|r| (r, 0));
            }
            vistos.push(onde.as_mut().and_then(|(r, sumida)| pose.acompanhar(&quadro, r, sumida)));
            primeiro.get_or_insert(quadro);
            let frase = if onde.is_some() { "lendo os pontos do corpo" } else { "procurando a pessoa" };
            self.andar(&t.id, frase, 0.95 * (vistos.len() as f32 / previstos).min(1.0));
        }
        let primeiro = primeiro.filter(|_| vistos.len() > 1).ok_or_else(|| ruim("o trecho não tem quadros que dê para ler".into()))?;
        self.andar(&t.id, "montando o movimento", 0.95);
        let a = corpo::montar(&vistos, largura, altura, q.pes_no_chao, q.suavizar).ok_or_else(|| {
            let onde = if q.pessoa.is_some() { "não achei ninguém no ponto marcado: clique no meio do corpo da pessoa" } else { "não achei ninguém neste trecho do vídeo" };
            invalido(onde).com_motivo("sem_pessoa")
        })?;
        self.andar(&t.id, "gravando a animação", 0.98);
        self.gravar_animacao(t, &pasta, a, capa(primeiro)?, corpo::confianca(&vistos))
    }

    fn gravar_animacao(&self, t: &TarefaMovimento, pasta: &Path, mut a: esqueleto::Animacao, capa: Vec<u8>, confianca: f32) -> Result<(), Falha> {
        let q = &t.pedido;
        a.preparar(q.fps, q.no_lugar, q.repetir);
        for (nome, b) in ARQUIVOS.into_iter().zip([a.glb(&q.nome, q.repetir), a.bvh().into_bytes(), capa]) {
            std::fs::write(pasta.join(nome), b).map_err(|e| interno(format!("não deu para gravar em {}: {e}", pasta.display())))?;
        }
        self.mudar(&t.id, |t| {
            t.arquivos = ARQUIVOS.map(String::from).to_vec();
            t.quadros = a.quadros.len() as u32;
            t.confianca = confianca;
        });
        Ok(())
    }

    fn ler(&self, c: &Contexto, nome: &str) -> Result<Vec<u8>, Falha> {
        std::fs::read(c.pasta.join(nome)).map_err(|e| interno(format!("o programa de movimento não deixou o resultado: {e}")))
    }

    fn etapa(&self, c: &Contexto, e: &Etapa) -> Result<Passado, Falha> {
        self.andar(c.id, e.frase, e.de);
        let (programa, antes) = c.comando.split_first().ok_or_else(|| interno("sem programa de movimento"))?;
        let (leitura, escrita) = std::io::pipe().map_err(|e| interno(e.to_string()))?;
        let mut cmd = Command::new(programa);
        // na pasta da tarefa: os arquivos dela vão pelo nome
        cmd.current_dir(&c.pasta).args(antes).args(&e.args);
        if let Some(p) = &c.placa {
            cmd.args(["--placa", p]);
        }
        cmd.stdin(if e.com_video { Stdio::piped() } else { Stdio::null() })
            .stdout(escrita.try_clone().map_err(|e| interno(e.to_string()))?)
            .stderr(escrita);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // sem janela
        }
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de movimento não abriu: {e}")))?;
        // solta a ponta de escrita daqui: o fim do cano passa a ser o fim do filho
        drop(cmd);
        let Some(trabalho) = Trabalho::com(&filho) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o programa de movimento ao motor"));
        };
        let entrada = filho.stdin.take();
        let mut a = Aberto { filho, _trabalho: trabalho };
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            for l in BufReader::new(leitura).split(b'\n').map_while(Result::ok) {
                if tx.send(String::from_utf8_lossy(&l).trim().chars().take(300).collect()).is_err() {
                    break;
                }
            }
        });
        let passando = entrada.map(|s| {
            let (v, i, d) = (c.video.clone(), c.inicio_s, c.duracao_s);
            std::thread::spawn(move || passar(&v, i, d, s))
        });
        let mut linhas: VecDeque<String> = VecDeque::new();
        let mut anotar = |l: String| match l.strip_prefix("Q ").and_then(|n| n.trim().parse::<u64>().ok()) {
            Some(feitos) => self.andar(c.id, e.frase, e.de + (e.ate - e.de) * (feitos as f32 / e.quadros.max(1) as f32).min(1.0)),
            None if l.is_empty() => {}
            None => {
                linhas.push_back(l);
                if linhas.len() > 20 {
                    linhas.pop_front();
                }
            }
        };
        let saiu = loop {
            while let Ok(l) = rx.try_recv() {
                anotar(l);
            }
            if (c.parar)() {
                return Err(cancelada());
            }
            if Instant::now() > c.ate {
                return Err(demorou());
            }
            if let Some(s) = a.filho.try_wait().map_err(|e| interno(e.to_string()))? {
                break s;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        // o fim da saída ainda pode estar chegando
        while let Ok(l) = rx.recv_timeout(Duration::from_secs(1)) {
            anotar(l);
        }
        let passado = passando.map_or_else(|| Ok(Passado::default()), |h| h.join().unwrap_or_else(|_| Err("a leitura do vídeo falhou".into())));
        // o vídeo ruim vem antes: é ele que explica a queixa do programa
        let passado = passado.map_err(|e| Falha::nova(ex::CodigoErro::MidiaInvalida, e))?;
        if !saiu.success() {
            return Err(explicar(&linhas));
        }
        if e.com_video && e.quadros != passado.quadros && e.args[0] != "detectar" {
            return Err(interno("o vídeo mudou durante a extração: tente de novo"));
        }
        Ok(passado)
    }
}

/// Os quadros do trecho, para a entrada do programa. Se ele sair antes, para sem reclamar: quem chama vê por quê.
fn passar(video: &Path, inicio_s: f64, duracao_s: f64, mut s: std::process::ChildStdin) -> Result<Passado, String> {
    let mut p = Passado::default();
    for q in crate::midia::abrir(video, inicio_s, duracao_s, FPS_MODELO, LADO)? {
        let q = q?;
        let mandar = |s: &mut std::process::ChildStdin| {
            s.write_all(&q.largura.to_le_bytes())?;
            s.write_all(&q.altura.to_le_bytes())?;
            s.write_all(&q.rgb)
        };
        if mandar(&mut s).is_err() {
            break;
        }
        p.quadros += 1;
        p.primeiro.get_or_insert(q);
    }
    Ok(p)
}

fn cortado() -> Falha {
    interno("o programa de movimento devolveu um resultado cortado")
}

/// Por que o programa parou, na frase dele.
fn explicar(linhas: &VecDeque<String>) -> Falha {
    let tudo = linhas.iter().cloned().collect::<Vec<_>>().join("\n").to_lowercase();
    if ["out of memory", "outofdevicememory", "failed to allocate", "bad_alloc", "bad allocation"].iter().any(|m| tudo.contains(m)) {
        return interno("faltou memória: feche programas que usam a placa e tente de novo").com_motivo("sem_memoria");
    }
    let dele = linhas.iter().rev().find_map(|l| l.strip_prefix("ERRO "));
    let ultima = dele.or_else(|| linhas.back().map(String::as_str)).unwrap_or("sem explicação (o driver da placa de vídeo pode estar desatualizado)");
    interno(format!("o programa de movimento parou sem terminar: {ultima}"))
}

pub(super) fn floats(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// Por quadro: quantas, e de cada uma os quatro cantos e a nota.
pub(super) fn ler_pessoas(mut b: &[u8]) -> Option<Vec<Vec<Caixa>>> {
    let mut quadros = Vec::new();
    while !b.is_empty() {
        let (n, resto) = b.split_first_chunk::<4>()?;
        let (dados, resto) = resto.split_at_checked(usize::try_from(u32::from_le_bytes(*n)).ok()?.checked_mul(20)?)?;
        let v = floats(dados);
        quadros.push(v.as_chunks::<5>().0.iter().map(|c| Caixa { x1: c[0], y1: c[1], x2: c[2], y2: c[3] }).collect());
        b = resto;
    }
    Some(quadros)
}

/// A média da nota dos pontos; onde a pessoa não foi vista, zero.
pub(super) fn confianca(pontos: &[f32], vistas: &[bool]) -> Option<f32> {
    if vistas.is_empty() || pontos.len() != vistas.len() * JUNTAS * 3 {
        return None;
    }
    let soma: f32 = pontos
        .as_chunks::<{ JUNTAS * 3 }>()
        .0
        .iter()
        .zip(vistas)
        .filter(|(_, v)| **v)
        .map(|(q, _)| q.as_chunks::<3>().0.iter().map(|p| p[2].clamp(0.0, 1.0)).sum::<f32>() / JUNTAS as f32)
        .sum();
    Some(soma / vistas.len() as f32)
}
