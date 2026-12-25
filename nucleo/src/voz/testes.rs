//! A voz contra provedores falsos em 127.0.0.1 e um motor local falso: nada sai da máquina, nada é pago e nenhum modelo
//! de verdade roda.

use super::falso::MotorFalso;
use super::vozes::{NovaReferencia, Rascunho};
use super::*;
use crate::online::VERSAO_TEXTO;
use crate::online::falso::{Resposta, Servidor};
use base64::Engine;
use std::sync::atomic::{AtomicUsize, Ordering};

const CHAVE: &str = "sk_FALSA0123456789abcdefghijkl";
const TEXTO: &str = "A raposa azul guardou o baú debaixo da ponte.";
const ELEVEN: &str = "elevenlabs:eleven_v4";
const GEMINI: &str = "gemini:gemini-3.8-flash-tts";
const AZURE: &str = "azure:MAI-Voice-2.1-Flash";

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-llm-voz-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn abrir(dir: &Path, limite: usize) -> Arc<Voz> {
    Voz::abrir_com_cache(
        dir,
        Arc::new(Online::abrir(dir)),
        Arc::new(Registro::novo(dir.to_path_buf())),
        Arc::new(Desempenho::novo(dir.join("desempenho"))),
        limite,
    )
}

fn rascunho(nome: &str, modelo: &str, online: &[(&str, &str)]) -> Rascunho {
    Rascunho {
        id: String::new(),
        nome: nome.into(),
        idioma: "pt-BR".into(),
        modelo: modelo.into(),
        genero: None,
        faixa: None,
        online: online.iter().map(|(p, v)| (p.to_string(), v.to_string())).collect(),
    }
}

/// Uma voz que existe nos três provedores e, com `local`, no motor falso.
fn criar(v: &Voz, local: &str) -> VozSalva {
    v.vozes.gravar(rascunho("Lucy", local, &[("elevenlabs", "vozE"), ("gemini", "Leda"), ("azure", "pt-BR-Luana")])).unwrap()
}

/// Com o aceite, as chaves e a URL dos provedores falsos.
fn liberar(v: &Voz, srv: &Servidor) {
    v.online.aceitar(VERSAO_TEXTO, "teste").unwrap();
    for (chave, url) in [("elevenlabs", "elevenlabs"), ("google", "gemini"), ("azure", "azure")] {
        v.online.gravar_chave(chave, CHAVE).unwrap();
        v.online.gravar_url(url, &srv.url).unwrap();
    }
}

fn sobre(emocao: &str, transcricao: &str) -> NovaReferencia {
    NovaReferencia { emocao: emocao.into(), transcricao: transcricao.into(), origem: "gravada para o teste".into(), licenca: "CC0".into(), autorizada: true, sintetica: None }
}

fn padrao(modelo: &str, reserva: &str) -> Padrao {
    Padrao { modelo: modelo.into(), reserva: reserva.into() }
}

fn pedido(texto: &str) -> ex::PedidoFalar {
    ex::PedidoFalar { texto: texto.into(), ..Default::default() }
}

fn com(modelo: &str, emocao: &str, intensidade: f32) -> ex::PedidoFalar {
    ex::PedidoFalar { modelo: modelo.into(), emocao: emocao.into(), intensidade, ..pedido(TEXTO) }
}

fn falar(v: &Voz, q: &ex::PedidoFalar, p: &Padrao) -> (Vec<ex::PedacoVoz>, Result<(), Falha>) {
    let mut l = Vec::new();
    let r = v.falar(q, p, "teste", &|| false, &mut |x| l.push(x));
    (l, r)
}

fn pcm(l: &[ex::PedacoVoz]) -> Vec<u8> {
    l.iter().flat_map(|p| p.pcm.clone()).collect()
}

fn audio(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i % 251) as u8).collect()
}

