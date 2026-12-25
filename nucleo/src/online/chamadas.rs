//! A depuração das chamadas online: cada pedido HTTP a um provedor vira um registro com a linha do tempo (DNS,
//! conexão, TLS, envio, primeiro byte, primeiro token, fim), as tentativas, os cabeçalhos, o id no provedor, os
//! limites restantes e — se o conteúdo estiver ligado — o pedido, a resposta e os eventos do streaming.
//!
//! No disco, em `dados\online\chamadas\`: `<id>.json` (tudo menos o conteúdo) e `<id>.conteudo.json` (prompt,
//! resposta, eventos, corpos de erro). O conteúdo **fica só neste computador**: não vai por gRPC. A retenção limita
//! por idade, quantidade e tamanho; dá para desligar o conteúdo e apagar tudo.
//!
//! Tudo passa por `segredos::mascarar` antes de tocar no disco (`Chamadas::guardar` é o único caminho): nem uma chave
//! devolvida pelo provedor no erro fica gravada.

use super::http::Tentativa;
use super::segredos;
use crate::registro::agora_ms;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// O que a depuração guarda e por quanto tempo.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Retencao {
    /// guarda prompts, respostas e eventos do streaming (desligado: só tempos, tokens, cabeçalhos e erros resumidos)
    pub conteudo: bool,
    pub dias: u32,
    pub max_chamadas: u32,
    pub max_mb: u32,
}

impl Default for Retencao {
    fn default() -> Self {
        Self { conteudo: true, dias: 7, max_chamadas: 500, max_mb: 200 }
    }
}

impl Retencao {
    pub fn validar(&self) -> Result<(), String> {
        let faixa = |nome: &str, v: u32, min: u32, max: u32| {
            if (min..=max).contains(&v) { Ok(()) } else { Err(format!("{nome}: use de {min} a {max}")) }
        };
        faixa("dias", self.dias, 1, 90)?;
        faixa("chamadas guardadas", self.max_chamadas, 10, 5_000)?;
        faixa("tamanho (MB)", self.max_mb, 10, 5_000)
    }
}

/// O que o provedor informou de uma chamada (ou a soma das chamadas de um pedido). `None` = **não informado**: nada
/// aqui é estimado, menos o custo quando `custo_origem` diz "estimado".
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Medidas {
    pub tokens_entrada: Option<u32>,
    pub tokens_saida: Option<u32>,
    /// lidos do cache de prompt do provedor (já dentro da entrada)
    pub tokens_cache: Option<u32>,
    pub tokens_cache_escrita: Option<u32>,
    /// raciocínio (já dentro da saída)
    pub tokens_raciocinio: Option<u32>,
    /// do envio ao 1º token (sem a fila do motor)
    pub ttft_ms: Option<f64>,
    /// do envio ao fim da resposta
    pub total_ms: f64,
    /// saída ÷ tempo do 1º token ao fim; sem o raciocínio, quando ele não veio no fluxo
    pub tokens_por_segundo: Option<f64>,
    pub custo_usd: Option<f64>,
    /// "informado" (pelo provedor) | "estimado" (tokens informados × tabela de preço) | "" (sem custo)
    pub custo_origem: String,
    /// novas tentativas além da primeira
    pub repeticoes: u32,
    pub status_http: Option<u16>,
    pub modelo_pedido: String,
    pub modelo_respondeu: Option<String>,
    /// o id do pedido no provedor (`request-id`, `x-request-id`…)
    pub id_no_provedor: Option<String>,
    /// os limites restantes, como vieram nos cabeçalhos
    pub limites: Vec<(String, String)>,
    /// quantas chamadas este registro soma (1; mais, com ferramentas internas)
    pub chamadas: u32,
}

impl Medidas {
    pub fn para_ex(&self) -> ex::MedidasOnline {
        ex::MedidasOnline {
            tokens_entrada: self.tokens_entrada,
            tokens_saida: self.tokens_saida,
            tokens_cache: self.tokens_cache,
            tokens_cache_escrita: self.tokens_cache_escrita,
            tokens_raciocinio: self.tokens_raciocinio,
            ttft_ms: self.ttft_ms,
            total_ms: self.total_ms,
            tokens_por_segundo: self.tokens_por_segundo,
            custo_usd: self.custo_usd,
            custo_origem: self.custo_origem.clone(),
            repeticoes: self.repeticoes,
            status_http: self.status_http.map(u32::from),
            modelo_pedido: self.modelo_pedido.clone(),
            modelo_respondeu: self.modelo_respondeu.clone(),
            id_no_provedor: self.id_no_provedor.clone(),
            limites: self.limites.iter().map(|(nome, valor)| ex::Limite { nome: nome.clone(), valor: valor.clone() }).collect(),
            chamadas: self.chamadas,
        }
    }

