//! O botão Testar dos modelos que não são de texto (o dos de texto está em `gestao.rs`): faz algo pequeno pelo mesmo caminho
//! de um pedido comum, confere se saiu, mede o tempo e apaga a tarefa. Fica só o resultado, com uma miniatura, em
//! `dados\testes`.
//!
//! O que estava carregado antes volta a estar depois.

use crate::Nucleo;
use crate::ajustes::chave;
use crate::config::Padrao;
use crate::midia::{EscritorMp4, MarcaDeIa};
use crate::registro::agora_ms;
use crate::saida::Falha;
use crate::{imagens, movimento, som, tresd, video};
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A origem das tarefas de teste: elas não aparecem nas listas nem na galeria.
pub(crate) const ORIGEM: &str = "teste";
/// Uma caneca, feita no Blender (docs/3D.md).
const OBJETO: &[u8] = include_bytes!("../recursos/teste/objeto.png");
/// Uma pessoa que não existe, de corpo inteiro, feita com o Z-Image Turbo.
const PESSOA: &[u8] = include_bytes!("../recursos/teste/pessoa.jpg");
const FRASE: &str = "Olá! Este é um teste rápido da minha voz.";
const SEMENTE: u32 = 7;
const LADO_DA_AMOSTRA: u32 = 320;

