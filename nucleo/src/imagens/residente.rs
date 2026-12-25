//! O modelo de imagem ou de vídeo que a pessoa deixou carregado (tela Modelos): o `sd-server`, do mesmo pacote do `sd-cli`,
//! aberto só em 127.0.0.1. Um por vez, dividido pelas duas abas. Sai pelo botão, depois de um tempo parado, quando outro
//! modelo ou um jogo precisa da memória, e com o motor (o *job* do Windows).
//!
//! Sem um carregado, nada muda: cada pedido abre o `sd-cli` (`gerar.rs`). Se o carregado falhar, ele sai e o pedido
//! recomeça por lá.

use super::gerar::{explicar, sem_janela};
use super::*;
use crate::trabalho::Trabalho;
use crate::ajustes::{AjusteModelo, Fica, chave};
use base64::Engine;
use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command, Stdio};

/// Parado por isto, sai da memória.
pub const PARADO: Duration = Duration::from_secs(600);
/// Ler um modelo grande de um disco lento.
const ABRIR: Duration = Duration::from_secs(10 * 60);
/// Um pedido cancelado acaba no passo seguinte; depois disto, o programa é encerrado.
const CANCELAR: Duration = Duration::from_secs(20);
/// Os quadros de um vídeo, em base64.
const MAX_RESPOSTA: u64 = 1 << 30;
/// O trabalho em volta dos pesos: com menos que isto sobrando na placa, eles ficam na RAM.
pub(crate) const FOLGA_IMAGEM: u64 = 4 << 30;
pub(crate) const FOLGA_VIDEO: u64 = 8 << 30;

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

/// O que a tela mostra.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Visto {
    /// "imagem", "video", ou vazio: nada carregado
    pub funcao: String,
    pub id: String,
    /// ainda lendo o modelo
    pub abrindo: bool,
    pub etapa: String,
    /// os pesos estão na placa (senão, na RAM, e vão para ela conforme são usados)
    pub na_placa: bool,
}

/// Um modelo a carregar.
pub(crate) struct Carga<'a> {
    pub funcao: &'static str,
    pub id: &'a str,
    pub na_placa: bool,
    /// lê o modelo por este roteiro, em vez de ao abrir
    pub aquecer: Option<String>,
}

pub(crate) struct Aberto {
    filho: Child,
    _trabalho: Trabalho,
    porta: u16,
    /// o fim da saída, para explicar uma queda
    saida: Arc<Mutex<VecDeque<u8>>>,
    funcao: &'static str,
    id: String,
    usado: Instant,
}

impl Drop for Aberto {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

/// Onde o pedido está: a etapa do programa e, na amostragem, os passos.
pub(crate) struct Andado<'a> {
    pub etapa: &'a str,
    /// qual das amostragens (uma por imagem do lote)
    pub vez: u32,
    pub passo: Option<(u32, u32)>,
}

fn agente() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).proxy(None).timeout_global(Some(Duration::from_secs(120))).build().into()
}

impl Aberto {
    fn caiu(&mut self) -> bool {
        self.filho.try_wait().ok().flatten().is_some()
    }

    fn explicar(&self) -> Falha {
        // o fim da saída ainda pode estar chegando
        std::thread::sleep(Duration::from_millis(100));
        let b: Vec<u8> = self.saida.lock().unwrap().iter().copied().collect();
        let motivo = explicar(&String::from_utf8_lossy(&b), None);
        if motivo.starts_with("faltou memória") { interno(motivo).com_motivo("sem_memoria") } else { interno(motivo) }
    }

