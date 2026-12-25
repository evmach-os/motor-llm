//! Restrição da saída: a resposta só pode ser um JSON válido para o esquema do pedido.
//!
//! A cada passo, o `llguidance` diz quais tokens do vocabulário mantêm o texto um prefixo válido de um JSON
//! que satisfaz o esquema; os outros recebem logit −∞ antes da amostragem. Fechado o JSON, só o fim do turno
//! sobra. O analisador do vocabulário (o trie dos tokens em bytes) é montado uma vez por modelo carregado.

use crate::contexto::Contexto;
use anyhow::{Context as _, Result, anyhow, bail};
use llguidance::api::TopLevelGrammar;
use llguidance::{Matcher, ParserFactory};
use std::path::Path;
use std::sync::Arc;
use toktrie_hf_tokenizers::ByteTokenizer;

/// Este build restringe a saída a um esquema JSON.
pub const JSON_DISPONIVEL: bool = true;

/// O analisador do vocabulário do modelo (caro: ~centenas de ms para 262 mil tokens).
pub fn fabrica(pasta: &Path, fim: &[u32]) -> Result<Arc<ParserFactory>> {
    let bytes = std::fs::read(pasta.join("tokenizer.json")).context("tokenizer.json")?;
    let mut bt = ByteTokenizer::from_json_bytes(&bytes).map_err(|e| anyhow!("vocabulário para a restrição: {e}"))?;
    bt.set_eos_tokens(fim);
    let env = bt.into_tok_env(None).map_err(|e| anyhow!("vocabulário para a restrição: {e}"))?;
    let mut f = ParserFactory::new_simple(&env).map_err(|e| anyhow!("analisador da restrição: {e}"))?;
    f.quiet();
    Ok(Arc::new(f))
}

pub struct Restricao {
    m: Matcher,
}

impl Restricao {
    pub fn json(ctx: &Contexto, esquema: &str) -> Result<Self> {
        let mut v: serde_json::Value = serde_json::from_str(esquema).context("o esquema não é um JSON")?;
        let Some(o) = v.as_object_mut() else { bail!("o esquema tem que ser um objeto JSON Schema") };
        // separadores fixos: sem isso o espaço entre os tokens é livre e, amostrando, o modelo às vezes enche
        // a resposta de quebras de linha até o max_tokens (o JSON sai numa linha só, `{"a": 1, "b": 2}`)
        o.entry("x-guidance").or_insert_with(|| serde_json::json!({ "whitespace_flexible": false, "item_separator": ", ", "key_separator": ": " }));
        let f = ctx.fabrica_restricao()?;
        let parser = f.create_parser(TopLevelGrammar::from_json_schema(v)).map_err(|e| anyhow!("{e}"))?;
        let m = Matcher::new(Ok(parser));
        if let Some(e) = m.get_error() {
            bail!("{e}");
        }
        Ok(Self { m })
    }

    /// Proíbe (logit −∞) os tokens que quebrariam o JSON.
    pub fn mascarar(&mut self, logits: &mut [f32]) {
        let Ok(mascara) = self.m.compute_mask() else { return };
        for (i, l) in logits.iter_mut().enumerate() {
            if i >= mascara.len() || !mascara.is_allowed(i as u32) {
                *l = f32::NEG_INFINITY;
            }
        }
    }

    /// Registra o token escolhido; `true` quando não há mais o que escrever (o JSON fechou).
    pub fn aceitar(&mut self, id: u32) -> bool {
        self.m.consume_token(id).is_err() || self.m.is_stopped()
    }
}
