//! O histórico de desempenho: uma medida por pedido, dos modelos LOCAIS e dos ONLINE, em
//! `dados\desempenho\<ano-mês>.jsonl` (sobrevive ao fechar o app; o registro da tela, não). Só números e nomes — nenhum
//! texto de prompt ou resposta. É a fonte da tela Desempenho (histórico e comparação) e da lista da Depuração.

use crate::online::chamadas::Medidas;
use crate::registro::agora_ms;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Quantas medidas ficam na memória (e na tela).
const MAX_MEMORIA: usize = 5_000;
const DIAS: u64 = 90;

/// As métricas do motor (as mesmas de `Metricas` no contrato).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Numeros {
    pub tokens_prompt: u32,
    pub tokens_reusados: u32,
    pub tokens_processados: u32,
    pub tokens_gerados: u32,
    pub espera_fila_ms: f64,
    pub ttft_ms: f64,
    pub prefill_ms: f64,
    pub decode_ms: f64,
    pub prefill_tok_s: f64,
    pub decode_tok_s: f64,
    pub total_ms: f64,
}

impl Numeros {
    pub fn de(m: &ex::Metricas) -> Self {
        Self {
            tokens_prompt: m.tokens_prompt,
            tokens_reusados: m.tokens_reusados,
            tokens_processados: m.tokens_processados,
            tokens_gerados: m.tokens_gerados,
            espera_fila_ms: m.espera_fila_ms,
            ttft_ms: m.ttft_ms,
            prefill_ms: m.prefill_ms,
            decode_ms: m.decode_ms,
            prefill_tok_s: m.prefill_tok_s,
            decode_tok_s: m.decode_tok_s,
            total_ms: m.total_ms,
        }
    }
}

/// Um pedido terminado.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Medida {
    pub inicio_unix_ms: u64,
    pub pedido_id: String,
    pub sessao: String,
    /// painel | grpc:<cliente> | comparacao…
    pub origem: String,
    pub modelo: String,
    /// cpu | gpu:0 | online
    pub dispositivo: String,
    /// vazio = local
    pub provedor: String,
    /// ok | erro | cancelada | tempo_esgotado | limite_provedor | sem_aceite
    pub resultado: String,
    pub motivo: String,
    pub erro: String,
    /// fim | limite | parada | ferramenta…
    pub fim: String,
    /// do pedido ao fim, contando a fila (vale também quando falhou)
    pub duracao_ms: f64,
    /// `None` = o pedido acabou antes de haver o que medir
    pub numeros: Option<Numeros>,
    /// só nos online: o que o provedor informou (o que falta aparece como "não informado")
    pub online: Option<Medidas>,
}

impl Medida {
    pub fn para_ex(&self) -> ex::MedidaPedido {
        let online = self.online.as_ref();
        let metricas = (self.numeros.is_some() || online.is_some()).then(|| {
            let n = self.numeros.clone().unwrap_or_default();
            ex::Metricas {
                tokens_prompt: n.tokens_prompt,
                tokens_reusados: n.tokens_reusados,
                tokens_processados: n.tokens_processados,
                tokens_gerados: n.tokens_gerados,
                espera_fila_ms: n.espera_fila_ms,
                ttft_ms: n.ttft_ms,
                prefill_ms: n.prefill_ms,
                decode_ms: n.decode_ms,
                prefill_tok_s: n.prefill_tok_s,
                decode_tok_s: n.decode_tok_s,
                dispositivo: self.dispositivo.clone(),
                total_ms: if n.total_ms > 0.0 { n.total_ms } else { self.duracao_ms },
                provedor: self.provedor.clone(),
                custo_usd: online.and_then(|o| o.custo_usd).unwrap_or(0.0),
                online: online.map(Medidas::para_ex),
            }
        });
        ex::MedidaPedido {
            inicio_unix_ms: self.inicio_unix_ms as i64,
            pedido_id: self.pedido_id.clone(),
            origem: self.origem.clone(),
            modelo: self.modelo.clone(),
            dispositivo: self.dispositivo.clone(),
            provedor: self.provedor.clone(),
            resultado: self.resultado.clone(),
            motivo: self.motivo.clone(),
            fim: self.fim.clone(),
            metricas,
        }
    }
}