    /// `corpo` vazio = GET.
    fn chamar(&self, caminho: &str, corpo: Option<&Value>) -> Result<Value, Falha> {
        let url = format!("http://127.0.0.1:{}{caminho}", self.porta);
        let r = match corpo {
            Some(c) => agente().post(url).header("Content-Type", "application/json").send(c.to_string()),
            None => agente().get(url).call(),
        };
        let mut r = r.map_err(|e| interno(format!("o modelo carregado não respondeu: {e}")))?;
        let codigo = r.status().as_u16();
        let mut b = Vec::new();
        r.body_mut().as_reader().take(MAX_RESPOSTA).read_to_end(&mut b).map_err(|e| interno(format!("o modelo carregado cortou a resposta: {e}")))?;
        if !(200..300).contains(&codigo) {
            // a mensagem pode repetir o pedido: só o número sai daqui
            return Err(interno(format!("o modelo carregado recusou o pedido (código {codigo})")));
        }
        serde_json::from_slice(&b).map_err(|_| interno("o modelo carregado respondeu algo que não é JSON"))
    }

    /// Um pedido, até o fim. Devolve o `result` dele. Cancelar para a geração e deixa o modelo carregado.
    pub fn pedir(&mut self, caminho: &str, corpo: &Value, parar: &dyn Fn() -> bool, ver: &mut dyn FnMut(Andado)) -> Result<Value, Falha> {
        let id = self.chamar(caminho, Some(corpo))?["id"].as_str().unwrap_or_default().to_string();
        let tarefa = format!("/sdcpp/v1/jobs/{id}");
        let mut desistir: Option<Instant> = None;
        loop {
            let mut v = self.chamar(&tarefa, None).map_err(|f| if self.caiu() { self.explicar() } else { f })?;
            let p = &v["progress"];
            let n = |c: &str| p[c].as_u64().map(|x| x as u32);
            let passo = (p["unit"] == "steps").then(|| n("completed").zip(n("total"))).flatten();
            ver(Andado { etapa: p["stage"].as_str().unwrap_or_default(), vez: n("pass").unwrap_or(0), passo });
            match v["status"].as_str().unwrap_or_default() {
                "completed" if desistir.is_none() => return Ok(v["result"].take()),
                "queued" | "generating" => {}
                "failed" if desistir.is_none() => return Err(self.explicar()),
                _ => return Err(cancelada()),
            }
            match desistir {
                None if parar() => {
                    let _ = self.chamar(&format!("{tarefa}/cancel"), Some(&json!({})));
                    desistir = Some(Instant::now() + CANCELAR);
                }
                Some(ate) if Instant::now() > ate => {
                    let _ = self.filho.kill();
                    let _ = self.filho.wait();
                    return Err(cancelada());
                }
                _ => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }
}

fn cancelada() -> Falha {
    Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a geração parou")
}

pub(crate) fn em_base64(b: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(b)
}

pub(crate) fn de_base64(v: &Value) -> Result<Vec<u8>, Falha> {
    let t = v.as_str().ok_or_else(|| interno("o modelo carregado não devolveu nada"))?;
    base64::engine::general_purpose::STANDARD.decode(t).map_err(|_| interno("o modelo carregado devolveu um arquivo cortado"))
}

pub struct Residente {
    aberto: Mutex<Option<Aberto>>,
    /// à parte: a tela lê sem esperar uma geração
    visto: Mutex<Visto>,
    ajustes: Mutex<BTreeMap<String, AjusteModelo>>,
    parado: Duration,
}

impl Residente {
    pub(super) fn novo(parado: Duration) -> Arc<Self> {
        let eu = Arc::new(Self { aberto: Mutex::default(), visto: Mutex::default(), ajustes: Mutex::default(), parado });
        crate::nivel::registrar_parado(&eu);
        eu
    }

    pub fn visto(&self) -> Visto {
        self.visto.lock().unwrap().clone()
    }

    pub(crate) fn ajustar(&self, todos: BTreeMap<String, AjusteModelo>) {
        *self.ajustes.lock().unwrap() = todos;
    }

    fn ajuste(&self, funcao: &str, id: &str) -> AjusteModelo {
        self.ajustes.lock().unwrap().get(&chave(funcao, id)).copied().unwrap_or_default()
    }

    pub fn tem(&self, funcao: &str, id: &str) -> bool {
        let v = self.visto.lock().unwrap();
        !v.abrindo && v.funcao == funcao && v.id == id
    }

    pub(super) fn etapa(&self, funcao: &str, id: &str, etapa: &str) {
        let mut v = self.visto.lock().unwrap();
        (v.funcao, v.id, v.abrindo, v.etapa) = (funcao.into(), id.into(), true, etapa.into());
    }

    fn fechar(&self, a: &mut Option<Aberto>) {
        *a = None;
        *self.visto.lock().unwrap() = Visto::default();
    }

    /// Fecha e devolve a memória; `false` = está gerando.
    pub fn soltar_se_parado(&self) -> bool {
        let Ok(mut a) = self.aberto.try_lock() else { return false };
        self.fechar(&mut a);
        true
    }

    /// Abre o programa com o modelo e só volta com ele lido. `cmd`: o programa e as opções, menos a porta.
    pub(crate) fn abrir(self: &Arc<Self>, mut cmd: Command, c: Carga, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let mut vaga = self.aberto.lock().unwrap();
        *vaga = None;
        self.etapa(c.funcao, c.id, "lendo o modelo");
        let r = Self::subir(&mut cmd, &c, parar);
        match r {
            Ok(a) => {
                *vaga = Some(a);
                *self.visto.lock().unwrap() = Visto { funcao: c.funcao.into(), id: c.id.into(), na_placa: c.na_placa, ..Visto::default() };
                drop(vaga);
                self.vigiar();
                Ok(())
            }
            Err(f) => {
                self.fechar(&mut vaga);
                Err(f)
            }
        }
    }

    fn subir(cmd: &mut Command, c: &Carga, parar: &dyn Fn() -> bool) -> Result<Aberto, Falha> {
        let porta = std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|l| l.local_addr()).map_err(|e| interno(format!("sem porta livre: {e}")))?.port();
        let (mut leitura, escrita) = std::io::pipe().map_err(|e| interno(e.to_string()))?;
        cmd.args(["--listen-ip", "127.0.0.1", "--listen-port", &porta.to_string()]);
        cmd.stdin(Stdio::null()).stdout(escrita.try_clone().map_err(|e| interno(e.to_string()))?).stderr(escrita);
        sem_janela(cmd);
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de imagens não abriu: {e}")))?;
        // solta as pontas de escrita daqui: o fim do cano passa a ser o fim do filho
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        let Some(trabalho) = Trabalho::com(&filho) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o processo ao motor"));
        };
        let saida = Arc::new(Mutex::new(VecDeque::new()));
        std::thread::spawn({
            let saida = saida.clone();
            move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = leitura.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut s = saida.lock().unwrap();
                    s.extend(&buf[..n]);
                    let sobra = s.len().saturating_sub(16 << 10);
                    s.drain(..sobra);
                }
            }
        });
        let mut a = Aberto { filho, _trabalho: trabalho, porta, saida, funcao: c.funcao, id: c.id.into(), usado: Instant::now() };
        let ate = Instant::now() + ABRIR;
        // com `--eager-load`, a porta só abre depois de o modelo ser lido
        while a.chamar("/sdcpp/v1/capabilities", None).is_err() {
            if parar() {
                return Err(cancelada());
            }
            if a.caiu() {
                return Err(a.explicar());
            }
            if Instant::now() > ate {
                return Err(interno("o modelo demorou demais para carregar").com_motivo("tempo_esgotado"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if let Some(r) = &c.aquecer {
            a.pedir("/sdcpp/v1/dgl/jobs", &json!({ "source": r }), parar, &mut |_| {})?;
        }
        a.usado = Instant::now();
        Ok(a)
    }

    /// Faz um pedido no modelo carregado. `None` = use o `sd-cli`: não é este o carregado (e ele sai, para não dividirem a
    /// placa), ou ele falhou.
    pub(crate) fn usar<T>(&self, funcao: &str, id: &str, f: impl FnOnce(&mut Aberto) -> Result<T, Falha>) -> Option<Result<T, Falha>> {
        let mut vaga = self.aberto.try_lock().ok()?;
        let a = vaga.as_mut()?;
        if a.funcao != funcao || a.id != id || a.caiu() {
            self.fechar(&mut vaga);
            return None;
        }
        let r = f(a);
        a.usado = Instant::now();
        let cancelada = r.as_ref().is_err_and(|f| f.codigo == ex::CodigoErro::Cancelado);
        let falhou = r.is_err() && !cancelada;
        // um jogo espera a memória: com o pedido entregue, ele sai
        if falhou || a.caiu() || crate::nivel::reserva_esperando() {
            self.fechar(&mut vaga);
        }
        (!falhou).then_some(r)
    }

    /// Uma vigia por abertura.
    fn vigiar(self: &Arc<Self>) {
        let (eu, parado) = (Arc::downgrade(self), self.parado);
        let pid = self.aberto.lock().unwrap().as_ref().map(|a| a.filho.id());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep((parado / 10).min(Duration::from_secs(5)));
                let Some(eu) = eu.upgrade() else { return };
                let Ok(mut vaga) = eu.aberto.try_lock() else { continue };
                let Some(a) = vaga.as_mut().filter(|a| Some(a.filho.id()) == pid) else { return };
                let venceu = a.usado.elapsed() >= parado && !eu.ajuste(a.funcao, &a.id).pre_carregar;
                if venceu || a.caiu() {
                    eu.fechar(&mut vaga);
                    return;
                }
            }
        });
    }
}

