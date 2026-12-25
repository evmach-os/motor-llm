//! Uma geração online: a sessão vira o pedido do provedor, o fluxo vira deltas (texto e raciocínio), as chamadas
//! de ferramenta saem como no local e o `Fim` traz tokens, tempos e o custo estimado. O executor da instância
//! (`instancia.rs`) chama isto no lugar de `geracao::gerar` — as ferramentas internas, o registro e a fila são os
//! mesmos do local.

use super::chamadas::{self, Chamada, Conteudo, EventoFluxo, FerramentaChamada, Marco, Medidas};
use super::formato::{self, Ev, Leitor, Opcoes, Uso};
use super::http::{self, ErroOnline, Proxima, Requisicao, Sse};
use super::provedores::Familia;
use super::{Alvo, Online, segredos};
use crate::config::NivelDetalhe;
use crate::geracao::{Emissor, PedidoGeracao, Resultado, ms, resolver};
use crate::registro::{Registro, agora_ms};
use crate::saida::Falha;
use crate::sessao::{Mensagem, Sessao};
use protocolo::externo as ex;
use protocolo::v1;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Corta a resposta no primeiro texto de parada, segurando o fim que ainda pode virar um (para os provedores que
/// não aceitam `stop`, e como garantia nos outros).
pub struct Parada {
    textos: Vec<String>,
    pendente: String,
    pub parou: bool,
}

impl Parada {
    pub fn nova(textos: &[String]) -> Self {
        Self { textos: textos.iter().filter(|t| !t.is_empty()).cloned().collect(), pendente: String::new(), parou: false }
    }

    /// O texto que já pode sair.
    pub fn empurrar(&mut self, t: &str) -> String {
        if self.parou {
            return String::new();
        }
        if self.textos.is_empty() {
            return t.to_string();
        }
        self.pendente.push_str(t);
        if let Some(i) = self.textos.iter().filter_map(|s| self.pendente.find(s.as_str())).min() {
            self.parou = true;
            let sai = self.pendente[..i].to_string();
            self.pendente.clear();
            return sai;
        }
        // segura o maior fim do pendente que é começo de algum texto de parada
        let mut segura = 0;
        for s in &self.textos {
            for n in (1..s.len().min(self.pendente.len() + 1)).rev() {
                if self.pendente.is_char_boundary(self.pendente.len() - n) && s.is_char_boundary(n) && self.pendente.ends_with(&s[..n]) {
                    segura = segura.max(n);
                    break;
                }
            }
        }
        let corte = self.pendente.len() - segura;
        self.pendente.drain(..corte).collect()
    }

    pub fn terminar(&mut self) -> String {
        std::mem::take(&mut self.pendente)
    }
}

/// O JSON de uma resposta que deveria ser só JSON (tira cercas ``` e texto em volta). `None` = não há JSON válido.
pub fn extrair_json(t: &str) -> Option<String> {
    let t = t.trim();
    if serde_json::from_str::<Value>(t).is_ok() {
        return Some(t.to_string());
    }
    let sem_cerca = t.trim_start_matches("```json").trim_start_matches("```").trim_end_matches("```").trim();
    if serde_json::from_str::<Value>(sem_cerca).is_ok() {
        return Some(sem_cerca.to_string());
    }
    let ini = t.find(['{', '['])?;
    let fim = t.rfind(['}', ']'])?;
    (fim > ini).then(|| t[ini..=fim].to_string()).filter(|j| serde_json::from_str::<Value>(j).is_ok())
}

fn informado(n: Option<u32>) -> String {
    n.map_or("não informado".into(), |n| format!("{n} tokens"))
}

/// Um evento do fluxo na depuração: o primeiro entra na linha do tempo; todos, no conteúdo (até o limite).
fn anotar_evento(rastro: &mut Rastro, quando: f64, evento: &str, dado: &str) {
    if rastro.c.linha_do_tempo.is_empty() {
        rastro.c.linha_do_tempo.push(Marco { nome: "primeiro evento do fluxo".into(), ms: quando });
    }
    if !rastro.conteudo {
        return;
    }
    if rastro.k.eventos.len() < chamadas::MAX_EVENTOS {
        rastro.k.eventos.push(EventoFluxo { ms: quando, evento: evento.into(), dado: dado.into() });
    } else {
        rastro.k.eventos_cortados += 1;
    }
}

fn estimar_tokens(chars: usize) -> u32 {
    (chars / 4).max(1) as u32
}

struct ChamadaBruta {
    id: Option<String>,
    nome: String,
    args: String,
}

/// O que a chamada vai juntando para a depuração (`chamadas.rs`), dê certo ou não.
#[derive(Default)]
struct Rastro {
    c: Chamada,
    k: Conteudo,
    /// guarda o conteúdo (a opção está ligada)
    conteudo: bool,
    uso: Uso,
    /// ms desde o começo da chamada
    primeiro_ms: Option<f64>,
    fim_ms: Option<f64>,
}

/// Gera a resposta da sessão (que já tem a mensagem nova) no provedor do modelo `nome`, e grava a chamada.
pub fn gerar(
    online: &Online,
    reg: &Registro,
    nome: &str,
    s: &mut Sessao,
    p: &PedidoGeracao,
    detalhe_padrao: NivelDetalhe,
) -> Result<Resultado, Falha> {
    let inicio = Instant::now();
    let mut rastro = Rastro { conteudo: online.chamadas.guarda_conteudo(), ..Default::default() };
    rastro.c = Chamada {
        id: chamadas::novo_id(),
        pedido_id: p.id.clone(),
        sessao: if s.avulsa { String::new() } else { s.id.clone() },
        origem: p.origem.clone(),
        tipo: "conversa".into(),
        inicio_unix_ms: agora_ms() as u64,
        metodo: "POST".into(),
        medidas: Medidas { modelo_pedido: nome.to_string(), chamadas: 1, ..Default::default() },
        ..Default::default()
    };
    let r = gerar_medindo(online, reg, nome, s, p, detalhe_padrao, inicio, &mut rastro);
    let medidas = fechar(online, nome, rastro, &r, ms(inicio.elapsed()));
    r.map(|mut r| {
        if let Some(m) = r.fim.metricas.as_mut() {
            m.online = Some(medidas.para_ex());
        }
        r
    })
}

/// Termina o registro da chamada: resultado, medidas (só o que foi informado), linha do tempo — e grava.
fn fechar(online: &Online, nome: &str, rastro: Rastro, r: &Result<Resultado, Falha>, total: f64) -> Medidas {
    let Rastro { mut c, k, conteudo, uso, primeiro_ms, fim_ms } = rastro;
    match r {
        Ok(r) => c.fim = r.fim.motivo.clone(),
        Err(f) => {
            c.motivo = if f.codigo == ex::CodigoErro::Cancelado { "cancelado".into() } else { f.motivo.clone() };
            if c.motivo.is_empty() {
                c.motivo = "erro".into();
            }
            c.erro = f.mensagem.clone();
        }
    }
    c.resultado = chamadas::resultado_do_motivo(&c.motivo).into();
    let fim = fim_ms.unwrap_or(total);
    let boa = c.tentativas.last().cloned().unwrap_or_default();
    let m = &mut c.medidas;
    (m.tokens_entrada, m.tokens_saida, m.tokens_cache) = (uso.entrada, uso.saida, uso.cache);
    (m.tokens_cache_escrita, m.tokens_raciocinio) = (uso.cache_escrita, uso.raciocinio);
    m.total_ms = fim;
    m.ttft_ms = primeiro_ms;
    m.repeticoes = c.tentativas.len().saturating_sub(1) as u32;
    m.status_http = boa.status;
    m.id_no_provedor = chamadas::id_no_provedor(&boa.cabecalhos);
    m.limites = chamadas::limites(&boa.cabecalhos);
    // o raciocínio que não veio no fluxo aconteceu antes do 1º token: não conta na velocidade
    let escondido = if k.pensamento.is_empty() { uso.raciocinio.unwrap_or(0) } else { 0 };
    m.tokens_por_segundo = match (uso.saida, primeiro_ms) {
        // resposta que chegou de uma vez só não tem velocidade para medir
        (Some(n), Some(p)) if n > escondido && fim - p >= 1.0 => Some(f64::from(n - escondido) / ((fim - p) / 1000.0)),
        _ => None,
    };
    (m.custo_usd, m.custo_origem) = match (uso.custo, uso.entrada, uso.saida) {
        (Some(v), _, _) => (Some(v), "informado".into()),
        (None, Some(e), Some(s)) => match super::separar(nome).map(|a| online.preco(&a)) {
            // pela tabela, sem o desconto do cache: por isso "estimado"
            Ok((pe, ps)) if pe > 0.0 || ps > 0.0 => (Some((f64::from(e) * pe + f64::from(s) * ps) / 1e6), "estimado".into()),
            _ => (None, String::new()),
        },
        _ => (None, String::new()),
    };
    let mut linha = vec![Marco { nome: "começo".into(), ms: 0.0 }];
    for t in &c.tentativas {
        let n = if c.tentativas.len() > 1 { format!(" (tentativa {})", t.numero) } else { String::new() };
        let mut ate = t.inicio_ms;
        for (nome, d) in [("DNS resolvido", t.dns_ms), ("conexão TCP aberta", t.tcp_ms), ("TLS pronto", t.tls_ms)] {
            if let Some(d) = d {
                ate += d;
                linha.push(Marco { nome: format!("{nome}{n}"), ms: ate });
            }
        }
        for (nome, x) in [("pedido enviado", t.enviado_ms), ("resposta começou (cabeçalhos)", t.resposta_ms)] {
            if let Some(x) = x {
                linha.push(Marco { nome: format!("{nome}{n}"), ms: x });
            }
        }
        if !t.motivo.is_empty() {
            linha.push(Marco { nome: format!("falhou: {}{n}", t.motivo), ms: t.fim_ms });
        }
    }
    if let Some(x) = c.linha_do_tempo.first() {
        linha.push(x.clone()); // o primeiro evento do fluxo
    }
    if let Some(x) = primeiro_ms {
        linha.push(Marco { nome: "primeiro token".into(), ms: x });
    }
    linha.push(Marco { nome: "fim".into(), ms: fim });
    linha.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    c.linha_do_tempo = linha;
    online.chamadas.guardar(c, conteudo.then_some(k)).medidas
}

#[allow(clippy::too_many_arguments)]
fn gerar_medindo(
    online: &Online,
    reg: &Registro,
    nome: &str,
    s: &mut Sessao,
    p: &PedidoGeracao,
    detalhe_padrao: NivelDetalhe,
    inicio: Instant,
    rastro: &mut Rastro,
) -> Result<Resultado, Falha> {
    let espera_fila = inicio.duration_since(p.chegada);
    // o consentimento e a chave são conferidos a CADA pedido: revogar vale na hora, até no meio de uma sessão
    let (alvo, chave) = online.exigir(nome)?;
    let prov = alvo.provedor;
    rastro.c.provedor = prov.id.into();
    let par = resolver(&p.parametros, &s.parametros, detalhe_padrao);
    let esquema = if par.esquema_json.trim().is_empty() {
        None
    } else {
        Some(
            serde_json::from_str::<Value>(&par.esquema_json)
                .map_err(|e| Falha::nova(ex::CodigoErro::EsquemaInvalido, format!("esquema JSON inválido: {e}")))?,
        )
    };
    let oferecidas = s.oferecidas();
    let o = Opcoes {
        system: s.system_efetivo(),
        max_tokens: par.max_tokens,
        pensar: par.pensar,
        temperatura: p.parametros.temperatura.or(s.parametros.temperatura),
        top_p: p.parametros.top_p.or(s.parametros.top_p),
        parar: &par.parar_em,
        esquema: esquema.clone(),
        ferramentas: &oferecidas,
    };
    let corpo = formato::corpo(prov, &alvo.modelo, &s.mensagens, &o);
    let sessao_id = if s.avulsa { String::new() } else { s.id.clone() };
    let mut em = Emissor::novo(reg, &p.id, par.detalhe, p.chegada);
    em.etapa(
        "pedido",
        "recebido",
        format!(
            "modelo {} (online: {}) · sessão {} · {} mensagens · max_tokens {} · pensar {} · fila {:.1} ms",
            alvo.id(),
            prov.nome,
            s.id,
            s.mensagens.len(),
            par.max_tokens,
            par.pensar,
            ms(espera_fila)
        ),
        espera_fila,
    );
    let base = online.url_base(prov);
    let mut imagens = Vec::new();
    let sem_imagens = if em.ativo || rastro.conteudo { chamadas::separar_imagens(&corpo, &mut imagens) } else { Value::Null };
    if em.ativo {
        em.etapa(
            "online",
            &format!("pedido para {} ({})", prov.nome, segredos::url(&base)),
            segredos::mascarar(&serde_json::to_string_pretty(&sem_imagens).unwrap_or_default()),
            Duration::ZERO,
        );
    }
    let mut cabecalhos = Online::cabecalhos(prov, &chave);
    if prov.descarta_raciocinio(&alvo.modelo) {
        cabecalhos.push(("anthropic-beta".into(), "thinking-binding-controls-2026-08-01".into()));
    }
    let req = Requisicao { url: formato::url(prov, &base), cabecalhos, corpo: corpo.to_string() };
    rastro.c.url = segredos::url(&req.url);
    rastro.c.cabecalhos_pedido = segredos::cabecalhos(&req.cabecalhos);
    if rastro.conteudo {
        rastro.k.pedido = sem_imagens;
        rastro.k.imagens = imagens;
    }
    // revogar o consentimento corta também o que está em andamento
    let cancelado = || p.cancelado() || !online.aceito();
    let revogado = || if online.aceito() { None } else { online.exigir_consentimento().err() };
    let t_envio = Instant::now();
    let aberto = http::abrir(&req, &chave, inicio, &cancelado, &mut |mut t| {
        if let Some(d) = t.espera_ms {
            em.etapa("online", "nova tentativa", format!("tentativa {} em {:.1} s: {}", t.numero + 1, d / 1000.0, t.mensagem), Duration::ZERO);
        }
        // o corpo do erro pode repetir trechos do pedido: é conteúdo
        let corpo_erro = std::mem::take(&mut t.corpo_erro);
        if rastro.conteudo && !corpo_erro.is_empty() {
            rastro.k.erros.push(corpo_erro);
        }
        rastro.c.tentativas.push(t);
    });
    let mut fluxo = match aberto {
        Ok(f) => f,
        Err(e) if e.motivo == "cancelado" => {
            return Err(revogado().unwrap_or_else(|| Falha::nova(ex::CodigoErro::Cancelado, "pedido cancelado")));
        }
        Err(e) => return Err(e.falha(prov.nome)),
    };
    em.etapa("online", "resposta começou", format!("{:.0} ms até o provedor responder", ms(t_envio.elapsed())), t_envio.elapsed());

    let mut leitor = Leitor::novo(prov.familia);
    let mut sse = Sse::default();
    let mut parada = Parada::nova(&par.parar_em);
    let (mut resposta, mut pensamento) = (String::new(), String::new());
    let mut chamadas: BTreeMap<usize, ChamadaBruta> = BTreeMap::new();
    let desde = |t: Instant| ms(t.saturating_duration_since(inicio));
    let mut motivo = String::from("fim");
    let mut primeiro: Option<Instant> = None;
    let mut indice = 0u32;
    let mut acabou = false;
    let mut erro: Option<ErroOnline> = None;
    let delta = |texto: String, pens: bool, indice: &mut u32| {
        if texto.is_empty() {
            return;
        }
        p.saida.delta(ex::Delta { pedido_id: p.id.clone(), sessao_id: sessao_id.clone(), texto, pensamento: pens, indice: *indice });
        *indice += 1;
    };
    let mut tratar = |eventos: Vec<Ev>,
                      resposta: &mut String,
                      pensamento: &mut String,
                      indice: &mut u32,
                      acabou: &mut bool,
                      motivo: &mut String,
                      erro: &mut Option<ErroOnline>,
                      parada: &mut Parada,
                      rastro: &mut Rastro,
                      quando: Instant| {
        for e in eventos {
            match e {
                Ev::Texto(t) => {
                    rastro.primeiro_ms.get_or_insert(desde(*primeiro.get_or_insert(quando)));
                    let sai = parada.empurrar(&t);
                    resposta.push_str(&sai);
                    delta(sai, false, indice);
                    if parada.parou {
                        *motivo = "parada".into();
                        *acabou = true;
                    }
                }
                Ev::Pensamento(t) => {
                    rastro.primeiro_ms.get_or_insert(desde(*primeiro.get_or_insert(quando)));
                    pensamento.push_str(&t);
                    delta(t, true, indice);
                }
                Ev::Chamada { indice: i, id, nome, args } => {
                    rastro.primeiro_ms.get_or_insert(desde(*primeiro.get_or_insert(quando)));
                    let c = chamadas.entry(i).or_insert(ChamadaBruta { id: None, nome: String::new(), args: String::new() });
                    if id.is_some() {
                        c.id = id;
                    }
                    if let Some(n) = nome {
                        c.nome.push_str(&n);
                    }
                    c.args.push_str(&args);
                }
                Ev::Uso(u) => rastro.uso.juntar(u),
                Ev::Origem { modelo, id } => {
                    let m = &mut rastro.c.medidas;
                    m.modelo_respondeu = modelo.or(m.modelo_respondeu.take());
                    m.id_no_provedor = id.or(m.id_no_provedor.take());
                }
                Ev::Motivo(m) => {
                    if *motivo != "parada" {
                        *motivo = m;
                    }
                }
                Ev::Fim => *acabou = true,
                Ev::Erro(m) => {
                    *erro = Some(ErroOnline::novo(0, "provedor", format!("erro no meio da resposta: {}", http::limpar(&m, &chave))));
                    *acabou = true;
                }
            }
        }
    };
    let mut chegou = Instant::now();
    while !acabou {
        match fluxo.proxima(&cancelado) {
            Ok(Proxima::Linha(l, quando)) => {
                chegou = quando;
                if let Some((ev, dado)) = sse.empurrar(&l) {
                    anotar_evento(rastro, desde(quando), &ev, &dado);
                    let evs = leitor.ler(&ev, &dado);
                    tratar(evs, &mut resposta, &mut pensamento, &mut indice, &mut acabou, &mut motivo, &mut erro, &mut parada, rastro, quando);
                }
            }
            Ok(Proxima::Bytes(..)) => {} // só com `Modo::binario`
            Ok(Proxima::Fim) => {
                if let Some((ev, dado)) = sse.soltar() {
                    anotar_evento(rastro, desde(chegou), &ev, &dado);
                    let evs = leitor.ler(&ev, &dado);
                    tratar(evs, &mut resposta, &mut pensamento, &mut indice, &mut acabou, &mut motivo, &mut erro, &mut parada, rastro, chegou);
                }
                break;
            }
            Err(e) if e.motivo == "cancelado" => {
                motivo = "cancelado".into();
                break;
            }
            Err(e) => {
                erro = Some(e);
                break;
            }
        }
    }
    drop(fluxo); // solta a conexão (parada, cancelamento)
    let resto = leitor.terminar();
    tratar(resto, &mut resposta, &mut pensamento, &mut indice, &mut acabou, &mut motivo, &mut erro, &mut parada, rastro, chegou);
    let fim_texto = parada.terminar();
    resposta.push_str(&fim_texto);
    delta(fim_texto, false, &mut indice);
    rastro.fim_ms = Some(desde(Instant::now()));
    if rastro.conteudo {
        rastro.k.resposta = resposta.clone();
        rastro.k.pensamento = pensamento.clone();
        rastro.k.ferramentas = chamadas
            .values()
            .map(|c| FerramentaChamada { id: c.id.clone().unwrap_or_default(), nome: c.nome.clone(), argumentos: c.args.clone() })
            .collect();
    } else if !pensamento.is_empty() {
        rastro.k.pensamento = "(veio no fluxo)".into(); // só para a conta da velocidade; sem conteúdo, nada é gravado
    }
    let uso = rastro.uso.clone();
    if let Some(e) = erro {
        return Err(e.falha(prov.nome));
    }
    if motivo == "cancelado" {
        return Err(revogado().unwrap_or_else(|| Falha::nova(ex::CodigoErro::Cancelado, "pedido cancelado")));
    }
    let fim_em = Instant::now();

    // chamadas de ferramenta (com o id do provedor: o resultado volta com ele)
    let todas: Vec<ex::ChamadaFerramenta> = chamadas
        .into_values()
        .enumerate()
        .filter(|(_, c)| !c.nome.is_empty())
        .map(|(i, c)| ex::ChamadaFerramenta {
            pedido_id: p.id.clone(),
            sessao_id: sessao_id.clone(),
            chamada_id: c.id.unwrap_or_else(|| format!("{}-{}", p.id, i + 1)),
            nome: c.nome,
            argumentos_json: if c.args.trim().is_empty() { "{}".into() } else { c.args },
        })
        .collect();
    if !todas.is_empty() && motivo == "fim" {
        motivo = "ferramenta".into();
    }
    let (internas, cliente): (Vec<ex::ChamadaFerramenta>, Vec<ex::ChamadaFerramenta>) = todas
        .iter()
        .cloned()
        .partition(|c| s.internas_ativas.contains(&c.nome.as_str()) && !s.ferramentas.iter().any(|f| f.nome == c.nome));
    for c in &cliente {
        p.saida.chamada(c.clone());
    }

    // JSON por esquema: o que garante é o provedor (quando aceita esquema); aqui só tira o que sobrar em volta
    let mut resposta = resposta.trim().to_string();
    let pensamento = pensamento.trim().to_string();
    if esquema.is_some() && todas.is_empty() {
        match extrair_json(&resposta) {
            Some(j) => resposta = j,
            None => em.etapa("online", "a resposta não é um JSON válido", resposta.chars().take(500).collect(), Duration::ZERO),
        }
    }

    // a sessão guarda a resposta como o provedor quer de volta
    let bruto = match prov.familia {
        Familia::Anthropic => leitor.blocos_anthropic().map(|b| json!({ "anthropic": b.as_array().map(|a| a.iter().filter(|x| !x.is_null()).cloned().collect::<Vec<_>>()).unwrap_or_default() })),
        Familia::OpenAi => Some(json!({ "openai": formato::assistente_openai(&resposta, &pensamento, &todas, matches!(prov.id, "deepseek" | "minimax" | "zai")) })),
    };
    let mut msg = Mensagem::texto("assistant", resposta.clone());
    msg.pensamento = pensamento.clone();
    msg.chamadas = todas;
    msg.bruto = bruto;
    s.mensagens.push(msg);
    s.ultimo_uso = Instant::now();

    let metricas = metricas(online, &alvo, &uso, &corpo, &resposta, &pensamento, p.chegada, espera_fila, t_envio, primeiro, fim_em);
    if em.ativo {
        em.etapa(
            "online",
            "uso informado pelo provedor",
            format!(
                "entrada {} · do cache {} · saída {} · raciocínio {} · custo {}",
                informado(uso.entrada),
                informado(uso.cache),
                informado(uso.saida),
                informado(uso.raciocinio),
                if metricas.custo_usd > 0.0 { format!("≈ US$ {:.5}", metricas.custo_usd) } else { "desconhecido".into() }
            ),
            Duration::ZERO,
        );
        em.emitir(v1::evento::Tipo::Fim(v1::Fim {
            texto: if pensamento.is_empty() { resposta.clone() } else { format!("<think>{pensamento}</think>{resposta}") },
            pensamento: pensamento.clone(),
            resposta: resposta.clone(),
            tokens_prompt: metricas.tokens_prompt,
            tokens_gerados: metricas.tokens_gerados,
            prefill_ms: metricas.prefill_ms,
            decode_ms: metricas.decode_ms,
            ttft_ms: metricas.ttft_ms,
            prefill_tok_s: metricas.prefill_tok_s,
            decode_tok_s: metricas.decode_tok_s,
            gflops_prefill: 0.0,
            gflops_decode: 0.0,
            motivo: motivo.clone(),
        }));
    }
    Ok(Resultado {
        na_ram: false,
        fim: ex::Fim {
            pedido_id: p.id.clone(),
            sessao_id,
            motivo,
            texto: resposta,
            pensamento,
            chamadas: cliente,
            metricas: Some(metricas),
            usos: Vec::new(),
        },
        chamadas_internas: internas,
    })
}

#[allow(clippy::too_many_arguments)]
fn metricas(
    online: &Online,
    alvo: &Alvo,
    uso: &Uso,
    corpo: &Value,
    resposta: &str,
    pensamento: &str,
    chegada: Instant,
    espera_fila: Duration,
    t_envio: Instant,
    primeiro: Option<Instant>,
    fim: Instant,
) -> ex::Metricas {
    let entrada = uso.entrada.unwrap_or_else(|| estimar_tokens(corpo.to_string().len()));
    let saida = uso.saida.unwrap_or_else(|| estimar_tokens(resposta.len() + pensamento.len()));
    let cache = uso.cache.unwrap_or(0).min(entrada);
    let primeiro = primeiro.unwrap_or(fim);
    let prefill = primeiro.saturating_duration_since(t_envio);
    let decode = fim.saturating_duration_since(primeiro);
    let (pe, ps) = online.preco(alvo);
    // sem a contagem do provedor não há custo a estimar (0 = desconhecido)
    let custo = uso.custo.or_else(|| Some((f64::from(uso.entrada?) * pe + f64::from(uso.saida?) * ps) / 1e6)).unwrap_or(0.0);
    ex::Metricas {
        tokens_prompt: entrada,
        tokens_reusados: cache,
        tokens_processados: entrada - cache,
        tokens_gerados: saida,
        espera_fila_ms: ms(espera_fila),
        ttft_ms: ms(primeiro.saturating_duration_since(chegada)),
        prefill_ms: ms(prefill),
        decode_ms: ms(decode),
        prefill_tok_s: f64::from(entrada - cache) / prefill.as_secs_f64().max(1e-9),
        decode_tok_s: if saida > 0 { f64::from(saida) / decode.as_secs_f64().max(1e-3) } else { 0.0 },
        dispositivo: super::DISPOSITIVO.into(),
        total_ms: ms(chegada.elapsed()),
        provedor: alvo.provedor.id.into(),
        custo_usd: custo,
        online: None, // `gerar` completa com o que ficou no registro da chamada
    }
}
