//! Roda o `sd-cli` (stable-diffusion.cpp, MIT) num processo filho para UMA tarefa: ele devolve toda a memória ao sair,
//! cancelar é encerrá-lo, e ele entra num *job* do Windows — se o motor cair, o sistema o encerra junto.
//!
//! Os textos vão por arquivo na pasta da tarefa (na linha de comando, qualquer programa do computador os leria), e o
//! programa não usa a rede.

use super::*;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};

/// Com a placa reservada por outro programa e menos livre que isto, o recorte de fundo roda na CPU. Estimado: 0,9 GB de pesos e o
/// trabalho da rede.
pub(crate) const PLACA_DO_RECORTE: u64 = 5 << 29;
const PRAZO: Duration = Duration::from_secs(2 * 60 * 60);

/// `dados\imagens\local.json`: no lugar do `sd-cli`, outro programa com os mesmos argumentos (só pelo arquivo, para os testes).
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ConfigLocal {
    pub comando: Vec<String>,
}

/// O limite que o programa recebe, com `livre` bytes na placa. Ele usa até uns 1 GB além do que se pede (medido no Qwen-Image
/// Edit 2511) e, com a placa cheia, o Windows passa a trocar memória com a RAM.
pub(crate) fn limite(livre: u64) -> u64 {
    livre.saturating_sub(2 << 30).max(livre / 2)
}

fn interno(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::Interno, m.into())
}

impl Imagens {
    pub(super) fn config_local(&self) -> ConfigLocal {
        std::fs::read(self.pasta.join("local.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub(crate) fn comando_de_teste(&self) -> bool {
        !self.config_local().comando.is_empty()
    }

    pub(super) fn gerar(&self, t: &TarefaImagem, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        if t.pedido.modo == Modo::Recorte {
            return self.recortar(t, parar);
        }
        let m = modelos::achar(&t.pedido.modelo).ok_or_else(|| invalido("modelo de imagem desconhecido"))?;
        let pasta = self.pasta_da_tarefa(&t.id);
        if self.gerar_no_residente(t, m, parar)? {
            return self.entregar(t, "");
        }
        let comando = self.config_local().comando;
        let mut cmd = if let Some((programa, args)) = comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            c
        } else {
            let (placa, livre) = crate::nivel::esperar_memoria(parar, &|e| self.andar(&t.id, e, 0.0), || Self::escolher_placa(m))?;
            let exe = self.conferir_programa().map_err(interno)?;
            let dispositivo = placa_do_programa(&exe, &placa)?;
            self.mudar(&t.id, |t| t.placa = placa.nome.clone());
            let mut c = Command::new(exe);
            // se o modelo for maior que o limite, ele é dividido em partes
            c.args(["--backend", &dispositivo, "--max-vram", &format!("{:.2}", limite(livre) as f64 / (1u64 << 30) as f64), "--offload-to-cpu"]);
            c
        };
        let disco = |e: std::io::Error| interno(format!("não deu para gravar em {}: {e}", pasta.display()));
        std::fs::write(pasta.join("positivo.txt"), &t.pedido.positivo).map_err(disco)?;
        std::fs::write(pasta.join("negativo.txt"), &t.pedido.negativo).map_err(disco)?;
        // caminhos relativos à pasta da tarefa: o programa pode não abrir nomes com letras fora da página de código do Windows
        cmd.current_dir(&pasta).args(argumentos(&t.pedido, m, &t.entradas));
        let r = self.acompanhar(t, cmd, parar);
        for sobra in ["positivo.txt", "negativo.txt"] {
            let _ = std::fs::remove_file(pasta.join(sobra));
        }
        if r.is_err() {
            for i in 0..t.pedido.quantidade {
                let _ = std::fs::remove_file(pasta.join(format!("saida_{i:03}.png")));
            }
        }
        self.entregar(t, &r?)
    }

    /// Dá às imagens que saíram o nome final, sem as vazias.
    fn entregar(&self, t: &TarefaImagem, log: &str) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let disco = |e: std::io::Error| interno(format!("não deu para gravar em {}: {e}", pasta.display()));
        let mut prontas = Vec::new();
        for i in 0..t.pedido.quantidade {
            let (de, para) = (pasta.join(format!("saida_{i:03}.png")), format!("imagem-{}.png", i + 1));
            match image::open(&de) {
                // conta com valores inválidos (placa sem precisão bastante) sai como um retângulo liso
                Ok(img) if lisa(&img.to_rgb8()) => {
                    let _ = std::fs::remove_file(&de);
                }
                Ok(_) => {
                    std::fs::rename(&de, pasta.join(&para)).map_err(disco)?;
                    prontas.push(para);
                }
                Err(_) => return Err(interno(explicar(log, None))),
            }
        }
        if prontas.is_empty() {
            return Err(interno("a imagem saiu vazia (toda de uma cor só): tente outra semente ou outro tamanho"));
        }
        self.mudar(&t.id, |t| t.imagens = prontas);
        Ok(())
    }