impl crate::nivel::Parado for Residente {
    fn soltar(&self) -> bool {
        self.visto() != Visto::default() && self.soltar_se_parado()
    }
}

/// A vaga da placa enquanto o modelo é lido: nenhuma geração começa no meio.
struct Vaga<'a>(&'a AtomicBool);

impl Drop for Vaga<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// O modelo de um pedido de carga, igual para imagem e vídeo.
pub(crate) struct Pesos<'a> {
    pub funcao: &'static str,
    pub id: &'a str,
    pub nome: &'a str,
    /// opção, arquivo e tamanho
    pub pecas: Vec<(&'static str, &'static str, u64)>,
    pub extras: &'a [&'a str],
    pub folga: u64,
    /// os que rodam por roteiro (editar vídeo): lidos por ele, e sempre na RAM, como ele pede
    pub aquecer: Option<String>,
    /// o que mais ele pode ler e gravar, a partir da pasta do programa
    pub pasta: Option<&'a str>,
}

/// Da pasta em que o programa roda (`dados\imagens\residente`) para os modelos.
pub(crate) const MODELOS: &str = "../modelos/";

/// Vai para a placa? O erro é quanto falta caber, quando a pessoa escolheu a placa.
pub(crate) fn lugar(fica: Fica, pesos: u64, folga: u64, limite: u64) -> Result<bool, u64> {
    let precisa = |folga: u64| pesos + pesos / 10 + folga;
    match fica {
        Fica::Auto => Ok(precisa(folga) <= limite),
        Fica::Ram => Ok(false),
        // quem escolhe a placa aceita menos folga, mas não uma geração que vai falhar
        Fica::Vram if precisa(folga / 2) <= limite => Ok(true),
        Fica::Vram => Err(precisa(folga / 2)),
    }
}

