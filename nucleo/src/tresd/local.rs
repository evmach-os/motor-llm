//! Gerar um modelo 3D neste computador. Dois caminhos, uma tarefa por vez:
//!
//! - **TripoSR**: dentro do motor (`motor::triposr`), na placa ou na CPU;
//! - **TRELLIS.2**: o `trellis-cli` (trellis.cpp, MIT) num processo filho, que o motor abre para uma peça e que devolve toda
//!   a memória ao sair. O filho entra num *job* do Windows: se o motor cair, o sistema o encerra junto.
//!
//! Nada usa a rede aqui; baixar os modelos está em `modelos.rs`.

use super::modelos::ModeloLocal;
use super::*;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};

const PRAZO_LOCAL: Duration = Duration::from_secs(2 * 60 * 60);
/// Sem semente pedida. O TRELLIS.2 escolhe para que lado a peça olha, e isso muda com a semente: com esta, a frente saiu
/// virada para +Z nas peças de teste (com 42, de lado).
const SEMENTE: u32 = 1;
/// Folga sobre o pico medido ao conferir a memória livre.
const FOLGA: u64 = 300 << 20;

/// `dados\3d\local.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ConfigLocal {
    /// onde roda o TripoSR: "cuda" | "cpu" (o TRELLIS.2 é sempre na placa)
    pub dispositivo: String,
    /// no lugar do `trellis-cli`: outro programa que aceite os mesmos argumentos (só pelo arquivo, nunca pela tela)
    pub comando: Vec<String>,
}

impl Default for ConfigLocal {
    fn default() -> Self {
        Self { dispositivo: if crate::sistema::placas().is_empty() { "cpu".into() } else { "cuda".into() }, comando: Vec::new() }
    }
}

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a geração parou e a memória foi solta")
}

impl Tresd {
    pub fn config_local(&self) -> ConfigLocal {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn gravar_dispositivo_local(&self, dispositivo: &str) -> Result<(), String> {
        if !matches!(dispositivo, "cpu" | "cuda") {
            return Err("onde roda o TripoSR: cpu ou cuda".into());
        }
        let c = ConfigLocal { dispositivo: dispositivo.into(), ..self.config_local() };
        std::fs::create_dir_all(&self.pasta)
            .and_then(|()| std::fs::write(self.pasta.join("local.json"), serde_json::to_vec_pretty(&c).unwrap_or_default()))
            .map_err(|e| format!("não deu para gravar local.json: {e}"))
    }

    /// O modelo pedido; sem nome, o melhor que já está baixado e faz o que se pede.
    pub(super) fn modelo_local(&self, q: &Pedido3d) -> Result<&'static ModeloLocal, Falha> {
        if !q.modelo.is_empty() {
            return modelos::achar(&q.modelo).ok_or_else(|| invalido(format!("modelo 3D local desconhecido: \"{}\"", q.modelo)));
        }
        let serve = |m: &ModeloLocal| q.tipo != Tipo::Textura || m.textura;
        Ok(modelos::todos().into_iter().rev().find(|m| serve(m) && self.modelo_baixado(m)).unwrap_or(if q.tipo == Tipo::Textura { &modelos::MODELOS[1] } else { &modelos::MODELOS[0] }))
    }

    pub(super) fn conferir_local(&self, q: &Pedido3d, tem_imagem: bool) -> Result<(), Falha> {
        if q.tipo.derivado() {
            return Ok(());
        }
        let m = self.modelo_local(q)?;
        match q.tipo {
            Tipo::Texto => Err(invalido("os modelos deste computador partem de uma imagem, não de texto")),
            Tipo::Textura if !m.textura => Err(invalido(format!("o {} não texturiza modelos: use o TRELLIS.2", m.nome))),
            Tipo::Textura if !tem_imagem => Err(invalido("neste computador, a texturização precisa de uma imagem de referência")),
            // só foi conferido no 1024
            Tipo::Refino if m.id != modelos::TRELLIS_1024 => Err(invalido("aperfeiçoar usa o TRELLIS.2 1024")),
            // o limite do próprio trellis.cpp
            _ if m.trellis() && q.faces.is_some_and(|f| f < 1000) => Err(invalido("no TRELLIS.2, peça pelo menos 1.000 triângulos")),
            _ => Ok(()),
        }
    }

    pub fn local_pronto(&self, m: &'static ModeloLocal) -> Result<(), String> {
        if self.modelo_baixado(m) || m.trellis() && !self.config_local().comando.is_empty() {
            return Ok(());
        }
        Err(format!("o {} não está baixado: baixe na tela Modelos, aba Modelagem 3D", m.nome))
    }