/// Os resultados, por `funcao:id`, e os sinais de parar dos que andam.
pub struct Feitos {
    pasta: PathBuf,
    feitos: Mutex<BTreeMap<String, Value>>,
    sinais: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl Feitos {
    pub(crate) fn abrir(dados: &Path) -> Self {
        let pasta = dados.join("testes");
        let feitos = std::fs::read(pasta.join("testes.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { pasta, feitos: Mutex::new(feitos), sinais: Mutex::default() }
    }

    pub fn todos(&self) -> BTreeMap<String, Value> {
        self.feitos.lock().unwrap().clone()
    }

    fn da_amostra(&self, chave: &str) -> PathBuf {
        self.pasta.join(format!("{}.jpg", chave.replace(':', "-")))
    }

    /// Só as dos testes que existem: a chave vem do endereço.
    pub fn amostra(&self, funcao: &str, id: &str) -> Option<Vec<u8>> {
        let k = chave(funcao, id);
        self.feitos.lock().unwrap().contains_key(&k).then(|| std::fs::read(self.da_amostra(&k)).ok()).flatten()
    }

    pub fn parar(&self, funcao: &str, id: &str) -> bool {
        self.sinais.lock().unwrap().get(&chave(funcao, id)).map(|s| s.store(true, Ordering::Relaxed)).is_some()
    }

    fn gravar(&self, k: &str, v: Option<Value>, amostra: Option<Vec<u8>>) -> Result<(), String> {
        let mut g = self.feitos.lock().unwrap();
        let havia = g.contains_key(k);
        match v {
            Some(v) => {
                g.insert(k.into(), v);
            }
            None if !havia => return Ok(()),
            None => {
                g.remove(k);
            }
        }
        let gravar = || -> std::io::Result<()> {
            std::fs::create_dir_all(&self.pasta)?;
            match amostra {
                Some(b) => std::fs::write(self.da_amostra(k), b)?,
                None if havia => drop(std::fs::remove_file(self.da_amostra(k))),
                None => {}
            }
            let tmp = self.pasta.join("testes.json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&*g).unwrap_or_default())?;
            std::fs::rename(tmp, self.pasta.join("testes.json"))
        };
        gravar().map_err(|e| format!("não deu para guardar o resultado do teste: {e}"))
    }

    pub(crate) fn esquecer(&self, funcao: &str, id: &str) {
        let _ = self.gravar(&chave(funcao, id), None, None);
    }
}

/// O que um teste achou.
#[derive(Default)]
struct Achado {
    resumo: String,
    /// `false` = rodou, mas o resultado não parece certo
    coerente: bool,
    total_s: f64,
    dispositivo: String,
    amostra: Option<PathBuf>,
}

/// Onde está a tarefa de teste.
struct Passo {
    terminou: bool,
    pronta: bool,
    na_fila: bool,
    etapa: String,
    erro: String,
}

macro_rules! passo {
    ($t:expr) => {
        $t.map(|t| Passo { terminou: t.estado.terminou(), pronta: t.estado.nome() == "pronta", na_fila: t.estado.nome() == "na_fila", etapa: t.etapa, erro: t.erro })
    };
}

fn cancelado() -> String {
    "teste parado".into()
}

fn segundos(s: f64) -> String {
    format!("{s:.1} s").replace('.', ",")
}

/// Miniatura em JPEG; o transparente vira branco.
fn miniatura(p: &Path) -> Option<Vec<u8>> {
    let img = image::open(p).ok()?.thumbnail(LADO_DA_AMOSTRA, LADO_DA_AMOSTRA).to_rgba8();
    let rgb = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let c = img.get_pixel(x, y);
        let a = u32::from(c[3]);
        image::Rgb([0, 1, 2].map(|i| ((u32::from(c[i]) * a + 255 * (255 - a)) / 255) as u8))
    });
    let mut b = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 82).encode_image(&rgb).ok()?;
    Some(b)
}

/// Um segundo de vídeo: a imagem deslizando devagar, em 480×288 ou em pé.
fn video_de_teste(para: &Path, imagem: &[u8], (l, a): (u32, u32), fps: u32) -> Result<(), String> {
    let img = image::load_from_memory(imagem).map_err(|e| e.to_string())?.to_rgba8();
    let img = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let c = img.get_pixel(x, y);
        let t = u32::from(c[3]);
        image::Rgb([0, 1, 2].map(|i| ((u32::from(c[i]) * t + 235 * (255 - t)) / 255) as u8))
    });
    // inteira no quadro, com uma folga para deslizar
    let k = (f64::from(l) / f64::from(img.width())).min(f64::from(a) / f64::from(img.height())) * 0.94;
    let (nl, na) = ((f64::from(img.width()) * k) as u32, (f64::from(img.height()) * k) as u32);
    let img = image::imageops::resize(&img, nl.max(1), na.max(1), image::imageops::FilterType::Lanczos3);
    let fundo = *img.get_pixel(0, 0);
    let mut e = EscritorMp4::criar(para, l, a, fps, None)?;
    for i in 0..fps {
        let mut q = image::RgbImage::from_pixel(l, a, fundo);
        let sobra = f64::from(l - nl.min(l));
        let x = sobra * (0.4 + 0.2 * f64::from(i) / f64::from(fps));
        image::imageops::replace(&mut q, &img, x as i64, i64::from((a - na.min(a)) / 2));
        e.quadro(q.as_raw())?;
    }
    e.fechar(MarcaDeIa::Gerado)
}

/// Uma frase dita pela voz do Windows, em português ou inglês: (WAV, idioma, uma palavra que precisa aparecer).
fn frase_do_windows(wav: &Path) -> Option<(Vec<u8>, &'static str, &'static str)> {
    const ROTEIRO: &str = "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
        $v = $s.GetInstalledVoices() | Where-Object { $_.Enabled } | ForEach-Object { $_.VoiceInfo }; \
        $e = $v | Where-Object { $_.Culture.TwoLetterISOLanguageName -eq 'pt' } | Select-Object -First 1; $t = 'O gato subiu no telhado da casa.'; \
        if (-not $e) { $e = $v | Where-Object { $_.Culture.TwoLetterISOLanguageName -eq 'en' } | Select-Object -First 1; $t = 'The cat is on the roof of the house.' }; \
        if (-not $e) { exit 1 }; $s.SelectVoice($e.Name); \
        $f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(16000, 'Sixteen', 'Mono'); \
        $s.SetOutputToWaveFile($env:MOTOR_WAV, $f); $s.Speak($t); $s.Dispose(); $e.Culture.TwoLetterISOLanguageName";
    let mut c = std::process::Command::new("powershell");
    c.args(["-NoProfile", "-NonInteractive", "-Command", ROTEIRO]).env("MOTOR_WAV", wav);
    let idioma = imagens::gerar::saida_de(&mut c);
    let b = std::fs::read(wav).ok();
    let _ = std::fs::remove_file(wav);
    match (idioma.trim(), b?) {
        ("pt", b) => Some((b, "pt", "telhado")),
        ("en", b) => Some((b, "en", "roof")),
        _ => None,
    }
}