    /// Tira o fundo com o BiRefNet, pelo trellis-cli (que para antes de fazer o 3D e não abre nenhum peso dele).
    fn recortar(&self, t: &TarefaImagem, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let comando = self.config_local().comando;
        let mut cmd = if let Some((programa, args)) = comando.split_first() {
            let mut c = Command::new(programa);
            c.args(args);
            c
        } else {
            let tresd = self.tresd.as_ref().ok_or_else(|| interno("o recorte de fundo não está disponível"))?;
            let exe = tresd.preparar_programa(parar).map_err(|e| if parar() { Falha::nova(ex::CodigoErro::Cancelado, "cancelada") } else { interno(e) })?;
            let mut c = Command::new(exe);
            match crate::nivel::placas().into_iter().max_by_key(|p| p.vram_livre).filter(|p| crate::nivel::quem_reservou().is_empty() || p.vram_livre >= PLACA_DO_RECORTE) {
                Some(p) => {
                    c.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID").env("CUDA_VISIBLE_DEVICES", p.indice.to_string()).args(["--gpu", "0"]);
                    self.mudar(&t.id, |t| t.placa = p.nome);
                }
                None => {
                    c.args(["--gpu", "-1"]);
                }
            }
            c
        };
        self.mudar(&t.id, |t| t.etapa = "removendo o fundo".into());
        // relativo à pasta da tarefa, como nas gerações: dados\imagens\tarefas\<id> → dados\3d\modelos
        cmd.current_dir(&pasta).args(["--image", "entrada-1.png", "--output", "saida.glb", "--models", "../../../3d/modelos/trellis2-comum", "--bg-only", "--birefnet"]);
        let log = self.acompanhar(t, cmd, parar)?;
        let de = pasta.join("saida_cutout.png");
        let img = image::open(&de).map_err(|_| interno(explicar(&log, None)))?.to_rgba8();
        if img.pixels().all(|p| p[3] < 8) {
            let _ = std::fs::remove_file(&de);
            return Err(interno("não achei um objeto separado do fundo nesta imagem"));
        }
        std::fs::rename(&de, pasta.join("imagem-1.png")).map_err(|e| interno(format!("não deu para gravar em {}: {e}", pasta.display())))?;
        self.mudar(&t.id, |t| {
            (t.pedido.largura, t.pedido.altura) = img.dimensions();
            t.imagens = vec!["imagem-1.png".into()];
        });
        Ok(())
    }