    /// As chamadas de um mesmo pedido somadas. Uma parcela que o provedor não informou deixa a soma sem valor: meia
    /// soma pareceria o total.
    pub fn somar(partes: &[&Medidas]) -> Option<Medidas> {
        let ultima = partes.last()?;
        if partes.len() == 1 {
            return Some((*ultima).clone());
        }
        let soma = |f: fn(&Medidas) -> Option<u32>| partes.iter().map(|m| f(m)).sum::<Option<u32>>();
        let tokens_saida = soma(|m| m.tokens_saida);
        // a velocidade do conjunto: os tokens que contam ÷ o tempo que levaram
        let tempo: Option<f64> = partes.iter().map(|m| Some(f64::from(m.tokens_saida?) / m.tokens_por_segundo?)).sum();
        Some(Medidas {
            tokens_entrada: soma(|m| m.tokens_entrada),
            tokens_saida,
            tokens_cache: soma(|m| m.tokens_cache),
            tokens_cache_escrita: soma(|m| m.tokens_cache_escrita),
            tokens_raciocinio: soma(|m| m.tokens_raciocinio),
            ttft_ms: partes[0].ttft_ms,
            total_ms: partes.iter().map(|m| m.total_ms).sum(),
            tokens_por_segundo: tokens_saida.zip(tempo).filter(|(_, t)| *t > 0.0).map(|(n, t)| f64::from(n) / t),
            custo_usd: partes.iter().map(|m| m.custo_usd).sum(),
            custo_origem: if partes.iter().any(|m| m.custo_origem == "estimado") { "estimado".into() } else { ultima.custo_origem.clone() },
            repeticoes: partes.iter().map(|m| m.repeticoes).sum(),
            chamadas: partes.iter().map(|m| m.chamadas).sum(),
            ..(*ultima).clone()
        })
    }
}

/// Um instante da linha do tempo (ms desde o começo da chamada).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Marco {
    pub nome: String,
    pub ms: f64,
}

/// Uma chamada, sem o conteúdo.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Chamada {
    pub id: String,
    pub pedido_id: String,
    pub sessao: String,
    /// quem pediu: painel, grpc:<cliente>…
    pub origem: String,
    /// "conversa" | "3d" | "voz"
    pub tipo: String,
    pub provedor: String,
    pub inicio_unix_ms: u64,
    pub metodo: String,
    pub url: String,
    /// ver `resultado_do_motivo`
    pub resultado: String,
    /// legível por programa; vazio = deu certo
    pub motivo: String,
    pub erro: String,
    /// por que a resposta terminou (fim, limite, parada, ferramenta…)
    pub fim: String,
    pub medidas: Medidas,
    pub tentativas: Vec<Tentativa>,
    pub linha_do_tempo: Vec<Marco>,
    pub cabecalhos_pedido: Vec<(String, String)>,
    /// há `<id>.conteudo.json`
    pub tem_conteudo: bool,
}

/// Um evento do streaming como veio.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct EventoFluxo {
    pub ms: f64,
    pub evento: String,
    pub dado: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct FerramentaChamada {
    pub id: String,
    pub nome: String,
    pub argumentos: String,
}

/// O conteúdo de uma chamada: só neste computador, e só com a opção ligada.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Conteudo {
    /// o corpo do pedido; as imagens saem daqui para `imagens` (no lugar fica "<imagem N>")
    pub pedido: Value,
    /// data URLs das imagens enviadas
    pub imagens: Vec<String>,
    pub resposta: String,
    pub pensamento: String,
    pub ferramentas: Vec<FerramentaChamada>,
    pub eventos: Vec<EventoFluxo>,
    /// eventos que não couberam no limite (`MAX_EVENTOS`)
    pub eventos_cortados: u64,
    /// o corpo de cada tentativa que falhou
    pub erros: Vec<String>,
}

/// Quantos eventos do streaming se guardam por chamada.
pub const MAX_EVENTOS: usize = 5_000;
const MAX_BYTES_IMAGENS: usize = 8 << 20;