impl Imagens {
    pub fn residente(&self) -> &Arc<Residente> {
        &self.residente
    }

    /// Este fica carregado? O LTX da aba Imagem é o de vídeo gerando um quadro só, por outro caminho do programa.
    pub fn da_para_carregar(m: &ModeloImagem) -> bool {
        !m.extras.contains(&"vid_gen")
    }

    /// Lê o modelo e o deixa na memória.
    pub fn carregar(&self, id: &str, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let m = modelos::achar(id).ok_or_else(|| invalido("modelo de imagem desconhecido"))?;
        if !Self::da_para_carregar(m) {
            return Err(invalido(format!("o {} não fica na memória: ele carrega a cada pedido", m.nome)));
        }
        if !self.comando_de_teste() && !self.modelo_baixado(m) {
            return Err(invalido(format!("o {} não foi baixado", m.nome)));
        }
        let p = Pesos {
            funcao: "imagem",
            id: m.id,
            nome: m.nome,
            pecas: m.pecas().iter().map(|p| (p.opcao, p.arquivo.nome, p.arquivo.bytes)).collect(),
            extras: m.extras,
            folga: FOLGA_IMAGEM,
            aquecer: None,
            pasta: None,
        };
        self.carregar_pesos(p, || Self::escolher_placa(m), parar)
    }