    /// Abre o processo e segue a saída dele até o fim. Devolve o log.
    fn acompanhar(&self, t: &TarefaImagem, mut cmd: Command, parar: &dyn Fn() -> bool) -> Result<String, Falha> {
        let caminho_log = self.pasta_da_tarefa(&t.id).join("executor.log");
        let log = std::fs::File::create(&caminho_log).map_err(|e| interno(format!("não deu para criar o log: {e}")))?;
        // a saída comum e a de erro no mesmo cano: o andamento e os avisos se dividem entre as duas
        let (mut leitura, escrita) = std::io::pipe().map_err(|e| interno(e.to_string()))?;
        cmd.stdin(Stdio::null()).stdout(escrita.try_clone().map_err(|e| interno(e.to_string()))?).stderr(escrita);
        sem_janela(&mut cmd);
        let mut filho = cmd.spawn().map_err(|e| interno(format!("o programa de imagens não abriu: {e}")))?;
        // solta a ponta de escrita daqui: o fim do cano passa a ser o fim do filho
        drop(cmd);
        // segurado até o fim da função: ao soltar, o sistema encerra o que sobrar
        let trabalho = crate::trabalho::Trabalho::com(&filho);
        if trabalho.is_none() {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(interno("o Windows não deixou ligar o processo ao motor"));
        }
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let leitor = std::thread::Builder::new().name("imagem saida".into()).spawn(move || {
            use std::io::{Read, Write};
            let mut log = log;
            let mut buf = [0u8; 8192];
            while let Ok(n) = leitura.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
                let _ = log.write_all(&buf[..n]);
            }
        });
        let (ate, mut andamento, mut resto) = (Instant::now() + PRAZO, Andamento::novo(t.pedido.quantidade), Vec::new());
        let r = loop {
            if leitor.is_err() {
                break Err(interno("não deu para acompanhar o programa de imagens"));
            }
            if parar() {
                break Err(Falha::nova(ex::CodigoErro::Cancelado, "cancelada: a geração parou e a memória foi solta"));
            }
            if Instant::now() > ate {
                break Err(interno("a geração passou de 2 horas e foi encerrada").com_motivo("tempo_esgotado"));
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(b) => {
                    resto.extend(b);
                    // o andamento dos passos reescreve a linha com \r
                    while let Some(i) = resto.iter().position(|c| matches!(c, b'\r' | b'\n')) {
                        let l: Vec<u8> = resto.drain(..=i).collect();
                        if let Some((etapa, p)) = andamento.linha(&String::from_utf8_lossy(&l)) {
                            self.andar(&t.id, &etapa, p);
                        }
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
        r?;
        let log = std::fs::read(&caminho_log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        if fim.as_ref().is_ok_and(|s| s.success()) {
            return Ok(log);
        }
        let motivo = explicar(&log, fim.ok().and_then(|s| s.code()));
        Err(if motivo.starts_with("faltou memória") { interno(motivo).com_motivo("sem_memoria") } else { interno(motivo) })
    }

    pub(super) fn andar(&self, id: &str, etapa: &str, p: f32) {
        if self.tarefa(id).is_some_and(|t| t.etapa != etapa || p - t.progresso >= 0.01) {
            self.mudar(id, |t| {
                t.etapa = etapa.into();
                t.progresso = p.max(t.progresso);
            });
        }
    }
}

pub(crate) fn sem_janela(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

pub(crate) fn saida_de(cmd: &mut Command) -> String {
    sem_janela(cmd);
    cmd.stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

/// Da lista do programa ("Vulkan0<TAB>NVIDIA GeForce…"), o nome da placa que o motor escolheu. `vez`: qual, entre iguais.
pub(crate) fn dispositivo(lista: &str, placa: &str, vez: usize) -> Option<String> {
    lista.lines().filter_map(|l| l.trim().split_once('\t')).filter(|(id, nome)| id.starts_with("Vulkan") && nome.trim() == placa).nth(vez).map(|(id, _)| id.to_lowercase())
}

/// O nome que o programa dá à placa que o motor escolheu.
pub(crate) fn placa_do_programa(exe: &Path, placa: &crate::sistema::Placa) -> Result<String, Falha> {
    let lista = saida_de(Command::new(exe).arg("--list-devices"));
    let gemeas: Vec<u32> = crate::sistema::placas().iter().filter(|p| p.nome == placa.nome).map(|p| p.indice).collect();
    let vez = gemeas.iter().position(|i| *i == placa.indice).unwrap_or(0);
    dispositivo(&lista, &placa.nome, vez).ok_or_else(|| interno(format!("o programa de imagens não encontrou a placa {} (falta o Vulkan? atualize o driver)", placa.nome)))
}

pub(super) fn argumentos(q: &PedidoImagem, m: &ModeloImagem, entradas: &[String]) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut por = |v: &[&str]| a.extend(v.iter().map(|s| s.to_string()));
    for p in m.pecas().iter().filter(|p| !p.so_referencia || q.modo == Modo::Referencia) {
        por(&[p.opcao, &crate::cadastro::argumento("../../modelos/", p.arquivo.nome)]);
    }
    por(m.extras);
    por(&["--prompt-file", "positivo.txt"]);
    if m.negativo && !q.negativo.trim().is_empty() {
        por(&["--negative-prompt-file", "negativo.txt"]);
    }
    por(&["-W", &q.largura.to_string(), "-H", &q.altura.to_string(), "--steps", &q.passos.to_string(), "--cfg-scale", &q.guia.to_string()]);
    por(&["-s", &q.semente.unwrap_or(1).to_string(), "-b", &q.quantidade.to_string()]);
    por(&["--attn-type", "off,diffusion=flash", "--disable-image-metadata", "-o", "saida_%03d.png"]);
    match q.modo {
        Modo::Texto | Modo::Recorte => {}
        Modo::Imagem => por(&["--init-img", entradas.first().map_or("", String::as_str), "--strength", &q.forca.to_string()]),
        Modo::Referencia => entradas.iter().for_each(|e| por(&["--ref-image", e])),
    }
    a
}

/// Da saída do `sd-cli` para a etapa e o progresso.
pub(super) struct Andamento {
    quantidade: u32,
    atual: u32,
    amostrando: bool,
}

impl Andamento {
    pub(super) fn novo(quantidade: u32) -> Self {
        Self { quantidade: quantidade.max(1), atual: 0, amostrando: false }
    }

    pub(super) fn linha(&mut self, l: &str) -> Option<(String, f32)> {
        // ler o modelo e o texto costuma levar um décimo do tempo
        const ANTES: f32 = 0.1;
        let fatia = (0.98 - ANTES) / self.quantidade as f32;
        let feito = |atual: u32, parte: f32| ANTES + fatia * (atual.saturating_sub(1) as f32 + parte);
        let qual = |a: u32, q: u32| if q > 1 { format!(" {a} de {q}") } else { String::new() };
        if l.contains("sampling started") {
            self.atual = (self.atual + 1).min(self.quantidade);
            self.amostrando = true;
            return Some((format!("gerando a imagem{}", qual(self.atual, self.quantidade)), feito(self.atual, 0.0)));
        }
        if l.contains("sample completed") {
            self.amostrando = false;
            return Some((format!("montando a imagem{}", qual(self.atual, self.quantidade)), feito(self.atual, 0.92)));
        }
        if self.atual == 0 {
            if l.contains("Detected model family") || l.contains("loading ") {
                return Some(("carregando o modelo".into(), 0.02));
            }
            if l.contains("encode_prompt completed") {
                return Some(("texto lido".into(), ANTES));
            }
        }
        // "  |=====>        | 3/9 -   1.18it/s - ETA 00:45"
        let (_, passo) = l.rsplit_once('|').filter(|_| self.amostrando && (l.contains("it/s") || l.contains("s/it")))?;
        let (n, de) = passo.split_whitespace().next()?.split_once('/')?;
        let (n, de): (f32, f32) = (n.parse().ok()?, de.parse().ok()?);
        (de > 0.0).then(|| (format!("gerando a imagem{} · passo {n} de {de}", qual(self.atual, self.quantidade)), feito(self.atual, 0.9 * (n / de).min(1.0))))
    }
}

/// Toda da mesma cor (com uma folga mínima).
pub(crate) fn lisa(img: &image::RgbImage) -> bool {
    let (mut min, mut max) = ([255u8; 3], [0u8; 3]);
    for p in img.pixels() {
        for c in 0..3 {
            min[c] = min[c].min(p[c]);
            max[c] = max[c].max(p[c]);
        }
    }
    (0..3).all(|c| max[c].saturating_sub(min[c]) <= 2)
}

/// Por que parou, em uma frase, a partir do log.
pub(crate) fn explicar(log: &str, codigo: Option<i32>) -> String {
    let baixo = log.to_lowercase();
    if ["out of memory", "outofdevicememory", "failed to allocate", "bad_alloc", "alloc failed", "not enough memory", "devicelost"].iter().any(|m| baixo.contains(m)) {
        return "faltou memória no meio da geração: feche programas que usam a placa, diminua a imagem ou use um modelo mais leve".into();
    }
    let linhas = || log.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty());
    let ultima = linhas().rfind(|l| l.starts_with("[E]")).or_else(|| linhas().next_back()).unwrap_or_default();
    let ultima: String = ultima.chars().take(300).collect();
    format!("o programa de imagens parou sem terminar (código {}): {ultima}", codigo.map_or("?".into(), |c| format!("{c:#x}")))
}