fn sse_gemini(partes: &[&[u8]], fim: &str) -> Resposta {
    let mut ev = vec![r#"{"event_type":"interaction.created","interaction":{"id":"int-1"}}"#.to_string()];
    for p in partes {
        let d = base64::engine::general_purpose::STANDARD.encode(p);
        ev.push(format!(r#"{{"event_type":"step.delta","delta":{{"type":"audio","data":"{d}"}}}}"#));
    }
    if !fim.is_empty() {
        ev.push(fim.to_string());
    }
    Resposta::sse(&ev.iter().map(|e| ("", e.as_str())).collect::<Vec<_>>())
}

const FIM_GEMINI: &str =
    r#"{"event_type":"interaction.completed","interaction":{"status":"completed","usage":{"total_input_tokens":20,"total_output_tokens":100}}}"#;

/// Todo o conteúdo dos arquivos da pasta de dados.
fn disco(dir: &Path) -> String {
    let mut t = String::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            t.push_str(&disco(&p));
        } else {
            t.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
        }
    }
    t
}

// ─── os três provedores ─────────────────────────────────────────────────────────────────────────

#[test]
fn elevenlabs_pede_e_recebe_em_pedacos() {
    let dir = pasta("eleven");
    let srv = Servidor::subir(vec![Resposta::bruta("audio/pcm", audio(48_000)).com_pausa(Duration::from_millis(5))]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    criar(&v, "");
    let (l, r) = falar(&v, &com(ELEVEN, "raiva", 0.2), &Padrao::default());
    r.unwrap();
    assert_eq!(pcm(&l), audio(48_000));
    assert!(l.len() > 2, "chegou de uma vez só: {} pedaços", l.len());
    assert_eq!((l[0].taxa_hz, l[0].modelo.as_str(), l[0].do_cache), (24_000, ELEVEN, false));
    let fim = l.last().unwrap();
    assert!(fim.fim && fim.duracao_ms == 1000 && fim.pcm.is_empty());
    let q = &srv.recebidos()[0];
    assert_eq!(q.caminho, "/v1/text-to-speech/vozE/stream?output_format=pcm_24000");
    assert_eq!(q.cabecalho("xi-api-key"), Some(CHAVE));
    let j = q.json();
    assert_eq!(j["text"], format!("[slightly angry] {TEXTO}"));
    assert_eq!((j["model_id"].as_str(), j["language_code"].as_str(), j["seed"].as_u64()), (Some("eleven_v4"), Some("pt"), Some(u64::from(vozes::SEMENTE))));
    // o que ignora emoção recebe só o texto, e o idioma onde ele é aceito
    falar(&v, &com("elevenlabs:eleven_multilingual_v2", "raiva", 0.9), &Padrao::default()).1.unwrap();
    let j = srv.recebidos()[1].json();
    assert!(j["text"] == TEXTO && j.get("language_code").is_none(), "{j}");
}

#[test]
fn gemini_pede_e_le_o_fluxo() {
    let dir = pasta("gemini");
    let a = audio(9_601); // ímpar: um valor de 16 bits partido entre dois eventos
    let srv = Servidor::subir(vec![sse_gemini(&[&a[..4_801], &a[4_801..], &[7]], FIM_GEMINI)]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    criar(&v, "");
    let (l, r) = falar(&v, &com(GEMINI, "triste", 0.0), &Padrao::default());
    r.unwrap();
    assert_eq!(pcm(&l), [a, vec![7]].concat());
    assert!(l.iter().all(|p| p.pcm.len() % 2 == 0));
    let q = &srv.recebidos()[0];
    assert_eq!((q.caminho.as_str(), q.cabecalho("x-goog-api-key")), ("/interactions", Some(CHAVE)));
    let j = q.json();
    assert_eq!((j["stream"].as_bool(), j["store"].as_bool()), (Some(true), Some(false)));
    assert_eq!(j["generation_config"]["speech_config"][0]["voice"], "Leda");
    let parte = &j["input"][0]["content"][0];
    assert_eq!(parte["text"], TEXTO);
    let estilo = parte["annotations"][0]["style"].as_str().unwrap();
    assert!(estilo.contains("Brazilian Portuguese") && estilo.contains("sad"), "{estilo}");
    // tokens e custo vêm do provedor
    let o = v.desempenho.listar(0, 10)[0].online.clone().unwrap();
    assert_eq!((o.tokens_entrada, o.tokens_saida, o.id_no_provedor.as_deref()), (Some(20), Some(100), Some("int-1")));
    assert!(o.custo_usd.is_some_and(|c| c > 0.0) && o.custo_origem == "estimado");
}

#[test]
fn azure_pede_em_ssml_e_escapa_o_texto() {
    let dir = pasta("azure");
    let srv = Servidor::subir(vec![Resposta::bruta("audio/basic", audio(4_800))]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    criar(&v, "");
    let q = ex::PedidoFalar { texto: "Fogo & <gelo>\u{7}".into(), modelo: AZURE.into(), emocao: "sussurro".into(), ..Default::default() };
    falar(&v, &q, &Padrao::default()).1.unwrap();
    let r = &srv.recebidos()[0];
    assert_eq!(r.caminho, "/cognitiveservices/v1");
    assert_eq!(r.cabecalho("ocp-apim-subscription-key"), Some(CHAVE));
    assert_eq!(r.cabecalho("content-type"), Some("application/ssml+xml"));
    assert_eq!(r.cabecalho("x-microsoft-outputformat"), Some("raw-24khz-16bit-mono-pcm"));
    assert!(r.corpo.contains(r#"<voice name="pt-BR-Luana:MAI-Voice-2.1-Flash"><mstts:express-as style="whispering">Fogo &amp; &lt;gelo&gt;</mstts:express-as></voice>"#), "{}", r.corpo);
}

#[test]
fn precos() {
    let p = |id| provedores::provedor(id).unwrap();
    let perto = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} != {b}");
    perto(provedores::custo(p("elevenlabs"), "eleven_v4", 500, None, 0), 0.04);
    let t = Some((1_000_000, 1_000_000));
    perto(provedores::custo(p("gemini"), "gemini-3.8-flash-tts", 1, t, 1_798_761_599_999), 9.5);
    perto(provedores::custo(p("gemini"), "gemini-3.8-flash-tts", 1, t, 1_798_761_600_000), 19.0);
    assert_eq!(provedores::custo(p("azure"), "MAI-Voice-2.1", 500, None, 0), None);
}

#[test]
fn lista_as_vozes_do_provedor_sem_gerar_nada() {
    let dir = pasta("lista");
    let srv = Servidor::subir(vec![Resposta::json(
        200,
        r#"[{"ShortName":"pt-BR-Luana:MAI-Voice-2.1","Locale":"pt-BR","Gender":"Female"},{"ShortName":"pt-BR-Luana:MAI-Voice-2.1-Flash","Locale":"pt-BR"},
            {"ShortName":"pt-BR-Outra","Locale":"pt-BR"},{"ShortName":"pt-PT-X:MAI-Voice-2.1","Locale":"pt-PT"}]"#,
    )]);
    let v = abrir(&dir, MAX_CACHE);
    assert_eq!(v.listar_do_provedor("azure", "").unwrap_err().codigo, ex::CodigoErro::ConsentimentoOnline);
    assert!(srv.recebidos().is_empty());
    liberar(&v, &srv);
    let ids: Vec<String> = v.listar_do_provedor("azure", "").unwrap().into_iter().map(|x| x.id).collect();
    assert_eq!(ids, ["pt-BR-Luana"]);
    srv.trocar(vec![Resposta::json(200, r#"{"voices":[{"voice_id":"abc","name":"Bia","labels":{"accent":"brazilian"}},{"voice_id":"ruim/id","name":"x"}]}"#)]);
    let l = v.listar_do_provedor("elevenlabs", "pt-BR").unwrap();
    assert_eq!((l.len(), l[0].id.as_str(), l[0].descricao.as_str()), (1, "abc", "brazilian"));
    assert!(v.listar_do_provedor("elevenlabs", "pt&x=1").is_err());
}

// ─── o aceite e a privacidade ───────────────────────────────────────────────────────────────────

#[test]
fn sem_aceite_ou_sem_chave_nada_sai() {
    let dir = pasta("aceite");
    let srv = Servidor::subir(vec![Resposta::bruta("audio/pcm", audio(4_800))]);
    let v = abrir(&dir, MAX_CACHE);
    criar(&v, "");
    v.online.gravar_url("elevenlabs", &srv.url).unwrap();
    let p = padrao(ELEVEN, "");
    let (l, r) = falar(&v, &pedido(TEXTO), &p);
    assert_eq!((l.len(), r.unwrap_err().codigo), (0, ex::CodigoErro::ConsentimentoOnline));
    assert_eq!(v.desempenho.listar(0, 10)[0].resultado, "sem_aceite");
    v.online.aceitar(VERSAO_TEXTO, "teste").unwrap();
    let f = falar(&v, &pedido(TEXTO), &p).1.unwrap_err();
    assert!(f.motivo == "voz_indisponivel" && f.mensagem.contains("sem chave"), "{f:?}");
    assert!(!v.estado(&p).disponivel);
    assert!(srv.recebidos().is_empty());
    // com o aceite retirado, nem o que está na memória toca
    v.online.gravar_chave("elevenlabs", CHAVE).unwrap();
    falar(&v, &pedido(TEXTO), &p).1.unwrap();
    assert!(v.estado(&p).disponivel);
    v.online.revogar().unwrap();
    assert_eq!(falar(&v, &pedido(TEXTO), &p).1.unwrap_err().codigo, ex::CodigoErro::ConsentimentoOnline);
    assert_eq!(srv.recebidos().len(), 1);
}

#[test]
fn revogar_no_meio_da_fala_para_a_fala() {
    let dir = pasta("revogar");
    let srv = Servidor::subir(vec![Resposta::bruta("audio/pcm", audio(480_000)).com_pausa(Duration::from_millis(20))]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    criar(&v, "");
    let mut bytes = 0;
    let r = v.falar(&pedido(TEXTO), &padrao(ELEVEN, GEMINI), "teste", &|| false, &mut |p| {
        if bytes == 0 {
            v.online.revogar().unwrap();
        }
        bytes += p.pcm.len();
    });
    assert_eq!(r.unwrap_err().codigo, ex::CodigoErro::ConsentimentoOnline);
    assert!(bytes > 0 && bytes < 240_000, "{bytes}");
    assert_eq!(srv.recebidos().len(), 1, "a reserva não entra no meio");
}

#[test]
fn o_texto_da_fala_nunca_fica_guardado() {
    let dir = pasta("privado");
    // o provedor repete a fala no erro
    let eco = format!(r#"{{"detail":{{"code":"bad","message":"cannot say: {TEXTO}"}}}}"#);
    let srv = Servidor::subir(vec![Resposta::json(400, &eco), Resposta::bruta("audio/pcm", audio(4_800))]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    criar(&v, "");
    let f = falar(&v, &com(ELEVEN, "", 0.0), &Padrao::default()).1.unwrap_err();
    assert!(!f.mensagem.contains("raposa") && !f.mensagem.is_empty(), "{f:?}");
    falar(&v, &com(ELEVEN, "", 0.0), &Padrao::default()).1.unwrap();
    let c = v.online.chamadas.listar(10);
    assert_eq!(c.len(), 2);
    assert!(c.iter().all(|x| x.tipo == "voz"));
    let memoria = format!("{}{}{}", serde_json::to_string(&c).unwrap(), serde_json::to_string(&v.desempenho.listar(0, 10)).unwrap(), serde_json::to_string(&v.registro.historico(0).0).unwrap());
    let tudo = memoria + &disco(&dir);
    for proibido in ["raposa", "debaixo da ponte", CHAVE] {
        assert!(!tudo.contains(proibido), "\"{proibido}\" ficou guardado");
    }
    assert!(tudo.contains(r#""tipo":"voz""#), "a fala deveria aparecer no registro, só com números");
}

#[test]
fn a_mensagem_de_erro_perde_a_fala() {
    assert_eq!(sem_a_fala("voz inexistente (404)", TEXTO), "voz inexistente (404)");
    assert_eq!(sem_a_fala("recusado (400) — bad text: a RAPOSA azul, guardou", TEXTO), "recusado (400)");
    assert_eq!(sem_a_fala("a raposa azul", TEXTO), "o provedor recusou a fala");
    assert_eq!(sem_a_fala("recusado — invalid: socorro", "Socorro!"), "recusado");
}

// ─── a reserva ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_reserva_fala_a_frase_inteira_quando_o_principal_falha_antes() {
    let dir = pasta("reserva");
    let srv = Servidor::subir(vec![Resposta::json(500, "{}")]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    criar(&v, "falso");
    let p = padrao(ELEVEN, "falso");
    let (l, r) = falar(&v, &pedido(TEXTO), &p);
    r.unwrap();
    assert_eq!((l[0].modelo.as_str(), l[0].taxa_hz, pcm(&l).len()), ("falso", 16_000, 12_800));
    // quem escolheu o modelo não recebe outro
    assert!(falar(&v, &com(ELEVEN, "", 0.0), &p).1.is_err());
    assert_eq!(m.chamadas.load(Ordering::Relaxed), 1);
    // o principal que não está pronto também passa a vez
    v.online.revogar().unwrap();
    assert_eq!(v.em_uso(&p).unwrap(), "falso");
    falar(&v, &pedido("Outra frase."), &p).1.unwrap();
}

#[test]
fn a_reserva_nunca_entra_no_meio_da_fala() {
    let dir = pasta("meio");
    let a = audio(4_800);
    let erro = r#"{"event_type":"error","error":{"message":"overloaded"}}"#;
    let srv = Servidor::subir(vec![sse_gemini(&[&a], erro), sse_gemini(&[&a], "")]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    criar(&v, "falso");
    for esperado in ["overloaded", "cortada"] {
        let (l, r) = falar(&v, &pedido(TEXTO), &padrao(GEMINI, "falso"));
        let f = r.unwrap_err();
        assert!(f.mensagem.contains(esperado), "{f:?}");
        assert!(pcm(&l) == a && !l.iter().any(|p| p.fim));
    }
    assert_eq!(m.chamadas.load(Ordering::Relaxed), 0);
    // nem o motor local que falha no meio passa a vez
    let quebra = Arc::new(MotorFalso { falha_em: Some(2), ..MotorFalso::novo("quebra") });
    v.encaixar(quebra);
    let voz = v.vozes.achar("").unwrap();
    v.vozes.guardar_referencia(&voz.id, &wav(16_000, &vec![1; 96_000]), &sobre("neutra", "oi")).unwrap();
    let (l, r) = falar(&v, &pedido(TEXTO), &padrao("quebra", "falso"));
    assert!(r.is_err() && pcm(&l).len() == 6_400);
    assert_eq!(m.chamadas.load(Ordering::Relaxed), 0);
}

#[test]
fn a_reserva_nao_fala_com_a_voz_de_outra_personagem() {
    let dir = pasta("personagem");
    let srv = Servidor::subir(vec![Resposta::json(500, "{}")]);
    let v = abrir(&dir, MAX_CACHE);
    liberar(&v, &srv);
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    v.vozes.gravar(rascunho("Só na ElevenLabs", ELEVEN, &[("elevenlabs", "vozE")])).unwrap();
    for reserva in ["falso", GEMINI] {
        assert!(falar(&v, &pedido(TEXTO), &padrao(ELEVEN, reserva)).1.is_err());
    }
    assert_eq!(m.chamadas.load(Ordering::Relaxed), 0);
    assert!(srv.recebidos().iter().all(|r| r.caminho.contains("vozE")));
}

// ─── cancelar, cache e o motor local ────────────────────────────────────────────────────────────

#[test]
fn cancelar_para_a_geracao() {
    let dir = pasta("cancelar");
    let v = abrir(&dir, MAX_CACHE);
    let m = Arc::new(MotorFalso { pedacos: 100, pausa: Duration::from_millis(2), ..MotorFalso::novo("falso") });
    v.encaixar(m.clone());
    v.vozes.gravar(rascunho("Lucy", "falso", &[])).unwrap();
    let n = AtomicUsize::new(0);
    let r = v.falar(&pedido(TEXTO), &padrao("falso", ""), "teste", &|| n.load(Ordering::Relaxed) >= 3, &mut |_| {
        n.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(r.unwrap_err().codigo, ex::CodigoErro::Cancelado);
    assert_eq!(m.entregues.load(Ordering::Relaxed), 3);
    assert_eq!(v.desempenho.listar(0, 1)[0].resultado, "cancelada");
    // a fala pela metade não vira cache
    let (l, r) = falar(&v, &pedido(TEXTO), &padrao("falso", ""));
    assert!(r.is_ok() && !l[0].do_cache);
}

#[test]
fn a_fala_repetida_vem_da_memoria_ate_a_voz_mudar() {
    let dir = pasta("cache");
    let v = abrir(&dir, MAX_CACHE);
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    let voz = v.vozes.gravar(rascunho("Lucy", "falso", &[])).unwrap();
    let vezes = || m.chamadas.load(Ordering::Relaxed);
    let p = Padrao::default(); // sem padrão, vale o modelo da voz
    let a = falar(&v, &pedido(TEXTO), &p).0;
    let b = falar(&v, &pedido(&format!("  {TEXTO} ")), &p).0;
    assert!(!a[0].do_cache && b[0].do_cache && pcm(&a) == pcm(&b) && b.last().unwrap().fim);
    assert_eq!((b[0].taxa_hz, vezes()), (16_000, 1));
    // outra emoção e outra intensidade são outras falas
    falar(&v, &com("", "alegre", 0.3), &p).1.unwrap();
    falar(&v, &com("", "alegre", 0.8), &p).1.unwrap();
    assert_eq!(vezes(), 3);
    v.vozes.gravar(Rascunho { id: voz.id, ..rascunho("Lucy 2", "falso", &[]) }).unwrap();
    assert!(!falar(&v, &pedido(TEXTO), &p).0[0].do_cache);
}

#[test]
fn o_cache_respeita_o_limite() {
    let dir = pasta("limite");
    let v = abrir(&dir, 2 * 12_800);
    v.encaixar(Arc::new(MotorFalso::novo("falso")));
    v.vozes.gravar(rascunho("Lucy", "falso", &[])).unwrap();
    let p = Padrao::default();
    let do_cache = |t: &str| falar(&v, &pedido(t), &p).0[0].do_cache;
    assert!(!do_cache("um") && !do_cache("dois") && do_cache("um"));
    assert!(!do_cache("três")); // sai o "dois", o menos usado
    assert!(do_cache("um") && !do_cache("dois"));
    assert!(v.cache.lock().unwrap().bytes <= 2 * 12_800);
}

#[test]
fn o_motor_local_recebe_a_referencia_certa() {
    let dir = pasta("referencia");
    let v = abrir(&dir, 0);
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    let voz = v.vozes.gravar(rascunho("Lucy", "falso", &[])).unwrap();
    let p = padrao("falso", "");
    falar(&v, &com("", "medo", 0.0), &p).1.unwrap();
    // sem gravação de medo, vão as neutras; com ela, só as de medo, todas
    for (emocao, vezes) in [("neutra", 1), ("medo", 2)] {
        for _ in 0..vezes {
            v.vozes.guardar_referencia(&voz.id, &wav(16_000, &vec![1; 96_000]), &sobre(emocao, "oi")).unwrap();
        }
        falar(&v, &com("", "medo", 0.7), &p).1.unwrap();
    }
    assert_eq!(*m.recebidos.lock().unwrap(), [(TEXTO.to_string(), "medo", INTENSIDADE_PADRAO, 0), (TEXTO.to_string(), "medo", 0.7, 1), (TEXTO.to_string(), "medo", 0.7, 2)]);
    m.pronto.store(false, Ordering::Relaxed);
    let e = v.estado(&p);
    assert!(!e.disponivel && e.motivo.contains("não foi baixado"), "{e:?}");
}

#[test]
fn o_padrao_pode_ser_um_nivel() {
    let gb = 1 << 30;
    crate::nivel::MAQUINA_DE_TESTE.set(Some(crate::nivel::Maquina { ram_total: 32 * gb, ram_livre: 20 * gb, commit_livre: 40 * gb, ..Default::default() }));
    let dir = pasta("nivel");
    let v = abrir(&dir, 0);
    let motor = |nome, ram| Arc::new(MotorFalso { uso: Uso { vram: 0, ram, medido: true }, ..MotorFalso::novo(nome) });
    v.vozes.gravar(rascunho("Lucy", "pequeno", &[])).unwrap();
    let auto = padrao("@automatico", "");
    let f = v.em_uso(&auto).unwrap_err();
    assert!(f.motivo == "voz_indisponivel" && f.mensagem.contains("cabe"), "{f:?}");
    let pequeno = motor("pequeno", 1 << 20);
    v.encaixar(pequeno.clone());
    v.encaixar(motor("gigante", 1 << 50)); // não cabe em máquina nenhuma
    assert_eq!(v.em_uso(&auto).unwrap(), "pequeno");
    assert_eq!(v.em_uso(&padrao("@baixo", "")).unwrap(), "pequeno");
    assert!(v.em_uso(&padrao("@alto", "")).unwrap_err().mensagem.contains("nível alto"));
    // o nível vazio passa a vez para a reserva
    let l = falar(&v, &pedido(TEXTO), &padrao("@alto", "pequeno")).0;
    assert_eq!(l[0].modelo, "pequeno");
    pequeno.pronto.store(false, Ordering::Relaxed);
    assert!(v.em_uso(&auto).is_err());
    let usos: Vec<(String, String)> = v.modelos().into_iter().filter_map(|(m, _)| m.uso).map(|u| (u.nivel, u.cabe)).collect();
    assert_eq!(usos, [("baixo".into(), "agora".into()), (String::new(), "nao".into())]);
}

#[test]
fn recusa_pedidos_invalidos() {
    let dir = pasta("invalidos");
    let v = abrir(&dir, MAX_CACHE);
    let p = padrao("falso", "");
    let codigo = |q: &ex::PedidoFalar| falar(&v, q, &p).1.unwrap_err().codigo;
    assert_eq!(codigo(&pedido(TEXTO)), ex::CodigoErro::ModeloIndisponivel); // nenhuma voz
    let m = Arc::new(MotorFalso::novo("falso"));
    v.encaixar(m.clone());
    v.vozes.gravar(rascunho("Lucy", "falso", &[])).unwrap();
    for q in [pedido("  "), pedido(&"á".repeat(MAX_CARACTERES + 1)), com("", "eufórica", 0.5), com("", "", 1.5), com("", "", f32::NAN)] {
        assert_eq!(codigo(&q), ex::CodigoErro::PedidoInvalido, "{q:?}");
    }
    assert_eq!(codigo(&ex::PedidoFalar { voz: "outra".into(), ..pedido(TEXTO) }), ex::CodigoErro::ModeloIndisponivel);
    assert_eq!(m.chamadas.load(Ordering::Relaxed), 0);
    falar(&v, &pedido(&"á".repeat(MAX_CARACTERES)), &p).1.unwrap();
}

// ─── as vozes salvas ────────────────────────────────────────────────────────────────────────────

#[test]
fn vozes_ficam_no_disco_e_a_primeira_e_a_padrao() {
    let dir = pasta("vozes");
    let v = Vozes::abrir(&dir);
    let a = v.gravar(rascunho("Lucy", ELEVEN, &[("elevenlabs", "x1")])).unwrap();
    let b = v.gravar(rascunho("Bruno", "", &[])).unwrap();
    assert_eq!(v.padrao(), a.id);
    v.escolher(&b.id).unwrap();
    let a = v.escolher_semente(&a.id, "voxcpm2", "raiva", 77).unwrap();
    assert!(v.escolher_semente(&a.id, "voxcpm2", "fúria", 1).is_err());
    let sementes = a.sementes.clone();
    let a = v.gravar(Rascunho { id: a.id, ..rascunho("Lucy Nova", ELEVEN, &[("elevenlabs", "x2")]) }).unwrap();
    assert_eq!(a.sementes, sementes, "a tomada escolhida fica");
    let s = |m, e| a.semente(m, e);
    assert_eq!((s("voxcpm2", Emocao::Raiva), s("voxcpm2", Emocao::Neutra), s("voxcpm2-leve", Emocao::Raiva)), (77, 20, vozes::SEMENTE), "cada modelo tem a sua");
    let v = Vozes::abrir(&dir);
    assert_eq!(v.listar().iter().map(|x| x.nome.as_str()).collect::<Vec<_>>(), ["Bruno", "Lucy Nova"]);
    assert_eq!((v.padrao(), v.achar(&a.id).unwrap().online["elevenlabs"].clone()), (b.id.clone(), "x2".to_string()));
    v.apagar(&b.id).unwrap();
    assert!(v.padrao().is_empty() && !dir.join("vozes").join(&b.id).exists());
    for ruim in [rascunho(" ", "", &[]), rascunho("x", ELEVEN, &[]), rascunho("x", "", &[("elevenlabs", "../a")]), rascunho("x", "", &[("outro", "a")]), rascunho("x", "nada:x", &[])] {
        assert!(v.gravar(ruim).is_err());
    }
    assert!(v.gravar(Rascunho { id: "..".into(), ..rascunho("x", "", &[]) }).is_err());
    assert_eq!(std::fs::read_dir(dir.join("vozes")).unwrap().flatten().filter(|e| e.path().is_dir()).count(), 1, "sobrou pasta");
}

#[test]
fn a_procedencia_junta_as_gravacoes_e_fica_do_lado_que_restringe() {
    let dir = pasta("procedencia");
    let v = Vozes::abrir(&dir);
    let id = v.gravar(rascunho("Lucy", "", &[("elevenlabs", "x")])).unwrap().id;
    let de = || Vozes::abrir(&dir).achar(&id).unwrap().procedencia();
    // só no provedor: ninguém declarou nada
    assert_eq!(de(), vozes::Procedencia::default());
    let bom = wav(24_000, &audio(3 * 48_000));
    let por = |emocao: &str, origem: &str, licenca: &str, sintetica| v.guardar_referencia(&id, &bom, &NovaReferencia { origem: origem.into(), licenca: licenca.into(), sintetica, ..sobre(emocao, "Oi.") }).unwrap();
    por("raiva", "Ana", "CC0", Some(true));
    por("medo", "Ana", "CC BY 4.0", Some(true));
    let p = de();
    // sem repetir, na ordem das emoções
    assert_eq!((p.origem.as_str(), p.licenca.lines().count(), p.autorizada, p.sintetica), ("Ana", 2, true, Some(true)));
    por("triste", "Bruno\nestúdio", "CC0", None);
    let p = de();
    assert_eq!((p.origem.lines().collect::<Vec<_>>(), p.sintetica), (vec!["Ana", "Bruno estúdio"], None), "uma sem dizer: não se sabe");
    por("triste", "Bruno", "CC0", Some(false));
    assert_eq!(de().sintetica, Some(false), "uma de alguém real");
    // um voz.json de antes, sem a declaração
    let antiga: vozes::Voz = serde_json::from_str(r#"{"id":"a","referencias":{"neutra":[{"id":"1","origem":"x","licenca":"y"}]}}"#).unwrap();
    let p = antiga.procedencia();
    assert_eq!((p.origem.as_str(), p.autorizada, p.sintetica), ("x", false, None));
}

#[test]
fn a_referencia_exige_autorizacao_origem_e_duracao() {
    let dir = pasta("refs");
    let v = Vozes::abrir(&dir);
    let id = v.gravar(rascunho("Lucy", "", &[])).unwrap().id;
    let bom = wav(24_000, &audio(3 * 48_000));
    let r = sobre("raiva", " Sai daqui! ");
    let sem_autorizar = NovaReferencia { autorizada: false, ..r.clone() };
    assert!(v.guardar_referencia(&id, &bom, &sem_autorizar).unwrap_err().contains("autorização"));
    for ruim in [NovaReferencia { origem: " ".into(), ..r.clone() }, NovaReferencia { licenca: "".into(), ..r.clone() }, sobre("raiva", ""), sobre("fúria", "a")] {
        assert!(v.guardar_referencia(&id, &bom, &ruim).is_err(), "{ruim:?}");
    }
    assert!(v.guardar_referencia(&id, &wav(24_000, &audio(48_000)), &r).is_err()); // 1 s
    assert!(v.guardar_referencia(&id, b"nada", &r).is_err());
    let wavs = || std::fs::read_dir(dir.join("vozes").join(&id)).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "wav")).count();
    assert_eq!(wavs(), 0);
    v.guardar_referencia(&id, &bom, &r).unwrap();
    v.guardar_referencia(&id, &bom, &sobre("raiva", "Some da minha frente!")).unwrap();
    // fica no disco, com tudo o que foi dito
    let x = Vozes::abrir(&dir).achar(&id).unwrap();
    let l = &x.referencias[&Emocao::Raiva];
    assert_eq!((l.len(), wavs(), l[0].duracao_ms), (2, 2, 3000));
    assert_eq!((l[0].transcricao.as_str(), l[0].origem.as_str(), l[0].licenca.as_str()), ("Sai daqui!", "gravada para o teste", "CC0"));
    assert_eq!(vozes::emocoes_com_referencia(&x), ["raiva"]);
    assert!(v.referencia(&id, &l[0].id).unwrap().exists() && v.referencia(&id, "outra").is_none());
    assert!(v.apagar_referencia(&id, "outra").is_err());
    assert_eq!(v.apagar_referencia(&id, &l[0].id).unwrap().referencias[&Emocao::Raiva].len(), 1);
    assert!(v.apagar_referencia(&id, &l[1].id).unwrap().referencias.is_empty());
    assert_eq!(wavs(), 0);
    for i in 0..10 {
        v.guardar_referencia(&id, &bom, &sobre("medo", &format!("frase {i}"))).unwrap();
    }
    assert!(v.guardar_referencia(&id, &bom, &sobre("medo", "mais uma")).is_err());
    assert_eq!(wavs(), 10);
}
