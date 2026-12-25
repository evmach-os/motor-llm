//! O que a tela lembra entre uma abertura e outra (ex.: a última aba de Modelos), em `dados\tela.json`.
//!
//! Não dá para usar o `localStorage` do navegador: o painel sobe numa porta livre a cada abertura do app, e o
//! navegador trata cada porta como outro site — a preferência sumiria.

use std::collections::BTreeMap;
use std::path::Path;

pub type Preferencias = BTreeMap<String, String>;

const MAX_CHAVES: usize = 100;
const MAX_VALOR: usize = 200;

/// Arquivo ausente ou inválido = nada lembrado.
pub fn ler(dados: &Path) -> Preferencias {
    std::fs::read_to_string(dados.join("tela.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Grava as chaves recebidas por cima das que já existem (valor vazio = esquece a chave).
pub fn gravar(dados: &Path, novas: Preferencias) -> Result<Preferencias, String> {
    let mut p = ler(dados);
    for (k, v) in novas {
        if k.is_empty() || k.len() > 60 || v.len() > MAX_VALOR {
            return Err(format!("preferência inválida: \"{}\"", k.chars().take(60).collect::<String>()));
        }
        if v.is_empty() {
            p.remove(&k);
        } else {
            p.insert(k, v);
        }
    }
    if p.len() > MAX_CHAVES {
        return Err(format!("preferências demais (no máximo {MAX_CHAVES})"));
    }
    let tmp = dados.join("tela.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&p).unwrap_or_default())
        .and_then(|()| std::fs::rename(&tmp, dados.join("tela.json")))
        .map_err(|e| format!("não deu para gravar tela.json: {e}"))?;
    Ok(p)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn lembra_junta_e_esquece() {
        let d = std::env::temp_dir().join(format!("motor-llm-tela-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert!(ler(&d).is_empty());
        gravar(&d, [("aba_modelos".to_string(), "online".to_string())].into()).unwrap();
        gravar(&d, [("outra".to_string(), "x".to_string())].into()).unwrap();
        assert_eq!(ler(&d).get("aba_modelos").map(String::as_str), Some("online"));
        gravar(&d, [("outra".to_string(), String::new())].into()).unwrap();
        assert_eq!(ler(&d).len(), 1);
        assert!(gravar(&d, [("x".to_string(), "y".repeat(500))].into()).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
