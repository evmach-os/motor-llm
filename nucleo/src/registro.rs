//! O registro do motor: tudo o que acontece (modelos, pedidos, eventos de depuração) vai para a memória
//! (quem abre o painel depois vê o histórico), para o fluxo ao vivo do painel (SSE) e para um JSONL por dia
//! em `dados/registros/` (para comparar rodadas depois).
//!
//! Duas regras valem para tudo o que passa por aqui: as chaves dos provedores online saem do texto antes de qualquer
//! destino; e o CONTEÚDO dos pedidos online (prompts, respostas) não vai para o JSONL, que não tem prazo — ele mora
//! em `dados\online\chamadas`, com retenção, e pode ser desligado e apagado (`online/chamadas.rs`).

use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

const MAX_HISTORICO: usize = 100_000;

pub struct Registro {
    historico: Mutex<Vec<Value>>,
    ao_vivo: broadcast::Sender<String>,
    pasta: PathBuf,
    arquivo: Mutex<Option<(String, std::fs::File)>>,
    /// pedidos online desta execução → o conteúdo deles pode ficar na memória (para a tela)?
    online: Mutex<HashMap<String, bool>>,
}

/// Os campos que carregam o que a pessoa escreveu ou o modelo respondeu.
const CAMPOS_DE_CONTEUDO: [&str; 8] = ["texto", "pensamento", "resposta", "argumentos_json", "resultado", "sistema", "conteudo", "imagens"];

/// O item sem o conteúdo (ficam tipos, ids, tempos, tokens, motivos e mensagens de erro).
fn sem_conteudo(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            // a etapa "pedido para <provedor>" leva o corpo inteiro no detalhe
            let etapa_online = o.get("categoria").is_some_and(|c| c == "online") && o.contains_key("detalhe");
            Value::Object(
                o.iter()
                    .map(|(k, x)| {
                        let tira = CAMPOS_DE_CONTEUDO.contains(&k.as_str())
                            || (etapa_online && k == "detalhe" && x.as_str().is_some_and(|d| d.trim_start().starts_with('{') || d.len() > 400));
                        (k.clone(), if tira { Value::Null } else { sem_conteudo(x) })
                    })
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.iter().map(sem_conteudo).collect()),
        _ => v.clone(),
    }
}

pub fn agora_ms() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

impl Registro {
    pub fn novo(pasta: PathBuf) -> Self {
        let (ao_vivo, _) = broadcast::channel(16_384);
        Self { historico: Mutex::new(Vec::new()), ao_vivo, pasta, arquivo: Mutex::new(None), online: Mutex::new(HashMap::new()) }
    }

    /// Este pedido é online: o conteúdo dele não vai para o JSONL; na memória, só com `na_memoria`.
    pub fn marcar_online(&self, pedido_id: &str, na_memoria: bool) {
        self.online.lock().unwrap().insert(pedido_id.to_string(), na_memoria);
    }

    /// Tira da memória o conteúdo de todos os pedidos online (o "limpar" da depuração).
    pub fn esquecer_conteudo_online(&self) {
        let online = self.online.lock().unwrap();
        for item in self.historico.lock().unwrap().iter_mut() {
            if item["pedido_id"].as_str().is_some_and(|id| online.contains_key(id)) {
                *item = sem_conteudo(item);
            }
        }
    }

    /// Publica um item (ganha o carimbo `t`, em ms desde 1970).
    pub fn publicar(&self, mut item: Value) {
        if let Some(o) = item.as_object_mut() {
            o.entry("t").or_insert_with(|| Value::from(agora_ms() as u64));
        }
        let mut linha = item.to_string();
        if let std::borrow::Cow::Owned(limpa) = crate::online::segredos::mascarar_conhecidas(&linha) {
            linha = limpa;
            item = serde_json::from_str(&linha).unwrap_or_else(|_| serde_json::json!({ "tipo": "omitido" }));
        }
        let online = item["pedido_id"].as_str().and_then(|id| self.online.lock().unwrap().get(id).copied());
        let resumo = online.map(|_| sem_conteudo(&item));
        // a tela recebe tudo ao vivo (a Conversa precisa do texto); o que fica guardado segue a regra
        let _ = self.ao_vivo.send(linha.clone());
        let disco = match &resumo {
            Some(_) if item["tipo"] == "delta" => None,
            Some(r) => Some(r.to_string()),
            None => Some(linha),
        };
        if let (Some(false), Some(r)) = (online, resumo) {
            item = r;
        }
        {
            let mut h = self.historico.lock().unwrap();
            if h.len() >= MAX_HISTORICO {
                h.drain(..MAX_HISTORICO / 10);
            }
            h.push(item);
        }
        if let Some(l) = disco {
            self.gravar(&l);
        }
    }

    fn gravar(&self, linha: &str) {
        let dia = dia_de_hoje();
        let mut g = self.arquivo.lock().unwrap();
        if g.as_ref().map(|(d, _)| d != &dia).unwrap_or(true) {
            let caminho = self.pasta.join(format!("{dia}.jsonl"));
            *g = std::fs::OpenOptions::new().create(true).append(true).open(caminho).ok().map(|f| (dia, f));
        }
        if let Some((_, f)) = g.as_mut() {
            let _ = writeln!(f, "{linha}");
        }
    }

    pub fn historico(&self, desde: usize) -> (Vec<Value>, usize) {
        let h = self.historico.lock().unwrap();
        let ini = desde.min(h.len());
        (h[ini..].to_vec(), h.len())
    }

    pub fn assinar(&self) -> broadcast::Receiver<String> {
        self.ao_vivo.subscribe()
    }
}

/// O dia UTC como AAAA-MM-DD (sem depender de crate de data).
pub fn dia_de_hoje() -> String {
    let (a, m, d) = civil((agora_ms() / 1000) as i64 / 86_400);
    format!("{a:04}-{m:02}-{d:02}")
}

fn civil(dias: i64) -> (i64, u32, u32) {
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod testes {
    use serde_json::json;

    /// O conteúdo de um pedido online não vai para o JSONL; o de um local continua indo.
    #[test]
    fn conteudo_online_fora_do_disco() {
        let p = std::env::temp_dir().join(format!("motor-llm-registro-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        let r = super::Registro::novo(p.clone());
        r.marcar_online("on", true);
        r.marcar_online("off", false);
        for id in ["on", "off", "local"] {
            r.publicar(json!({ "tipo": "pedido", "pedido_id": id, "mensagens": [{ "papel": "user", "texto": format!("pergunta {id}") }] }));
            r.publicar(json!({ "tipo": "fim", "pedido_id": id, "texto": format!("resposta {id}"), "metricas": { "tokens_gerados": 3 } }));
        }
        let arquivo = std::fs::read_dir(&p).unwrap().next().unwrap().unwrap().path();
        let disco = std::fs::read_to_string(arquivo).unwrap();
        assert!(disco.contains("pergunta local") && !disco.contains("pergunta on") && !disco.contains("resposta on") && !disco.contains("resposta off"));
        assert!(disco.contains("tokens_gerados"), "as medidas continuam");
        let memoria = |r: &super::Registro| serde_json::to_string(&r.historico(0).0).unwrap();
        assert!(memoria(&r).contains("resposta on") && !memoria(&r).contains("resposta off"));
        r.esquecer_conteudo_online();
        assert!(!memoria(&r).contains("resposta on") && memoria(&r).contains("resposta local"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn data_civil() {
        assert_eq!(super::civil(0), (1970, 1, 1));
        assert_eq!(super::civil(20_806), (2026, 12, 19));
    }
}
