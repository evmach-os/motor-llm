//! O Whisper inventa texto quando não há fala: legendas de vídeos do treino, "obrigado", repetições. Estas regras
//! derrubam o que é quase certo ser invenção; o resto passa com a confiança para quem chama decidir.

use crate::Transcricao;

/// Frases que o Whisper escreve no silêncio (vêm de legendas do treino). Comparadas sem acento, caixa e pontuação.
const INVENTADAS: &[&str] = &[
    "amara org",
    "legendas pela comunidade",
    "legenda adriana zanotto",
    "legendado por",
    "transcricao e legendas",
    "obrigado por assistir",
    "obrigada por assistir",
    "inscreva se no canal",
    "nao se esqueca de se inscrever",
    "deixe seu like",
    "ate o proximo video",
    "thanks for watching",
    "subtitles by",
];

fn simples(texto: &str) -> String {
    let mut s = String::new();
    for c in texto.to_lowercase().chars() {
        s.push(match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        });
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Só marcação de som, sem palavra: "[Música]", "(risos)", "♪".
fn so_marcacao(texto: &str) -> bool {
    let mut fora = String::new();
    let mut dentro = 0i32;
    for c in texto.chars() {
        match c {
            '[' | '(' | '*' if dentro == 0 => dentro = 1,
            ']' | ')' | '*' => dentro = 0,
            _ if dentro == 0 => fora.push(c),
            _ => {}
        }
    }
    !fora.chars().any(char::is_alphanumeric)
}

/// Uma ou duas palavras repetidas sem parar ("não, não, não, não, não…"), ou uma letra só ("Oooooooo").
fn repetido(simples: &str) -> bool {
    let letras: Vec<char> = simples.chars().collect();
    if letras.windows(8).any(|w| w.iter().all(|c| *c == w[0])) {
        return true;
    }
    let p: Vec<&str> = simples.split(' ').collect();
    let distintas: std::collections::HashSet<&&str> = p.iter().collect();
    p.len() >= 8 && distintas.len() * 4 <= p.len()
}

/// Por que esta transcrição não deve ser usada (`None` = usar): `vazia` | `sem_fala` | `inventada` | `confianca_baixa`.
pub fn motivo_para_descartar(t: &Transcricao) -> Option<&'static str> {
    let s = simples(&t.texto);
    if s.is_empty() || so_marcacao(&t.texto) {
        return Some("vazia");
    }
    if INVENTADAS.iter().any(|f| s.contains(f)) || repetido(&s) {
        return Some("inventada");
    }
    if t.sem_fala > 0.5 && t.confianca < 0.6 {
        return Some("sem_fala");
    }
    (t.confianca < 0.31).then_some("confianca_baixa")
}

#[cfg(test)]
mod testes {
    use super::*;

    fn t(texto: &str, confianca: f32, sem_fala: f32) -> Option<&'static str> {
        motivo_para_descartar(&Transcricao { texto: texto.into(), confianca, sem_fala, idioma: "pt".into() })
    }

    #[test]
    fn derruba_invencao_e_deixa_fala() {
        assert_eq!(t(" ", 0.9, 0.0), Some("vazia"));
        assert_eq!(t("[Música]", 0.9, 0.0), Some("vazia"));
        assert_eq!(t("Legendas pela comunidade Amara.org", 0.95, 0.1), Some("inventada"));
        assert_eq!(t("não não não não não não não não", 0.9, 0.0), Some("inventada"));
        assert_eq!(t("Oooooooooooooo", 0.93, 0.0), Some("inventada"));
        assert_eq!(t("obrigado", 0.4, 0.8), Some("sem_fala"));
        assert_eq!(t("blá", 0.2, 0.1), Some("confianca_baixa"));
        assert_eq!(t("Nova, vem comigo.", 0.8, 0.05), None);
        assert_eq!(t("para", 0.5, 0.2), None);
        assert_eq!(t("não, não, para!", 0.8, 0.0), None);
    }
}