/// Tira as imagens em base64 do corpo (viram "<imagem N, B bytes em base64>") e devolve-as como data URL.
pub fn separar_imagens(v: &Value, imagens: &mut Vec<String>) -> Value {
    match v {
        // um modelo 3D no pedido: nem na depuração (pode ter 100 MB; a tarefa já guarda o arquivo)
        Value::String(s) if s.starts_with("data:") && !s.starts_with("data:image") => {
            Value::String(format!("<arquivo {}, {} bytes em base64>", s[5..].split(';').next().unwrap_or_default(), s.len()))
        }
        Value::String(s) if s.len() > 200 && (s.starts_with("data:image") || (!s.contains(' ') && s.starts_with(['/', 'i', 'U', 'R']) && parece_base64(s))) => {
            let url = if s.starts_with("data:") { s.clone() } else { format!("data:image/jpeg;base64,{s}") };
            let n = match imagens.iter().position(|i| *i == url) {
                Some(i) => i + 1,
                None if imagens.iter().map(String::len).sum::<usize>() + url.len() <= MAX_BYTES_IMAGENS => {
                    imagens.push(url);
                    imagens.len()
                }
                None => return Value::String(format!("<imagem não guardada (grande demais), {} bytes em base64>", s.len())),
            };
            Value::String(format!("<imagem {n}, {} bytes em base64>", s.len()))
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| separar_imagens(x, imagens)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), separar_imagens(x, imagens))).collect()),
        _ => v.clone(),
    }
}

fn parece_base64(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
}

/// O resultado para a lista e o filtro: ok | erro | cancelada | tempo_esgotado | limite_provedor | sem_aceite.
pub fn resultado_do_motivo(motivo: &str) -> &'static str {
    match motivo {
        "" => "ok",
        "cancelado" => "cancelada",
        "tempo_esgotado" => "tempo_esgotado",
        "limite_taxa" | "cota" => "limite_provedor",
        "consentimento_online" => "sem_aceite",
        _ => "erro",
    }
}

/// O id do pedido no provedor, no cabeçalho que cada um usa.
pub fn id_no_provedor(cabecalhos: &[(String, String)]) -> Option<String> {
    ["request-id", "x-request-id", "x-generation-id", "nvcf-reqid", "x-goog-request-id", "x-tripo-trace-id", "x-fal-request-id"]
        .iter()
        .find_map(|n| cabecalhos.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)))
        .map(|(_, v)| v.clone())
}

/// Os cabeçalhos de limite (`x-ratelimit-*`, `anthropic-ratelimit-*`, `retry-after`), como vieram.
pub fn limites(cabecalhos: &[(String, String)]) -> Vec<(String, String)> {
    cabecalhos
        .iter()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            k.contains("ratelimit") || k.contains("rate-limit") || k == "retry-after"
        })
        .cloned()
        .collect()
}

/// Um id novo de chamada (também é o nome do arquivo).
pub fn novo_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    format!("o{:x}-{:x}-{:x}", agora_ms() as u64, std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}

/// As chamadas gravadas. A lista (sem conteúdo) fica na memória; o conteúdo só é lido quando se abre uma.
pub struct Chamadas {
    pasta: PathBuf,
    /// da mais antiga para a mais nova, com os bytes de cada uma no disco
    lista: Mutex<VecDeque<(Chamada, u64)>>,
    retencao: Mutex<Retencao>,
}