    /// Há memória agora? Melhor dizer antes do que cair no meio.
    fn conferir_memoria(m: &ModeloLocal, vram_livre: Option<u64>) -> Result<(), Falha> {
        let h = crate::sistema::humano;
        let falta = |o_que: &str, precisa: u64, livre: u64| {
            Falha::nova(
                ex::CodigoErro::ModeloIndisponivel,
                format!("falta {o_que}: o {} usa até {} e há {} livres. Feche programas ou tire o modelo de conversa da memória (tela Modelos) e tente de novo", m.nome, h(precisa), h(livre)),
            )
            .com_motivo("sem_memoria")
        };
        if let Some(livre) = vram_livre
            && livre < m.pico.vram + FOLGA
        {
            return Err(falta("memória na placa de vídeo", m.pico.vram, livre));
        }
        let livre = crate::nivel::memoria().livre;
        if livre > 0 && livre < m.pico.ram {
            return Err(falta("memória RAM", m.pico.ram, livre));
        }
        Ok(())
    }

    pub(super) fn rodar_local(&self, t: &Tarefa3d, parar: &(dyn Fn() -> bool + Sync)) -> Result<(), Falha> {
        let m = if t.pedido.tipo.derivado() { None } else { Some(modelos::achar(&t.pedido.modelo).ok_or_else(|| invalido("modelo 3D local desconhecido"))?) };
        self.mudar(&t.id, |t| {
            t.estado = Estado::Gerando;
            t.progresso = Some(0.0);
            t.etapa = "abrindo o modelo".into();
        });
        let r = match m {
            None if t.pedido.tipo == Tipo::Cabelo => self.rodar_cabelo(t, parar),
            None => self.rodar_otimizar(t, parar),
            Some(m) if m.trellis() => self.rodar_trellis(t, m, parar),
            Some(m) => self.rodar_triposr(t, m, parar),
        };
        if r.is_ok() {
            self.andar(&t.id, "desenhando a prévia", Some(0.98));
            let pasta = self.pasta_da_tarefa(&t.id);
            // sem prévia o modelo continua valendo
            if let Some(p) = std::fs::read(pasta.join("modelo.glb")).ok().and_then(|b| previa::desenhar(&b, 512)) {
                let _ = std::fs::write(pasta.join("previa.png"), p);
            }
        }
        r
    }

    pub(super) fn andar(&self, id: &str, etapa: &str, progresso: Option<f32>) {
        let igual = |t: &Tarefa3d| t.etapa == etapa && progresso.is_none_or(|p| (t.progresso.unwrap_or(0.0) - p).abs() < 0.01);
        if self.tarefa(id).is_some_and(|t| !igual(&t)) {
            self.mudar(id, |t| {
                t.etapa = etapa.into();
                // nunca anda para trás (o 1024 tem dois fluxos na mesma etapa)
                t.progresso = progresso.map(|p| p.max(t.progresso.unwrap_or(0.0))).or(t.progresso);
            });
        }
    }

