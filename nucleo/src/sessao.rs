//! Sessão: system + histórico + mídia + o KV vivo no motor. O cliente manda só o que é novo; o motor monta o
//! prompt inteiro pelo template, acha o maior prefixo que já está no KV e processa só o resto.

use crate::contexto::Contexto;
use crate::multimodal::Midia;
use motor::comum::Estado;
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

/// Uma parte de uma mensagem.
#[derive(Clone)]
pub enum ParteSessao {
    Texto(String),
    /// Imagem já decodificada (e, se já passou pela torre de visão, com os embeddings guardados).
    Imagem(Arc<Midia>),
    /// Quadro de uma sessão ao vivo (imagem + instante).
    Quadro { midia: Arc<Midia>, t_ms: f64 },
}

#[derive(Clone)]
pub struct Mensagem {
    pub papel: String,
    pub partes: Vec<ParteSessao>,
    /// raciocínio de uma resposta do assistente
    pub pensamento: String,
    /// chamadas de ferramenta que o assistente pediu
    pub chamadas: Vec<ex::ChamadaFerramenta>,
    /// papel `tool`: a qual chamada responde
    pub chamada_id: String,
    pub nome_ferramenta: String,
    /// modelo online: a resposta do assistente como o provedor mandou (`{"anthropic": [blocos]}` ou
    /// `{"openai": mensagem}`), para voltar igual no turno seguinte (os blocos de raciocínio com assinatura)
    pub bruto: Option<Value>,
}

impl Mensagem {
    pub fn texto(papel: &str, texto: impl Into<String>) -> Self {
        Self {
            papel: papel.into(),
            partes: vec![ParteSessao::Texto(texto.into())],
            pensamento: String::new(),
            chamadas: Vec::new(),
            chamada_id: String::new(),
            nome_ferramenta: String::new(),
            bruto: None,
        }
    }