    pub(crate) fn carregar_pesos(&self, p: Pesos, escolher: impl Fn() -> Result<(crate::sistema::Placa, u64), Falha>, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        if self.residente.tem(p.funcao, p.id) {
            return Ok(());
        }
        if self.ocupado.swap(true, Ordering::SeqCst) {
            return Err(invalido("há uma imagem sendo gerada ou outro modelo carregando: espere terminar"));
        }
        let _vaga = Vaga(&self.ocupado);
        if !self.residente.soltar_se_parado() {
            return Err(invalido("o modelo carregado está gerando: espere terminar ou cancele"));
        }
        self.residente.etapa(p.funcao, p.id, "preparando");
        let r = self.preparar_carga(&p, escolher, parar).and_then(|(cmd, na_placa)| self.residente.abrir(cmd, Carga { funcao: p.funcao, id: p.id, na_placa, aquecer: p.aquecer.clone() }, parar));
        if let Err(f) = &r {
            self.residente.soltar_se_parado();
            self.registro.publicar(json!({ "tipo": "imagens", "acao": "carregar", "modelo": p.id, "erro": f.mensagem }));
        }
        r.map_err(|f| Falha { mensagem: format!("o {} não carregou: {}", p.nome, f.mensagem), ..f })
    }

    fn preparar_carga(&self, p: &Pesos, escolher: impl Fn() -> Result<(crate::sistema::Placa, u64), Falha>, parar: &dyn Fn() -> bool) -> Result<(Command, bool), Falha> {
        let casa = self.pasta.join("residente");
        std::fs::create_dir_all(&casa).map_err(|e| interno(format!("não deu para criar {}: {e}", casa.display())))?;
        let comando = self.config_local().comando;
        let (mut c, na_placa) = if let Some((programa, args)) = comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            (c, false)
        } else {
            let (placa, livre) = crate::nivel::esperar_memoria(parar, &|e| self.residente.etapa(p.funcao, p.id, e), escolher)?;
            let exe = self.conferir_programa().map_err(interno)?;
            let servidor = self.garantir_servidor(&|e| self.residente.etapa(p.funcao, p.id, e), parar).map_err(interno)?;
            let limite = super::gerar::limite(livre);
            let pesos: u64 = p.pecas.iter().map(|x| x.2).sum();
            let fica = if p.aquecer.is_some() { Fica::Ram } else { self.residente.ajuste(p.funcao, p.id).fica };
            let na_placa = lugar(fica, pesos, p.folga, limite).map_err(|precisa| {
                let h = crate::sistema::humano;
                interno(format!("não cabe na placa agora: precisa de {} e dá para usar {}. Escolha RAM ou automático em “onde fica”, ou feche programas", h(precisa), h(limite))).com_motivo("sem_memoria")
            })?;
            let mut c = Command::new(servidor);
            c.args(["--backend", &super::gerar::placa_do_programa(&exe, &placa)?, "--max-vram", &format!("{:.2}", limite as f64 / (1u64 << 30) as f64)]);
            if !na_placa {
                c.arg("--offload-to-cpu");
            }
            (c, na_placa)
        };
        c.current_dir(&casa).args(p.extras);
        if p.aquecer.is_none() {
            for (opcao, nome, _) in &p.pecas {
                c.args([*opcao, &crate::cadastro::argumento(MODELOS, nome)]);
            }
            c.arg("--eager-load");
        }
        c.args(["--attn-type", "off,diffusion=flash", "--disable-image-metadata", "--no-media-view", "--completed-ttl-seconds", "30", "--model-dir", MODELOS]);
        // um apontado mora na pasta da pessoa
        for (_, nome, _) in p.pecas.iter().filter(|x| Path::new(x.1).is_absolute()) {
            if let Some(d) = Path::new(&crate::cadastro::argumento("", nome)).parent() {
                c.arg("--model-dir").arg(d);
            }
        }
        c.args(["--output-dir", p.pasta.unwrap_or(".")]);
        if let Some(d) = p.pasta {
            c.args(["--model-dir", d]);
        }
        Ok((c, na_placa))
    }

    /// As imagens do pedido, feitas no modelo carregado, nos mesmos arquivos que o `sd-cli` deixaria. `false` = use o `sd-cli`.
    pub(super) fn gerar_no_residente(&self, t: &TarefaImagem, m: &ModeloImagem, parar: &dyn Fn() -> bool) -> Result<bool, Falha> {
        let (q, pasta) = (&t.pedido, self.pasta_da_tarefa(&t.id));
        let feito = self.residente.usar("imagem", m.id, |a| {
            let corpo = corpo(q, m, &t.entradas.iter().map(|e| std::fs::read(pasta.join(e))).collect::<Result<Vec<_>, _>>().map_err(|e| interno(format!("não deu para ler a imagem de entrada: {e}")))?);
            let mut r = a.pedir("/sdcpp/v1/img_gen", &corpo, parar, &mut |x| {
                let (etapa, p) = andamento(q.quantidade, &x);
                self.andar(&t.id, &etapa, p);
            })?;
            let imagens = r["images"].as_array_mut().map(std::mem::take).unwrap_or_default();
            if imagens.len() < q.quantidade as usize {
                return Err(interno("o modelo carregado não devolveu todas as imagens"));
            }
            for (i, v) in imagens.iter().enumerate().take(q.quantidade as usize) {
                let p = pasta.join(format!("saida_{i:03}.png"));
                std::fs::write(&p, de_base64(&v["b64_json"])?).map_err(|e| interno(format!("não deu para gravar em {}: {e}", pasta.display())))?;
            }
            Ok(())
        });
        feito.map_or(Ok(false), |r| r.map(|()| true))
    }
}

