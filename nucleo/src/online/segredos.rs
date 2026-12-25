//! Um lugar só para tirar segredos de qualquer coisa que o motor mostra, grava, exporta ou manda por gRPC.
//!
//! Toda chave que o motor abre (ou recebe para gravar) entra na lista `VISTAS` do processo; `mascarar` tira cada uma
//! delas de um texto, mais o que TEM CARA de chave (`sk-…`, `Bearer …`). O registro, as chamadas gravadas e as
//! exportações passam por aqui na saída: um provedor que devolva a chave no erro, num cabeçalho ou no meio do fluxo
//! não a faz vazar.

use super::http::limpar;
use std::borrow::Cow;
use std::sync::RwLock;

static VISTAS: RwLock<Vec<String>> = RwLock::new(Vec::new());

const MASCARA: &str = "***";

/// Lembra uma chave (enquanto o processo viver, mesmo que ela seja apagada ou trocada).
pub fn lembrar(chave: &str) {
    let chave = chave.trim();
    if chave.len() < 6 {
        return;
    }
    let mut v = VISTAS.write().unwrap_or_else(|e| e.into_inner());
    if !v.iter().any(|c| c == chave) {
        v.push(chave.to_string());
        // como ela aparece dentro de um texto JSON, se tiver aspas ou barras
        let json = serde_json::to_string(chave).unwrap_or_default();
        let dentro = json.trim_matches('"').to_string();
        if dentro != chave && !dentro.is_empty() {
            v.push(dentro);
        }
        // a mais longa primeiro: uma chave que contém outra não deixa resto
        v.sort_by_key(|c| std::cmp::Reverse(c.len()));
    }
}

/// Tira só as chaves conhecidas (barato: roda em cada item do registro).
pub fn mascarar_conhecidas(texto: &str) -> Cow<'_, str> {
    let v = VISTAS.read().unwrap_or_else(|e| e.into_inner());
    if !v.iter().any(|c| texto.contains(c.as_str())) {
        return Cow::Borrowed(texto);
    }
    Cow::Owned(v.iter().fold(texto.to_string(), |t, c| t.replace(c.as_str(), MASCARA)))
}

/// Tira as chaves conhecidas e o que tem cara de chave.
pub fn mascarar(texto: &str) -> String {
    limpar(&mascarar_conhecidas(texto), "")
}

/// `mascarar` em cada texto de um JSON (nos valores, não no texto serializado: ali um `\n` escapado esconderia o
/// começo de uma chave).
pub fn mascarar_json(v: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match v {
        Value::String(s) => Value::String(mascarar(s)),
        Value::Array(a) => Value::Array(a.iter().map(mascarar_json).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (mascarar(k), mascarar_json(x))).collect()),
        _ => v.clone(),
    }
}

/// O cabeçalho carrega segredo? (autorização, chaves, cookies, tokens de sessão)
pub fn cabecalho_secreto(nome: &str) -> bool {
    let n = nome.to_ascii_lowercase();
    if n.contains("ratelimit") || n.contains("rate-limit") {
        return false; // "x-ratelimit-remaining-tokens" é contagem, não segredo
    }
    n.contains("auth") || n.contains("cookie") || n.contains("key") || n.contains("secret") || n.contains("token") || n.contains("credential")
}

/// Os cabeçalhos prontos para mostrar: o valor dos secretos some por inteiro, os outros passam por `mascarar`.
pub fn cabecalhos(itens: &[(String, String)]) -> Vec<(String, String)> {
    itens.iter().map(|(k, v)| (k.clone(), if cabecalho_secreto(k) { MASCARA.to_string() } else { mascarar(v) })).collect()
}

/// A URL sem o que vier depois de `?` (alguns provedores aceitam a chave ali) e sem chave no caminho.
pub fn url(u: &str) -> String {
    let (base, consulta) = u.split_once('?').map_or((u, None), |(b, c)| (b, Some(c)));
    let base = mascarar(base);
    match consulta {
        None => base,
        Some(c) => {
            let partes: Vec<String> = c
                .split('&')
                .map(|p| match p.split_once('=') {
                    Some((k, _)) if cabecalho_secreto(k) || k.eq_ignore_ascii_case("sig") || k.to_ascii_lowercase().contains("signature") => {
                        format!("{k}={MASCARA}")
                    }
                    _ => mascarar(p),
                })
                .collect();
            format!("{base}?{}", partes.join("&"))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tira_chaves_conhecidas_e_cabecalhos() {
        let chave = "chave-sem-prefixo-0123456789";
        lembrar(chave);
        assert_eq!(mascarar(&format!("erro: {chave}!")), "erro: ***!");
        assert!(matches!(mascarar_conhecidas("nada aqui"), Cow::Borrowed(_)));
        assert_eq!(mascarar("Authorization: Bearer abcdefghijkl"), "Authorization: Bearer ***");
        let c = cabecalhos(&[
            ("Authorization".into(), "Bearer x".into()),
            ("x-api-key".into(), "y".into()),
            ("Set-Cookie".into(), "sessao=1".into()),
            ("x-ratelimit-remaining-tokens".into(), "900".into()),
            ("x-eco".into(), format!("v={chave}")),
        ]);
        let v: Vec<&str> = c.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(v, ["***", "***", "***", "900", "v=***"]);
        assert_eq!(url("https://a.b/c?key=123&x=1"), "https://a.b/c?key=***&x=1");
    }
}