impl Chamadas {
    pub fn abrir(pasta: &Path, retencao: Retencao) -> Self {
        let mut lista: Vec<(Chamada, u64)> = Vec::new();
        for e in std::fs::read_dir(pasta).into_iter().flatten().flatten() {
            let nome = e.file_name().to_string_lossy().into_owned();
            if !nome.ends_with(".json") || nome.ends_with(".conteudo.json") {
                continue;
            }
            if let Some(c) = std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Chamada>(&b).ok())
                && id_valido(&c.id)
            {
                let bytes = [caminho(pasta, &c.id), caminho_conteudo(pasta, &c.id)].iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
                lista.push((c, bytes));
            }
        }
        lista.sort_by_key(|a| a.0.inicio_unix_ms);
        let c = Self { pasta: pasta.to_path_buf(), lista: Mutex::new(lista.into()), retencao: Mutex::new(retencao) };
        c.aplicar_retencao(agora_ms() as u64);
        c
    }

    pub fn retencao(&self) -> Retencao {
        self.retencao.lock().unwrap().clone()
    }

    pub fn guarda_conteudo(&self) -> bool {
        self.retencao.lock().unwrap().conteudo
    }

    /// Vale na hora: o que passou do limite sai, e desligar o conteúdo apaga o que estava gravado dele.
    pub fn mudar_retencao(&self, r: Retencao) {
        let desligou = !r.conteudo;
        *self.retencao.lock().unwrap() = r;
        if desligou {
            for (c, bytes) in self.lista.lock().unwrap().iter_mut().filter(|(c, _)| c.tem_conteudo) {
                let p = caminho_conteudo(&self.pasta, &c.id);
                let n = p.metadata().map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&p).is_ok() || !p.exists() {
                    c.tem_conteudo = false;
                    *bytes = bytes.saturating_sub(n);
                    let _ = std::fs::write(caminho(&self.pasta, &c.id), serde_json::to_vec(c).unwrap_or_default());
                }
            }
        }
        self.aplicar_retencao(agora_ms() as u64);
    }

    /// Guarda uma chamada terminada. O ÚNICO caminho para o disco: as chaves saem do texto inteiro aqui. Falha de
    /// disco não derruba o pedido — a chamada fica só na memória.
    pub fn guardar(&self, mut c: Chamada, conteudo: Option<Conteudo>) -> Chamada {
        let conteudo = conteudo.filter(|_| self.guarda_conteudo());
        c.tem_conteudo = conteudo.is_some();
        // se a máscara quebrasse o registro, melhor perdê-lo do que gravar a chave
        let limpo = segredos::mascarar_json(&serde_json::to_value(&c).unwrap_or_default());
        let mut limpa: Chamada = serde_json::from_value(limpo).unwrap_or_else(|_| Chamada {
            id: c.id.clone(),
            pedido_id: c.pedido_id.clone(),
            inicio_unix_ms: c.inicio_unix_ms,
            resultado: c.resultado.clone(),
            erro: "registro descartado: não deu para tirar os segredos dele".into(),
            ..Default::default()
        });
        let mut bytes = 0u64;
        if std::fs::create_dir_all(&self.pasta).is_ok() {
            if let Some(t) = conteudo.map(|k| segredos::mascarar_json(&serde_json::to_value(&k).unwrap_or_default()).to_string()) {
                match std::fs::write(caminho_conteudo(&self.pasta, &limpa.id), &t) {
                    Ok(()) => bytes += t.len() as u64,
                    Err(_) => limpa.tem_conteudo = false,
                }
            }
            let t = serde_json::to_vec(&limpa).unwrap_or_default();
            if std::fs::write(caminho(&self.pasta, &limpa.id), &t).is_ok() {
                bytes += t.len() as u64;
            }
        } else {
            limpa.tem_conteudo = false;
        }
        self.lista.lock().unwrap().push_back((limpa.clone(), bytes));
        self.aplicar_retencao(agora_ms() as u64);
        limpa
    }

    fn aplicar_retencao(&self, agora: u64) {
        let r = self.retencao();
        let corte = agora.saturating_sub(u64::from(r.dias) * 86_400_000);
        let teto = u64::from(r.max_mb) << 20;
        let mut l = self.lista.lock().unwrap();
        let mut total: u64 = l.iter().map(|(_, b)| b).sum();
        while l.front().is_some_and(|(c, _)| c.inicio_unix_ms < corte) || l.len() > r.max_chamadas as usize || (total > teto && l.len() > 1) {
            let Some((c, b)) = l.pop_front() else { break };
            total -= b;
            self.apagar_arquivos(&c.id);
        }
    }

    fn apagar_arquivos(&self, id: &str) {
        let _ = std::fs::remove_file(caminho_conteudo(&self.pasta, id));
        let _ = std::fs::remove_file(caminho(&self.pasta, id));
    }

    /// Da mais nova para a mais antiga.
    pub fn listar(&self, max: usize) -> Vec<Chamada> {
        self.lista.lock().unwrap().iter().rev().take(max).map(|(c, _)| c.clone()).collect()
    }

    /// As de um pedido a partir de um instante (o cliente escolhe o id do pedido e pode repeti-lo), na ordem.
    pub fn do_pedido(&self, pedido_id: &str, desde_ms: u64) -> Vec<Chamada> {
        let l = self.lista.lock().unwrap();
        l.iter().filter(|(c, _)| c.pedido_id == pedido_id && c.inicio_unix_ms >= desde_ms).map(|(c, _)| c.clone()).collect()
    }

    pub fn abrir_uma(&self, id: &str) -> Option<(Chamada, Option<Conteudo>)> {
        let c = self.lista.lock().unwrap().iter().find(|(c, _)| c.id == id)?.0.clone();
        let k = c.tem_conteudo.then(|| std::fs::read(caminho_conteudo(&self.pasta, &c.id)).ok()).flatten();
        Some((c, k.and_then(|b| serde_json::from_slice(&b).ok())))
    }

    /// (quantas, bytes no disco)
    pub fn ocupacao(&self) -> (usize, u64) {
        let l = self.lista.lock().unwrap();
        (l.len(), l.iter().map(|(_, b)| b).sum())
    }

    /// Apaga tudo o que foi gravado.
    pub fn limpar(&self) -> Result<usize, String> {
        let mut l = self.lista.lock().unwrap();
        let n = l.len();
        l.clear();
        for e in std::fs::read_dir(&self.pasta).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "json") {
                std::fs::remove_file(e.path()).map_err(|er| format!("não deu para apagar {}: {er}", e.path().display()))?;
            }
        }
        Ok(n)
    }
}