impl Nucleo {
    /// Testa em segundo plano. Um por vez, também com os de texto; o andamento e o resultado saem em `/api/testes`.
    pub fn testar_outro(self: &Arc<Self>, funcao: &str, id: &str) -> Result<(), Falha> {
        // o que não foi baixado é recusado por quem gera, e a recusa vira o resultado
        self.baixavel(funcao, id)?;
        if funcao == "texto" {
            self.testar_modelo(id);
            return Ok(());
        }
        let k = chave(funcao, id);
        let sinal = Arc::new(AtomicBool::new(false));
        {
            let mut t = self.testes.lock().unwrap();
            if t.contains_key(&k) {
                return Ok(());
            }
            t.insert(k.clone(), "na_fila".into());
        }
        self.feitos.sinais.lock().unwrap().insert(k.clone(), sinal.clone());
        let (eu, funcao, id, k2) = (self.clone(), funcao.to_string(), id.to_string(), k.clone());
        let r = std::thread::Builder::new().name(format!("testar {k}")).spawn(move || {
            let _vez = crate::gestao::UM_TESTE_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| eu.testar_e_guardar(&funcao, &id, &sinal)));
            if !matches!(r, Ok(Ok(()))) {
                let e = r.ok().and_then(Result::err).unwrap_or_else(|| "o teste parou no meio".into());
                eu.avisos.lock().unwrap().push(format!("{id}: {e}"));
            }
            eu.feitos.sinais.lock().unwrap().remove(&k);
            eu.testes.lock().unwrap().remove(&k);
        });
        if r.is_err() {
            self.feitos.sinais.lock().unwrap().remove(&k2);
            self.testes.lock().unwrap().remove(&k2);
            return Err(Falha::interna("não deu para começar o teste"));
        }
        Ok(())
    }

    fn testar_e_guardar(self: &Arc<Self>, funcao: &str, id: &str, sinal: &AtomicBool) -> Result<(), String> {
        let k = chave(funcao, id);
        let parar = || sinal.load(Ordering::Relaxed);
        if parar() {
            return Ok(());
        }
        self.etapa_teste(&k, "preparando");
        let r = self.testar_funcao(funcao, id, &parar);
        // quem parou o teste não quer um resultado: o anterior fica
        if parar() {
            return Ok(());
        }
        let quando = agora_ms() as u64;
        let (v, amostra) = match r {
            Ok((a, foto)) => (json!({ "ok": true, "coerente": a.coerente, "resumo": a.resumo, "total_s": a.total_s, "dispositivo": a.dispositivo, "amostra": foto.is_some(), "quando_ms": quando }), foto),
            Err(e) => (json!({ "ok": false, "erro": e, "quando_ms": quando }), None),
        };
        self.comp.registro.publicar(json!({ "tipo": "teste_modelo", "modelo": k, "etapa": "fim", "ok": v["ok"], "erro": v["erro"] }));
        self.feitos.gravar(&k, Some(v), amostra)
    }

    fn testar_funcao(self: &Arc<Self>, funcao: &str, id: &str, parar: &dyn Fn() -> bool) -> Result<(Achado, Option<Vec<u8>>), String> {
        let c = &self.comp;
        let k = chave(funcao, id);
        let antes = c.imagens.residente().visto();
        std::fs::create_dir_all(&self.feitos.pasta).map_err(|e| format!("disco: {e}"))?;
        let entrada = self.feitos.pasta.join("entrada.mp4");
        // cada um: a tarefa, a conferência e a limpeza. A miniatura sai antes de a tarefa ser apagada
        let r = match funcao {
            "imagem" => {
                let t = c.imagens.criar(Self::pedido_de_imagem(id)?, &Self::imagem_de_entrada(id), ORIGEM).map_err(|f| f.mensagem)?;
                let i = &c.imagens;
                let r = self.acompanhar(&k, parar, &|| passo!(i.tarefa(&t.id)), &|| _ = i.cancelar(&t.id)).map(|s| {
                    let t = i.tarefa(&t.id).unwrap_or_default();
                    let oque = if t.pedido.modo == imagens::Modo::Recorte { "tirou o fundo de uma imagem" } else { "gerou uma imagem" };
                    let amostra = t.imagens.first().and_then(|n| i.arquivo(&t.id, n));
                    Achado { resumo: format!("{oque} de {}×{}", t.pedido.largura, t.pedido.altura), coerente: true, total_s: s, dispositivo: t.placa, amostra }
                });
                com_miniatura(r, || i.apagar(&t.id))
            }
            "video" => {
                let v = &c.video;
                let r = Self::pedido_de_video(id, &entrada).and_then(|q| v.criar(q, &[], &[], ORIGEM).map_err(|f| f.mensagem));
                let r = r.and_then(|t| {
                    let r = self.acompanhar(&k, parar, &|| passo!(v.tarefa(&t.id)), &|| _ = v.cancelar(&t.id)).map(|s| {
                        let t = v.tarefa(&t.id).unwrap_or_default();
                        let amostra = v.arquivo(&t.id, "capa.jpg");
                        Achado { resumo: format!("fez um vídeo de {} quadros, em {}×{}", t.quadros, t.pedido.largura, t.pedido.altura), coerente: true, total_s: s, dispositivo: t.placa, amostra }
                    });
                    com_miniatura(r, || v.apagar(&t.id))
                });
                let _ = std::fs::remove_file(&entrada);
                r
            }
            "3d" => {
                let q = tresd::Pedido3d { tipo: tresd::Tipo::Imagem, provedor: tresd::LOCAL.into(), modelo: id.into(), textura: true, semente: Some(SEMENTE), ..Default::default() };
                let m = &c.tresd;
                let t = m.criar(q, Some(OBJETO), None, ORIGEM).map_err(|f| f.mensagem)?;
                let r = self.acompanhar(&k, parar, &|| passo!(m.tarefa(&t.id)), &|| _ = m.cancelar(&t.id)).map(|s| {
                    let n = m.tarefa(&t.id).and_then(|t| t.resumo).map_or(0, |r| r.triangulos);
                    Achado { resumo: format!("fez uma caneca em 3D, com {n} triângulos"), coerente: n > 0, total_s: s, amostra: m.arquivo(&t.id, "previa.png"), ..Default::default() }
                });
                com_miniatura(r, || m.apagar(&t.id))
            }
            "movimento" => {
                let m = &c.movimento;
                let r = video_de_teste(&entrada, PESSOA, (480, 640), 30).and_then(|()| {
                    let q = movimento::PedidoMovimento { modelo: id.into(), video: entrada.display().to_string(), ..Default::default() };
                    m.criar(q, None, ORIGEM).map_err(|f| f.mensagem)
                });
                let r = r.and_then(|t| {
                    let r = self.acompanhar(&k, parar, &|| passo!(m.tarefa(&t.id)), &|| _ = m.cancelar(&t.id)).map(|s| {
                        let t = m.tarefa(&t.id).unwrap_or_default();
                        let amostra = m.arquivo(&t.id, "capa.jpg");
                        Achado { resumo: format!("achou a pessoa em 1 s de vídeo e fez {} quadros de animação ({:.0}% de confiança)", t.quadros, t.confianca * 100.0), coerente: t.quadros > 0 && t.confianca >= 0.3, total_s: s, dispositivo: t.placa, amostra }
                    });
                    com_miniatura(r, || m.apagar(&t.id))
                });
                let _ = std::fs::remove_file(&entrada);
                r
            }
            "musica" | "efeito" => {
                let s = &c.som;
                let m = som::modelos::achar(id).ok_or("modelo de som desconhecido")?;
                let tipo = som::Tipo::ler(funcao).unwrap_or_default();
                let prompt = if tipo == som::Tipo::Musica { "calm acoustic guitar, warm, slow" } else { "a wooden door closing" };
                let q = som::PedidoSom { modelo: id.into(), tipo, prompt: prompt.into(), segundos: m.segundos_min.max(3.0).min(m.segundos_max), semente: Some(SEMENTE), ..Default::default() };
                let t = s.criar(q, ORIGEM).map_err(|f| f.mensagem)?;
                let r = self.acompanhar(&k, parar, &|| passo!(s.tarefa(&t.id)), &|| _ = s.cancelar(&t.id)).map(|total_s| {
                    let t = s.tarefa(&t.id).unwrap_or_default();
                    Achado { resumo: format!("gerou {} de som", segundos(f64::from(t.pedido.segundos))), coerente: !t.arquivos.is_empty(), total_s, dispositivo: t.placa, amostra: None }
                });
                com_miniatura(r, || s.apagar(&t.id))
            }
            "voz" => self.testar_voz(id, &k, parar).map(|a| (a, None)),
            "transcricao" => self.testar_transcricao(id, &k, parar).map(|a| (a, None)),
            _ => Err("esta função não tem teste".into()),
        };
        // o de imagem ou vídeo que estava carregado saiu para dar lugar a este
        let r_ = c.imagens.residente();
        if !antes.funcao.is_empty() && !antes.abrindo && r_.visto().funcao.is_empty() {
            self.etapa_teste(&k, "devolvendo o modelo que estava na memória");
            if let Err(f) = self.carregar_modelo(&antes.funcao, &antes.id, parar) {
                self.avisos.lock().unwrap().push(format!("{} não voltou para a memória depois do teste: {}", antes.id, f.mensagem));
            }
        }
        r
    }

    /// Espera a tarefa acabar. Devolve os segundos, sem o tempo na fila.
    fn acompanhar(&self, k: &str, parar: &dyn Fn() -> bool, ler: &dyn Fn() -> Option<Passo>, cancelar: &dyn Fn()) -> Result<f64, String> {
        let (mut comeco, mut etapa) = (Instant::now(), String::new());
        loop {
            let p = ler().ok_or("a tarefa de teste sumiu")?;
            if p.terminou {
                return if p.pronta { Ok(comeco.elapsed().as_secs_f64()) } else if parar() { Err(cancelado()) } else { Err(p.erro) };
            }
            if p.na_fila {
                comeco = Instant::now();
            }
            if p.etapa != etapa {
                self.etapa_teste(k, &p.etapa);
                etapa = p.etapa;
            }
            // continua a esperar: a tarefa ainda precisa terminar para ser apagada
            if parar() {
                cancelar();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn pedido_de_imagem(id: &str) -> Result<imagens::PedidoImagem, String> {
        use imagens::{Modo, PedidoImagem};
        if id == tresd::modelos::RECORTADOR {
            return Ok(PedidoImagem { modo: Modo::Recorte, ..Default::default() });
        }
        let m = imagens::modelos::achar(id).ok_or("modelo de imagem desconhecido")?;
        let (modo, positivo) = if m.texto { (Modo::Texto, "a red lighthouse on a cliff by the sea, clear sky, photo") } else { (Modo::Referencia, "make the mug bright blue") };
        Ok(PedidoImagem { modelo: id.into(), modo, positivo: positivo.into(), largura: 768, altura: 768, quantidade: 1, semente: Some(SEMENTE), ..Default::default() })
    }

    fn imagem_de_entrada(id: &str) -> Vec<Vec<u8>> {
        let precisa = id == tresd::modelos::RECORTADOR || imagens::modelos::achar(id).is_some_and(|m| !m.texto);
        if precisa { vec![OBJETO.to_vec()] } else { Vec::new() }
    }

    fn pedido_de_video(id: &str, entrada: &Path) -> Result<video::PedidoVideo, String> {
        use video::{Modo, PedidoVideo};
        let m = video::modelos::achar(id).ok_or("modelo de vídeo desconhecido")?;
        // uns 17 quadros: o bastante para ver que ele gera
        let duracao_s = 17.0 / m.fps.max(1) as f32;
        let q = PedidoVideo { modelo: id.into(), largura: 480, altura: 288, duracao_s, semente: Some(SEMENTE), ..Default::default() };
        if m.faz(Modo::Texto) {
            return Ok(PedidoVideo { modo: Modo::Texto, positivo: "a small wooden boat on a calm lake, slow camera".into(), ..q });
        }
        video_de_teste(entrada, OBJETO, (480, 288), 16)?;
        let video_caminho = entrada.display().to_string();
        Ok(if m.aumenta() {
            PedidoVideo { modo: Modo::AumentarQuadros, video_caminho, fps: 32, duracao_s: 0.0, largura: 0, altura: 0, ..q }
        } else {
            PedidoVideo { modo: Modo::Editar, video_caminho, positivo: "a bright blue ceramic mug on a wooden table".into(), ..q }
        })
    }

    fn testar_voz(&self, id: &str, k: &str, parar: &dyn Fn() -> bool) -> Result<Achado, String> {
        let v = &self.comp.voz;
        let m = v.local(id)?;
        let aberto = |m: &crate::voz::local::VoxCpm| crate::voz::MotorDeVoz::carregado(m);
        let (ja_estava, outro) = (aberto(&m), v.locais().into_iter().find(|o| !Arc::ptr_eq(o, &m) && aberto(o)));
        self.etapa_teste(k, "carregando");
        let r = v.carregar(id).map_err(|f| f.mensagem).and_then(|()| {
            self.etapa_teste(k, "falando");
            let (t0, mut primeiro, mut taxa, mut pcm) = (Instant::now(), None, 0, Vec::new());
            let q = ex::PedidoFalar { texto: FRASE.into(), modelo: id.into(), ..Default::default() };
            // uma semente nova: a mesma fala viria do cache, sem usar o modelo
            v.falar_tomada(&q, Some(agora_ms() as u32 >> 1), &Padrao::default(), ORIGEM, parar, &mut |p| {
                primeiro.get_or_insert_with(|| t0.elapsed().as_secs_f64());
                taxa = taxa.max(p.taxa_hz);
                pcm.extend_from_slice(&p.pcm);
            })
            .map_err(|f| f.mensagem)?;
            let total_s = t0.elapsed().as_secs_f64();
            let fala_s = pcm.len() as f64 / 2.0 / f64::from(taxa.max(1));
            let n = (pcm.len() / 2).max(1) as f64;
            let forca = (pcm.as_chunks().0.iter().map(|b| f64::from(i16::from_le_bytes(*b)).powi(2)).sum::<f64>() / n).sqrt();
            let resumo = format!("falou {} de áudio; o primeiro som saiu em {}", segundos(fala_s), segundos(primeiro.unwrap_or(total_s)));
            // uma frase destas leva uns 3 s, e silêncio não é fala
            Ok(Achado { resumo, coerente: fala_s > 1.0 && forca > 100.0, total_s, dispositivo: crate::voz::MotorDeVoz::dispositivo(m.as_ref()), amostra: None })
        });
        if !ja_estava {
            m.soltar_se_parado();
        }
        if let Some(o) = outro {
            let _ = v.carregar(crate::voz::MotorDeVoz::nome(o.as_ref()));
        }
        r
    }

    fn testar_transcricao(&self, id: &str, k: &str, parar: &dyn Fn() -> bool) -> Result<Achado, String> {
        let f = &self.comp.fala;
        let antes = f.na_memoria();
        let frase = frase_do_windows(&self.feitos.pasta.join("frase.wav"));
        self.etapa_teste(k, "carregando");
        let r = f.carregar(id).map_err(|f| f.mensagem).and_then(|()| {
            if parar() {
                return Err(cancelado());
            }
            self.etapa_teste(k, "transcrevendo");
            let (wav, idioma, palavra) = frase.unwrap_or_else(|| {
                // sem voz no Windows: um tom, só para o modelo trabalhar
                let pcm: Vec<u8> = (0..32_000).map(|i| ((f64::from(i) * 0.17).sin() * 6000.0) as i16).flat_map(i16::to_le_bytes).collect();
                (crate::voz::wav(16_000, &pcm), "pt", "")
            });
            let audio = Some(ex::Audio { dados: Some(ex::audio::Dados::Wav(wav)) });
            let t0 = Instant::now();
            let t = f.transcrever(&ex::PedidoTranscrever { audio, modelo: id.into(), idioma: idioma.into(), ..Default::default() }, &AtomicBool::new(false)).map_err(|f| f.mensagem)?;
            let resumo = if palavra.is_empty() { "rodou, mas o Windows não tem uma voz para ditar a frase de teste".into() } else { format!("ouviu: “{}”", t.texto.trim()) };
            Ok(Achado { resumo, coerente: palavra.is_empty() || t.texto.to_lowercase().contains(palavra), total_s: t0.elapsed().as_secs_f64(), dispositivo: "cpu".into(), amostra: None })
        });
        if antes != id {
            f.descarregar_o(id);
            if !antes.is_empty() {
                let _ = f.carregar(antes);
            }
        }
        r
    }
}

/// Lê a miniatura e só então apaga a tarefa.
fn com_miniatura(r: Result<Achado, String>, apagar: impl FnOnce() -> Result<(), String>) -> Result<(Achado, Option<Vec<u8>>), String> {
    let r = r.map(|a| {
        let foto = a.amostra.as_deref().and_then(miniatura);
        (a, foto)
    });
    let _ = apagar();
    r
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::ajustes::{AjusteModelo, Fica};
    use crate::config::Dados;

    #[test]
    fn as_entradas_de_teste_abrem() {
        let d = std::env::temp_dir().join(format!("motor-testar-video-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (nome, img, t) in [("objeto", OBJETO, (480, 288)), ("pessoa", PESSOA, (480, 640))] {
            let p = d.join(format!("{nome}.mp4"));
            video_de_teste(&p, img, t, 16).unwrap();
            let v = crate::midia::informacoes(&p).unwrap();
            assert_eq!((v.largura, v.altura), t);
        }
        let foto = d.join("o.png");
        std::fs::write(&foto, OBJETO).unwrap();
        let j = image::load_from_memory(&miniatura(&foto).unwrap()).unwrap();
        assert!(j.width() <= LADO_DA_AMOSTRA && j.height() <= LADO_DA_AMOSTRA);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn os_resultados_ficam_no_disco() {
        let d = std::env::temp_dir().join(format!("motor-testar-feitos-{}", std::process::id()));
        let f = Feitos::abrir(&d);
        f.gravar("imagem:a", Some(json!({ "ok": true })), Some(vec![1, 2])).unwrap();
        let f = Feitos::abrir(&d);
        assert_eq!((f.todos()["imagem:a"]["ok"].as_bool(), f.amostra("imagem", "a")), (Some(true), Some(vec![1, 2])));
        assert!(f.amostra("imagem", "../testes").is_none() && !f.parar("imagem", "a"));
        // um teste sem amostra tira a do anterior
        f.gravar("imagem:a", Some(json!({ "ok": false })), None).unwrap();
        assert!(f.amostra("imagem", "a").is_none());
        f.esquecer("imagem", "a");
        assert!(Feitos::abrir(&d).todos().is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Pelo motor inteiro, com o programa de imagem simulado: testa, guarda, não deixa tarefa e devolve o carregado.
    #[cfg(windows)]
    #[tokio::test(flavor = "multi_thread")]
    async fn testa_ajusta_e_pre_carrega() {
        let d = std::env::temp_dir().join(format!("motor-testar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("imagens")).unwrap();
        crate::imagens::testes::com_servidor(&d);
        std::fs::write(d.join("modo.txt"), "ok").unwrap();
        let abrir = || {
            let dados = Dados::resolver(Some(d.clone())).unwrap();
            let mut c = dados.ler_config().0;
            c.modelos.clear();
            dados.gravar_config(&c).unwrap();
            Nucleo::iniciar(dados).unwrap()
        };
        let n = abrir();
        let ate = |o_que: &str, f: &dyn Fn() -> bool| {
            let fim = Instant::now() + Duration::from_secs(60);
            while !f() {
                assert!(Instant::now() < fim, "{o_que}: {:?}", n.avisos.lock().unwrap());
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        n.carregar_modelo("imagem", "z-image-turbo", &|| false).unwrap();
        n.testar_outro("imagem", "z-image-turbo").unwrap();
        ate("teste", &|| n.testes.lock().unwrap().is_empty());
        let r = n.feitos.todos()["imagem:z-image-turbo"].clone();
        assert!(r["ok"] == true && r["amostra"] == true && r["resumo"].as_str().unwrap().contains("768×768"), "{r}");
        assert!(n.feitos.amostra("imagem", "z-image-turbo").is_some());
        assert_eq!(std::fs::read_dir(d.join("imagens").join("tarefas")).map_or(0, Iterator::count), 0);
        assert!(n.comp.imagens.residente().tem("imagem", "z-image-turbo"));
        assert!(n.testar_outro("imagem", "não existe").is_err());

        // parado: sem resultado novo e sem tarefa
        std::fs::write(d.join("modo.txt"), "lento").unwrap();
        n.testar_outro("imagem", "z-image-turbo").unwrap();
        ate("passo", &|| n.testes.lock().unwrap().get("imagem:z-image-turbo").is_some_and(|e| e.contains("passo")));
        assert!(n.comp.imagens.tarefas().is_empty(), "o teste não aparece na lista");
        assert!(n.feitos.parar("imagem", "z-image-turbo"));
        ate("parar", &|| n.testes.lock().unwrap().is_empty());
        assert_eq!(n.feitos.todos()["imagem:z-image-turbo"], r);

        // só um por vaga; o de vídeo por roteiro não escolhe onde fica; o recortador não fica na memória
        let pre = AjusteModelo { pre_carregar: true, fica: Fica::Auto };
        n.ajustar_modelo("video", "wan2.2-ti2v-5b", pre).unwrap();
        n.ajustar_modelo("voz", "voxcpm2", pre).unwrap();
        n.ajustar_modelo("imagem", "z-image-turbo", AjusteModelo { fica: Fica::Ram, ..pre }).unwrap();
        assert_eq!(n.config().outros.keys().collect::<Vec<_>>(), ["imagem:z-image-turbo", "voz:voxcpm2"]);
        n.ajustar_modelo("voz", "voxcpm2", AjusteModelo::default()).unwrap();
        assert!(n.ajustar_modelo("video", "wan2.1-vace-14b", AjusteModelo { pre_carregar: false, fica: Fica::Vram }).is_err());
        assert!(n.ajustar_modelo("imagem", crate::tresd::modelos::RECORTADOR, pre).is_err());

        // ao abrir de novo, ele já vem carregado
        n.comp.imagens.residente().soltar_se_parado();
        let outro = abrir();
        ate("pré-carga", &|| outro.comp.imagens.residente().tem("imagem", "z-image-turbo"));
        outro.comp.imagens.residente().soltar_se_parado();
        let _ = std::fs::remove_dir_all(d);
    }
}