pub struct Desempenho {
    pasta: PathBuf,
    /// da mais antiga para a mais nova; lida do disco no primeiro uso
    itens: Mutex<Option<VecDeque<Medida>>>,
}

impl Desempenho {
    pub fn novo(pasta: PathBuf) -> Self {
        Self { pasta, itens: Mutex::new(None) }
    }

    fn arquivos(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&self.pasta)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        v.sort();
        v
    }

    /// Lê os arquivos (uma linha ilegível é pulada) e apaga os meses que já passaram inteiros do prazo.
    fn ler(&self) -> VecDeque<Medida> {
        let corte = (agora_ms() as u64).saturating_sub(DIAS * 86_400_000);
        let mut v = VecDeque::new();
        for p in self.arquivos() {
            let mut no_prazo = false;
            for l in std::fs::read_to_string(&p).unwrap_or_default().lines() {
                if let Ok(m) = serde_json::from_str::<Medida>(l)
                    && m.inicio_unix_ms >= corte
                {
                    no_prazo = true;
                    v.push_back(m);
                    if v.len() > MAX_MEMORIA {
                        v.pop_front();
                    }
                }
            }
            if !no_prazo {
                let _ = std::fs::remove_file(&p);
            }
        }
        v
    }

    pub fn guardar(&self, m: Medida) {
        let linha = serde_json::to_string(&m).unwrap_or_default();
        // o mesmo cuidado do registro: nenhuma chave, nem vinda numa mensagem de erro
        let linha = crate::online::segredos::mascarar_conhecidas(&linha).into_owned();
        let mut g = self.itens.lock().unwrap();
        let itens = g.get_or_insert_with(|| self.ler());
        itens.push_back(serde_json::from_str(&linha).unwrap_or(m));
        if itens.len() > MAX_MEMORIA {
            itens.pop_front();
        }
        let mes = crate::registro::dia_de_hoje()[..7].to_string();
        let _ = std::fs::create_dir_all(&self.pasta);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.pasta.join(format!("{mes}.jsonl"))) {
            let _ = writeln!(f, "{linha}");
        }
    }

    /// Da mais nova para a mais antiga.
    pub fn listar(&self, desde_ms: u64, max: usize) -> Vec<Medida> {
        let mut g = self.itens.lock().unwrap();
        let itens = g.get_or_insert_with(|| self.ler());
        itens.iter().rev().filter(|m| m.inicio_unix_ms >= desde_ms).take(max).cloned().collect()
    }

    pub fn limpar(&self) -> Result<(), String> {
        let mut g = self.itens.lock().unwrap();
        for p in self.arquivos() {
            std::fs::remove_file(&p).map_err(|e| format!("não deu para apagar {}: {e}", p.display()))?;
        }
        *g = Some(VecDeque::new());
        Ok(())
    }

    pub fn pasta(&self) -> &Path {
        &self.pasta
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn guarda_reabre_e_limpa() {
        let p = std::env::temp_dir().join(format!("motor-llm-desempenho-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let agora = agora_ms() as u64;
        let m = |t: u64, id: &str| Medida { inicio_unix_ms: t, pedido_id: id.into(), modelo: "m".into(), ..Default::default() };
        let d = Desempenho::novo(p.clone());
        d.guardar(m(agora, "a"));
        d.guardar(Medida { online: Some(Medidas { tokens_saida: Some(3), ..Default::default() }), ..m(agora + 1, "b") });
        std::fs::write(p.join("2020-01.jsonl"), format!("{}\nlixo\n", serde_json::to_string(&m(1, "velha")).unwrap())).unwrap();
        let d = Desempenho::novo(p.clone());
        let l = d.listar(0, 10);
        assert_eq!(l.iter().map(|x| x.pedido_id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        assert!(!p.join("2020-01.jsonl").exists(), "o mês fora do prazo sai");
        // o que o provedor não informou continua sem valor, no JSON e no contrato
        let o = l[0].para_ex().metricas.unwrap().online.unwrap();
        assert_eq!((o.tokens_saida, o.tokens_entrada, o.custo_usd), (Some(3), None, None));
        assert!(l[1].para_ex().metricas.is_none());
        d.limpar().unwrap();
        assert!(Desempenho::novo(p.clone()).listar(0, 10).is_empty());
        let _ = std::fs::remove_dir_all(&p);
    }
}