/// O id vira nome de arquivo: só o que `novo_id` gera.
fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn caminho(pasta: &Path, id: &str) -> PathBuf {
    pasta.join(format!("{id}.json"))
}

fn caminho_conteudo(pasta: &Path, id: &str) -> PathBuf {
    pasta.join(format!("{id}.conteudo.json"))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("motor-llm-chamadas-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        p
    }

    fn chamada(t: u64) -> Chamada {
        Chamada { id: novo_id(), pedido_id: "p".into(), inicio_unix_ms: t, resultado: "ok".into(), ..Default::default() }
    }

    #[test]
    fn retencao_por_quantidade_idade_e_desligar() {
        let (p, agora) = (pasta("retencao"), agora_ms() as u64);
        let r = Retencao { max_chamadas: 10, ..Default::default() };
        let c = Chamadas::abrir(&p, r.clone());
        let k = || Some(Conteudo { resposta: "segredo do usuário".into(), ..Default::default() });
        c.guardar(chamada(agora - 8 * 86_400_000), k()); // velha demais: nem fica
        assert_eq!(c.ocupacao().0, 0);
        for i in 0..15 {
            c.guardar(chamada(agora + i), k());
        }
        assert_eq!(c.ocupacao().0, 10);
        assert_eq!(std::fs::read_dir(&p).unwrap().count(), 20, "o disco acompanha a lista");
        // reabre igual, e o conteúdo abre
        let c = Chamadas::abrir(&p, r.clone());
        let id = c.listar(1)[0].id.clone();
        assert_eq!(c.abrir_uma(&id).unwrap().1.unwrap().resposta, "segredo do usuário");
        // desligar o conteúdo apaga o que havia e não grava mais
        c.mudar_retencao(Retencao { conteudo: false, ..r });
        assert!(c.abrir_uma(&id).unwrap().1.is_none());
        let nova = c.guardar(chamada(agora + 100), k());
        assert!(!nova.tem_conteudo);
        for e in std::fs::read_dir(&p).unwrap().flatten() {
            assert!(!std::fs::read_to_string(e.path()).unwrap().contains("segredo do usuário"));
        }
        assert_eq!(c.limpar().unwrap(), 10);
        assert_eq!(std::fs::read_dir(&p).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn soma_nao_inventa_o_que_falta() {
        let a = Medidas { tokens_entrada: Some(10), tokens_saida: Some(5), chamadas: 1, tokens_por_segundo: Some(5.0), ..Default::default() };
        let b = Medidas { tokens_entrada: Some(7), tokens_saida: None, chamadas: 1, repeticoes: 2, ..Default::default() };
        let s = Medidas::somar(&[&a, &b]).unwrap();
        assert_eq!((s.tokens_entrada, s.tokens_saida, s.tokens_por_segundo, s.custo_usd), (Some(17), None, None, None));
        assert_eq!((s.chamadas, s.repeticoes), (2, 2));
        let s = Medidas::somar(&[&a, &a]).unwrap();
        assert_eq!((s.tokens_saida, s.tokens_por_segundo), (Some(10), Some(5.0)));
        assert!(Medidas::somar(&[]).is_none());
    }

    #[test]
    fn imagens_saem_do_corpo() {
        let b64 = format!("/9j/{}", "A".repeat(400));
        let v = serde_json::json!({ "a": [{ "url": format!("data:image/jpeg;base64,{b64}") }, { "data": b64 }], "t": "texto comum" });
        let mut im = Vec::new();
        let r = separar_imagens(&v, &mut im);
        assert_eq!(im.len(), 1, "a mesma imagem conta uma vez");
        assert!(r["a"][0]["url"].as_str().unwrap().starts_with("<imagem 1"));
        assert_eq!(r["t"], "texto comum");
    }
}