/// O mesmo que `argumentos` diz ao `sd-cli`; os `extras` do modelo já foram ditos ao abrir.
pub(super) fn corpo(q: &PedidoImagem, m: &ModeloImagem, entradas: &[Vec<u8>]) -> Value {
    let mut v = json!({
        "prompt": q.positivo, "width": q.largura, "height": q.altura, "seed": q.semente.unwrap_or(1), "batch_count": q.quantidade,
        "embed_image_metadata": false, "output_format": "png",
        "sample_params": { "sample_steps": q.passos, "guidance": { "txt_cfg": q.guia } },
    });
    if m.negativo && !q.negativo.trim().is_empty() {
        v["negative_prompt"] = json!(q.negativo);
    }
    match q.modo {
        Modo::Texto | Modo::Recorte => {}
        Modo::Imagem => {
            v["init_image"] = json!(entradas.first().map(|b| em_base64(b)));
            v["strength"] = json!(q.forca);
        }
        Modo::Referencia => v["ref_images"] = entradas.iter().map(|b| json!(em_base64(b))).collect(),
    }
    v
}

fn andamento(quantidade: u32, x: &Andado) -> (String, f32) {
    let n = quantidade.max(1);
    let vez = x.vez.clamp(1, n);
    let qual = if n > 1 { format!(" {vez} de {n}") } else { String::new() };
    let feito = |parte: f32| 0.05 + 0.93 / n as f32 * ((vez - 1) as f32 + parte);
    match x.etapa {
        "sampling" => match x.passo {
            Some((p, de)) if de > 0 => (format!("gerando a imagem{qual} · passo {p} de {de}"), feito(0.9 * (p as f32 / de as f32).min(1.0))),
            _ => (format!("gerando a imagem{qual}"), feito(0.0)),
        },
        // todas as amostragens vêm antes; os quadros são montados no fim
        "vae_decode" | "encoding" if x.vez > 0 => (format!("montando a imagem{qual}"), feito(0.92)),
        _ => ("lendo o pedido".into(), 0.02),
    }
}