    fn rodar_otimizar(&self, t: &Tarefa3d, parar: &(dyn Fn() -> bool + Sync)) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let glb = std::fs::read(pasta.join("entrada.glb")).map_err(|e| interno(format!("o modelo da tarefa não abre: {e}")))?;
        let mut andar = |p: f32, etapa: &str| self.andar(&t.id, etapa, Some(p * 0.98));
        let r = malha::otimizar(&glb, t.pedido.uso, t.pedido.semelhanca.unwrap_or(SEMELHANCA), &mut andar, parar)
            .map_err(|e| if parar() { cancelada() } else { Falha::nova(ex::CodigoErro::MidiaInvalida, e) })?;
        std::fs::write(pasta.join("modelo.glb"), &r.glb).map_err(|e| interno(format!("não deu para gravar o modelo: {e}")))?;
        self.mudar(&t.id, |t| {
            t.otimizacao = Some(Otimizacao {
                antes_triangulos: r.antes.triangulos as u64,
                antes_bytes: glb.len() as u64,
                antes_textura: r.antes.textura as u32,
                textura: r.depois.textura as u32,
                imagem: r.nota.imagem,
                contorno: r.nota.contorno,
                desvio: r.nota.desvio,
                alcancou: r.alcancou,
            });
        });
        Ok(())
    }

    fn rodar_triposr(&self, t: &Tarefa3d, m: &ModeloLocal, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let placa = if self.config_local().dispositivo == "cpu" {
            None
        } else {
            let escolher = || {
                let p = crate::nivel::placas().into_iter().max_by_key(|p| p.vram_livre);
                let p = p.ok_or_else(|| interno("não há placa NVIDIA que sirva: escolha a CPU na tela Modelos, aba Modelagem 3D (demora mais)"))?;
                Self::conferir_memoria(m, Some(p.vram_livre)).map(|()| p)
            };
            Some(crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, None), escolher)?)
        };
        if placa.is_none() {
            crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, None), || Self::conferir_memoria(m, None))?;
        }
        let pasta = self.pasta_da_tarefa(&t.id);
        let img = image::open(pasta.join("entrada.png")).map_err(|e| interno(format!("a imagem da tarefa não abre: {e}")))?.to_rgba8();
        let img = motor::triposr::Imagem { larg: img.width() as usize, alt: img.height() as usize, rgba: img.into_raw() };
        let mut andar = |etapa: &str, p: f32| {
            self.andar(&t.id, etapa, Some(p * 0.98));
            !parar()
        };
        let ckpt = self.checkpoint(m);
        let faces = t.pedido.faces.map(|f| f as usize);
        let malha = motor::triposr::gerar(&ckpt, &img, placa.map(|p| p.indice), m.resolucao as usize, faces, &mut andar, None).map_err(|e| {
            let e = e.to_string();
            if e == motor::triposr::CANCELADA { cancelada() } else { interno(e) }
        })?;
        std::fs::write(pasta.join("modelo.glb"), malha.glb("EvMach Motor LLM (TripoSR)")).map_err(|e| interno(format!("não deu para gravar o modelo: {e}")))
    }

    fn rodar_trellis(&self, t: &Tarefa3d, m: &'static ModeloLocal, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let (pasta, q, cfg) = (self.pasta_da_tarefa(&t.id), &t.pedido, self.config_local());
        // o programa e a placa em que ele roda
        let (programa, args, placa) = if let Some((programa, args)) = cfg.comando.split_first() {
            (std::path::PathBuf::from(programa), args.to_vec(), None)
        } else {
            let escolher = || {
                let mut placas = crate::nivel::placas();
                placas.sort_by_key(|p| std::cmp::Reverse(p.vram_total));
                let maior = placas.first().cloned().ok_or_else(|| interno("o TRELLIS.2 precisa de uma placa NVIDIA RTX"))?;
                // a maior; se ela não tem espaço (ou outro programa a reservou), a primeira que tenha
                let serve = |p: &crate::sistema::Placa| Self::conferir_memoria(m, Some(p.vram_livre)).is_ok();
                let p = placas.into_iter().find(serve).unwrap_or(maior);
                Self::conferir_memoria(m, Some(p.vram_livre)).map(|()| p)
            };
            let placa = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, None), escolher)?;
            self.andar(&t.id, "conferindo o programa", None);
            let exe = self.preparar_programa(parar).map_err(|e| if parar() { cancelada() } else { interno(e) })?;
            (exe, Vec::new(), Some(placa.indice))
        };
        let montar = || {
            let mut c = Command::new(&programa);
            c.args(&args);
            if let Some(i) = placa {
                // só a placa escolhida existe para o filho
                c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").env("CUDA_VISIBLE_DEVICES", i.to_string());
            }
            for (k, _) in std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("TRELLIS_")) {
                c.env_remove(k);
            }
            // caminhos relativos à pasta da tarefa: o programa não abre nomes com letras fora da página de código do Windows
            c.current_dir(&pasta).stdin(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.creation_flags(0x0800_0000); // sem janela
            }
            c
        };
        let mut argumentos = argumentos(q, m, &t.arquivos);
        // O fundo sai num passo à parte: recortando e gerando na mesma chamada, o programa às vezes faz do fundo um bloco atrás
        // da peça, com o mesmo recorte que, entregue já transparente, dá a peça certa.
        let mut recortes = Vec::new();
        for nome in std::iter::once("entrada.png".to_string()).chain(VISTAS.iter().map(|(v, _)| format!("entrada-{v}.png"))) {
            if !argumentos.iter().any(|a| de_foto(a, &nome)) || !opaca(&pasta.join(&nome)) {
                continue;
            }
            self.andar(&t.id, "removendo o fundo", None);
            let Some(novo) = recortar_foto(montar(), &pasta, &nome, m, parar)? else { continue };
            for a in argumentos.iter_mut().filter(|a| de_foto(a, &nome)) {
                *a = a.replacen(&nome, &novo, 1);
            }
            recortes.push(novo);
        }
        let mut cmd = montar();
        cmd.args(argumentos);
        // a saída de erro vai para um arquivo: num pipe que ninguém lê, o processo travaria
        let log = std::fs::File::create(pasta.join("executor.log")).map_err(|e| interno(format!("não deu para criar o log: {e}")))?;
        let mut copia = log.try_clone().map_err(|e| interno(e.to_string()))?;
        cmd.stdout(Stdio::piped()).stderr(log);
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o trellis.cpp não abriu: {e}")))?;
        // segurado até o fim da função: ao soltar, o sistema encerra o que sobrar
        let _trabalho = crate::trabalho::Trabalho::com(&filho);
        if _trabalho.is_none() {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o processo ao motor"));
        }
        let Some(saida) = filho.stdout.take() else { return Err(interno("o trellis.cpp não tem saída")) };
        let (tx, rx) = mpsc::channel();
        let leitor = std::thread::Builder::new().name("3d trellis".into()).spawn(move || {
            use std::io::Write;
            // em bytes: uma linha fora do UTF-8 não pode encerrar a leitura
            for l in BufReader::new(saida).split(b'\n').map_while(Result::ok) {
                let _ = copia.write_all(&[&l[..], b"\n"].concat());
                if tx.send(String::from_utf8_lossy(&l).into_owned()).is_err() {
                    break;
                }
            }
        });
        if leitor.is_err() {
            return Err(interno("não deu para acompanhar o trellis.cpp"));
        }
        let (ate, mut andamento) = (Instant::now() + PRAZO_LOCAL, Andamento::default());
        let r = loop {
            if parar() {
                break Err(cancelada());
            }
            if Instant::now() > ate {
                break Err(interno("a geração passou de 2 horas e foi encerrada").com_motivo("tempo_esgotado"));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => {
                    if let Some((etapa, p)) = andamento.linha(&l) {
                        self.andar(&t.id, etapa, Some(p));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Ok(()),
            }
        };
        if r.is_err() {
            let _ = filho.kill();
        }
        let fim = filho.wait();
        for f in recortes {
            let _ = std::fs::remove_file(pasta.join(f));
        }
        r?;
        if fim.as_ref().is_ok_and(|s| s.success()) && pasta.join("modelo.glb").exists() {
            for sobra in ["modelo.ply", "modelo_base.png", "modelo_mr.png"] {
                let _ = std::fs::remove_file(pasta.join(sobra));
            }
            return Ok(());
        }
        let log = std::fs::read(pasta.join("executor.log")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        Err(interno(explicar(&log, fim.ok().and_then(|s| s.code()))))
    }
}

fn argumentos(q: &Pedido3d, m: &ModeloLocal, arquivos: &[String]) -> Vec<String> {
    let mut a: Vec<String> = ["--image", "entrada.png", "--output", "modelo.glb", "--gpu", "0", "--require-gpu", "--webp", "off", "--res"].map(String::from).to_vec();
    a.push(m.resolucao.to_string());
    a.extend(["--models".into(), format!("../../modelos/{}", m.id), "--seed".into(), q.semente.unwrap_or(SEMENTE).to_string()]);
    // a `--image` é a vista 0, a frente
    for (nome, graus) in VISTAS {
        let foto = format!("entrada-{nome}.png");
        if arquivos.contains(&foto) {
            a.extend(["--view".into(), format!("{foto}:{graus}")]);
        }
    }
    if q.tipo == Tipo::Textura {
        a.extend(["--texture-mesh".into(), "entrada.glb".into()]);
    } else {
        if q.tipo == Tipo::Refino {
            a.extend(["--refine-mesh".into(), "entrada.glb".into()]);
        }
        if !q.textura {
            a.push("--no-texture".into());
        }
    }
    // vale também ao texturizar: o trellis-cli refaz a malha enviada
    if let Some(f) = q.faces {
        a.extend(["--faces".into(), f.to_string()]);
    }
    a
}

/// O argumento é esta foto, sozinha (`--image`) ou com o ângulo (`--view foto:90`)?
fn de_foto(arg: &str, nome: &str) -> bool {
    arg.strip_prefix(nome).is_some_and(|resto| resto.is_empty() || resto.starts_with(':'))
}

/// A imagem não tem nada transparente: o fundo ainda está nela.
pub(super) fn opaca(foto: &std::path::Path) -> bool {
    image::open(foto).is_ok_and(|i| i.to_rgba8().pixels().all(|p| p[3] == 255))
}

/// Tira o fundo de uma foto da tarefa com o BiRefNet. Devolve o nome do PNG transparente; `None` se não deu, e aí a geração segue
/// com a foto original, que o próprio programa recorta.
fn recortar_foto(mut cmd: Command, pasta: &std::path::Path, nome: &str, m: &ModeloLocal, parar: &dyn Fn() -> bool) -> Result<Option<String>, Falha> {
    let base = format!("recorte-{}", nome.trim_end_matches(".png"));
    let (log, novo) = (pasta.join("recorte.log"), format!("{base}_cutout.png"));
    let Ok(saida) = std::fs::File::create(&log) else { return Ok(None) };
    let Ok(erro) = saida.try_clone() else { return Ok(None) };
    cmd.args(["--image", nome, "--output", &format!("{base}.glb"), "--gpu", "0", "--models", &format!("../../modelos/{}", m.id), "--bg-only", "--birefnet"]);
    let Ok(mut filho) = cmd.stdout(saida).stderr(erro).spawn() else { return Ok(None) };
    let trabalho = crate::trabalho::Trabalho::com(&filho);
    let ate = Instant::now() + Duration::from_secs(300);
    let certo = loop {
        if trabalho.is_none() || parar() || Instant::now() > ate {
            let _ = filho.kill();
            let _ = filho.wait();
            break false;
        }
        match filho.try_wait() {
            Ok(Some(s)) => break s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break false,
        }
    };
    let serve = certo && image::open(pasta.join(&novo)).is_ok_and(|i| i.to_rgba8().pixels().any(|p| p[3] >= 8));
    if serve {
        let _ = std::fs::remove_file(&log);
        return Ok(Some(novo));
    }
    let _ = std::fs::remove_file(pasta.join(&novo));
    if parar() { Err(cancelada()) } else { Ok(None) }
}

/// Da saída do `trellis-cli` para a etapa e o progresso. Cada etapa tem uma fatia pelo tempo que costuma levar.
#[derive(Default)]
pub(super) struct Andamento {
    base: f32,
    fatia: f32,
    etapa: &'static str,
}

impl Andamento {
    pub(super) fn linha(&mut self, l: &str) -> Option<(&'static str, f32)> {
        const ETAPAS: &[(&str, &str, f32, f32)] = &[
            ("[1/6]", "preparando a imagem", 0.0, 0.04),
            ("[2/6]", "olhando a imagem", 0.04, 0.02),
            ("[3/6] voxelize", "lendo a forma pronta", 0.06, 0.08),
            ("[3/6]", "esboçando a forma", 0.06, 0.08),
            ("[4/7]", "gerando a forma", 0.14, 0.26),
            ("[5/7]", "montando a malha", 0.40, 0.08),
            ("[6/7]", "gerando a textura", 0.48, 0.07),
            ("[7/7]", "limpando a malha", 0.55, 0.1),
            ("[tex 1/4]", "lendo o modelo", 0.0, 0.1),
            ("[tex 2/4]", "analisando a forma", 0.1, 0.1),
            ("[tex 3/4]", "gerando a textura", 0.2, 0.4),
            ("[tex 4/4]", "acabamento", 0.6, 0.1),
            ("remesh_dc:", "refazendo a superfície", 0.7, 0.05),
            ("QEM simplify:", "reduzindo os triângulos", 0.8, 0.05),
            ("uv_bake:", "aplicando a textura", 0.88, 0.1),
        ];
        // o andamento dos passos reescreve a linha com \r: vale o último
        let l = l.rsplit('\r').find(|p| !p.trim().is_empty())?.trim();
        if let Some(e) = ETAPAS.iter().find(|e| l.starts_with(e.0)) {
            (self.etapa, self.base, self.fatia) = (e.1, e.2, e.3);
            return Some((self.etapa, self.base));
        }
        // "[flow] [####......]  4/12    6.3s  ~13s left"
        let passo = l.strip_prefix("[flow]")?.rsplit(']').next()?.split_whitespace().next()?;
        let (n, de) = passo.split_once('/')?;
        let (n, de): (f32, f32) = (n.parse().ok()?, de.parse().ok()?);
        (de > 0.0 && !self.etapa.is_empty()).then(|| (self.etapa, self.base + self.fatia * (n / de).min(1.0)))
    }
}

/// Por que parou, em uma frase, a partir do log.
fn explicar(log: &str, codigo: Option<i32>) -> String {
    let baixo = log.to_lowercase();
    if ["out of memory", "failed to allocate", "bad_alloc", "alloc failed", "not enough memory"].iter().any(|m| baixo.contains(m)) {
        return "faltou memória no meio da geração: feche programas que usam a placa, ou use um modelo mais leve".into();
    }
    if baixo.contains("no voxels produced") {
        return "o modelo não encontrou um objeto na imagem".into();
    }
    let ultima = log.lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let ultima: String = ultima.chars().take(300).collect();
    format!("o trellis.cpp parou sem terminar (código {}): {ultima}", codigo.map_or("?".into(), |c| format!("{c:#x}")))
}