    pub fn texto_plano(&self) -> String {
        self.partes
            .iter()
            .filter_map(|p| match p {
                ParteSessao::Texto(t) => Some(t.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }

    pub fn tem_midia(&self) -> bool {
        self.partes.iter().any(|p| !matches!(p, ParteSessao::Texto(_)))
    }
}

pub struct Sessao {
    pub id: String,
    /// chave da instância (modelo@dispositivo) que guarda o KV desta sessão
    pub instancia: String,
    pub modelo: String,
    pub system: String,
    pub mensagens: Vec<Mensagem>,
    pub parametros: ex::Parametros,
    pub ferramentas: Vec<ex::Ferramenta>,
    /// as ferramentas internas que a sessão quer por padrão (`AbrirSessao.ferramentas_internas`)
    pub ferramentas_internas: Option<ex::FerramentasInternas>,
    /// as internas valendo no turno em curso (já resolvidas pelo modo da configuração e pelo pedido)
    pub internas_ativas: Vec<&'static str>,
    pub ao_vivo: Option<ex::AoVivo>,
    /// o KV (e demais estados) do que já passou pelo modelo; `None` = nada ainda (ou descartado)
    pub estado: Option<Estado>,
    /// identidade de cada posição do KV: id do token, ou o hash da mídia + posição para os tokens de imagem
    pub chaves: Vec<u64>,
    /// conexão que abriu ("" = painel)
    pub dono: String,
    pub criada: Instant,
    pub ultimo_uso: Instant,
    /// sessão temporária de uma pergunta avulsa (não fica registrada)
    pub avulsa: bool,
    /// quadros ao vivo recebidos desde a abertura (a geração automática só roda quando chega quadro novo)
    pub quadros: usize,
    /// muda a cada reabertura ao vivo: a geração automática da configuração anterior para
    pub marca_ao_vivo: u64,
    /// modelos recorrentes (convolução, regra delta) não cortam o KV: guardam uma cópia do estado no fim do
    /// histórico (posição, estado) e recomeçam dela no turno seguinte
    pub instantaneo: Option<(usize, Estado)>,
    /// só nas conversas que o cliente reenvia inteiras (`conversa.rs`)
    pub conversa: Option<Box<crate::conversa::Conversa>>,
}

impl Sessao {
    /// O system que o modelo vê: o da sessão + a regra de uso das ferramentas internas ativas. Sem a regra, o
    /// modelo "acha" que sabe e responde de cabeça (medido: com só a calculadora oferecida, o Gemma 4 E2B
    /// respondeu 1234 × 5678 = 7006132, sem chamar).
    pub fn system_efetivo(&self) -> String {
        let regra = crate::internas::regra_de_uso(&self.internas_ativas);
        match (self.system.trim().is_empty(), regra.is_empty()) {
            (_, true) => self.system.clone(),
            (true, false) => regra,
            (false, false) => format!("{}\n\n{regra}", self.system.trim_end()),
        }
    }

    /// As ferramentas que o modelo vê neste turno: as do cliente + as internas ativas (as do cliente vencem
    /// num nome repetido). Toda montagem de prompt usa esta lista, para o KV entre turnos bater.
    pub fn oferecidas(&self) -> Vec<ex::Ferramenta> {
        let mut v = self.ferramentas.clone();
        for n in &self.internas_ativas {
            if let Some(d) = crate::internas::definicao(n)
                && !v.iter().any(|f| f.nome == d.nome)
            {
                v.push(d);
            }
        }
        v
    }

    pub fn nova(id: String, instancia: String, modelo: String, system: String) -> Self {
        Self {
            id,
            instancia,
            modelo,
            system,
            mensagens: Vec::new(),
            parametros: ex::Parametros::default(),
            ferramentas: Vec::new(),
            ferramentas_internas: None,
            internas_ativas: Vec::new(),
            ao_vivo: None,
            estado: None,
            chaves: Vec::new(),
            dono: String::new(),
            criada: Instant::now(),
            ultimo_uso: Instant::now(),
            avulsa: false,
            quadros: 0,
            marca_ao_vivo: 0,
            instantaneo: None,
            conversa: None,
        }
    }

    /// Descarta o KV (memória cheia, modelo mudou de lugar). O histórico fica: a próxima geração refaz.
    pub fn descartar_kv(&mut self) {
        self.estado = None;
        self.chaves.clear();
        self.instantaneo = None;
    }

    pub fn tokens_no_contexto(&self) -> u32 {
        self.chaves.len() as u32
    }

    /// Acrescenta mensagens ao histórico. Numa sessão ao vivo, quadros seguidos entram na mesma fala (o
    /// template não repete o começo de turno a cada quadro) e, passado o `max_quadros`, os mais antigos saem —
    /// em BLOCO de ⌈max/3⌉: tirar o quadro do começo obriga a reprocessar a janela inteira (~70 tokens por
    /// quadro), e reprocessar a cada quadro não acompanha 2 quadros/s com 8 na janela (~600 ms cada). Em bloco,
    /// o reprocessamento vem a cada ⌈max/3⌉ quadros e a janela fica entre max − ⌈max/3⌉ + 1 e max.
    pub fn acrescentar(&mut self, mensagens: Vec<Mensagem>) {
        let so_quadros = |m: &Mensagem| m.papel == "user" && !m.partes.is_empty() && m.partes.iter().all(|p| matches!(p, ParteSessao::Quadro { .. }));
        for m in mensagens {
            self.quadros += m.partes.iter().filter(|p| matches!(p, ParteSessao::Quadro { .. })).count();
            if self.ao_vivo.is_some() && so_quadros(&m) && self.mensagens.last().is_some_and(so_quadros) {
                self.mensagens.last_mut().expect("existe").partes.extend(m.partes);
            } else {
                self.mensagens.push(m);
            }
        }
        let Some(av) = &self.ao_vivo else { return };
        let max = if av.max_quadros == 0 { 8 } else { av.max_quadros as usize };
        let mut total: usize = self.mensagens.iter().map(|m| m.partes.iter().filter(|p| matches!(p, ParteSessao::Quadro { .. })).count()).sum();
        let alvo = if total > max { max + 1 - max.div_ceil(3) } else { total };
        while total > alvo {
            let Some(i) = self.mensagens.iter().position(|m| m.partes.iter().any(|p| matches!(p, ParteSessao::Quadro { .. }))) else { break };
            let partes = &mut self.mensagens[i].partes;
            let j = partes.iter().position(|p| matches!(p, ParteSessao::Quadro { .. })).expect("tem quadro");
            partes.remove(j);
            if partes.is_empty() {
                self.mensagens.remove(i);
            }
            total -= 1;
        }
    }
}

/// A conversa no formato JSON do Hugging Face, para o template do modelo.
pub fn mensagens_template(system: &str, mensagens: &[Mensagem]) -> Value {
    let mut v = Vec::new();
    if !system.trim().is_empty() {
        v.push(json!({ "role": "system", "content": system }));
    }
    for m in mensagens {
        let conteudo: Value = if m.tem_midia() {
            Value::Array(
                m.partes
                    .iter()
                    .map(|p| match p {
                        ParteSessao::Texto(t) => json!({ "type": "text", "text": t }),
                        ParteSessao::Imagem(_) => json!({ "type": "image" }),
                        ParteSessao::Quadro { .. } => json!({ "type": "video" }),
                    })
                    .collect(),
            )
        } else {
            Value::String(m.texto_plano())
        };
        let mut o = json!({ "role": m.papel, "content": conteudo });
        if !m.pensamento.is_empty() {
            o["reasoning"] = Value::String(m.pensamento.clone());
        }
        if !m.chamadas.is_empty() {
            o["tool_calls"] = Value::Array(
                m.chamadas
                    .iter()
                    .map(|c| {
                        let args: Value = serde_json::from_str(&c.argumentos_json).unwrap_or_else(|_| json!({}));
                        json!({ "id": c.chamada_id, "type": "function", "function": { "name": c.nome, "arguments": args } })
                    })
                    .collect(),
            );
        }
        if m.papel == "tool" {
            o["tool_call_id"] = Value::String(m.chamada_id.clone());
            o["name"] = Value::String(m.nome_ferramenta.clone());
        }
        v.push(o);
    }
    Value::Array(v)
}

/// As ferramentas no formato de função do Hugging Face.
pub fn ferramentas_template(ferramentas: &[ex::Ferramenta]) -> Option<Value> {
    if ferramentas.is_empty() {
        return None;
    }
    Some(Value::Array(
        ferramentas
            .iter()
            .map(|f| {
                let parametros: Value =
                    serde_json::from_str(&f.parametros_json).unwrap_or_else(|_| json!({ "type": "object", "properties": {} }));
                json!({ "type": "function", "function": { "name": f.nome, "description": f.descricao, "parameters": parametros } })
            })
            .collect(),
    ))
}

/// O prompt da sessão em tokens, com a identidade de cada posição.
pub struct Prompt {
    pub texto: String,
    pub ids: Vec<u32>,
    pub chaves: Vec<u64>,
    /// mídia na ordem em que aparece: (início, posições, mídia)
    pub midias: Vec<(usize, usize, Arc<Midia>)>,
}

/// Monta o prompt: template → texto → tokens, expandindo cada mídia nos tokens que o modelo usa para ela.
/// `gerar` acrescenta o começo da fala do assistente.
/// O template do Llama 3 recusa mais de uma chamada numa mensagem ("This model only supports single
/// tool-calls at once!"): cada chamada vira uma mensagem do assistente, seguida do seu resultado.
fn uma_chamada_por_mensagem(ms: &[Mensagem]) -> Vec<Mensagem> {
    let mut out = Vec::with_capacity(ms.len());
    let mut i = 0;
    while i < ms.len() {
        let m = &ms[i];
        if m.papel != "assistant" || m.chamadas.len() < 2 {
            out.push(m.clone());
            i += 1;
            continue;
        }
        // os resultados vêm logo depois da mensagem das chamadas
        let mut j = i + 1;
        while j < ms.len() && ms[j].papel == "tool" {
            j += 1;
        }
        let resultados = &ms[i + 1..j];
        for (k, c) in m.chamadas.iter().enumerate() {
            let mut a = m.clone();
            a.chamadas = vec![c.clone()];
            if k > 0 {
                a.partes = vec![ParteSessao::Texto(String::new())];
                a.pensamento.clear();
            }
            out.push(a);
            if let Some(r) = resultados.iter().find(|r| r.chamada_id == c.chamada_id).or_else(|| resultados.get(k)) {
                out.push(r.clone());
            }
        }
        i = j;
    }
    out
}

pub fn montar_prompt(ctx: &Contexto, system: &str, mensagens: &[Mensagem], ferramentas: &[ex::Ferramenta], pensar: bool, gerar: bool) -> anyhow::Result<Prompt> {
    let divididas;
    let mensagens = if ctx.arquitetura == "llama" && mensagens.iter().any(|m| m.chamadas.len() > 1) {
        divididas = uma_chamada_por_mensagem(mensagens);
        &divididas[..]
    } else {
        mensagens
    };
    let conversa = mensagens_template(system, mensagens);
    let texto = ctx.template.render(&conversa, ferramentas_template(ferramentas).as_ref(), pensar, gerar)?;
    let midias: Vec<(Arc<Midia>, Option<f64>)> = mensagens
        .iter()
        .flat_map(|m| m.partes.iter())
        .filter_map(|p| match p {
            ParteSessao::Imagem(m) => Some((m.clone(), None)),
            ParteSessao::Quadro { midia, t_ms } => Some((midia.clone(), Some(*t_ms))),
            ParteSessao::Texto(_) => None,
        })
        .collect();
    crate::multimodal::expandir(ctx, texto, midias)
}

/// Quantas posições do começo de `a` e `b` são iguais.
pub fn prefixo_comum(a: &[u64], b: &[u64]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn prefixo() {
        assert_eq!(prefixo_comum(&[1, 2, 3], &[1, 2, 4]), 2);
        assert_eq!(prefixo_comum(&[], &[1]), 0);
        assert_eq!(prefixo_comum(&[1, 2], &[1, 2, 3]), 2);
    }

    #[test]
    fn conversa_no_formato_do_template() {
        let mut m = vec![Mensagem::texto("user", "oi"), Mensagem::texto("assistant", "olá")];
        m[1].pensamento = "pensei".into();
        m[1].chamadas.push(ex::ChamadaFerramenta {
            chamada_id: "c1".into(),
            nome: "pular".into(),
            argumentos_json: r#"{"altura":2}"#.into(),
            ..Default::default()
        });
        let v = mensagens_template("seja breve", &m);
        assert_eq!(v[0]["role"], "system");
        assert_eq!(v[1]["content"], "oi");
        assert_eq!(v[2]["reasoning"], "pensei");
        assert_eq!(v[2]["tool_calls"][0]["function"]["arguments"]["altura"], 2);
    }
}
