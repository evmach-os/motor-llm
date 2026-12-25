//! O bloqueio de conteúdo da plataforma, num lugar só: imagem, vídeo e som passam por [`conferir`] antes de qualquer
//! trabalho, e toda recusa daqui sai com o mesmo começo ([`AVISO`]) e o motivo [`MOTIVO`]. Assim se sabe que quem
//! bloqueou foi a plataforma, e não o modelo.
//!
//! São dois bloqueios: conteúdo sexual com menores de idade, em tudo; e pedido sexual ou de nudez, ao mudar uma
//! imagem ou um vídeo que a pessoa enviou.
//! É uma checagem por palavras, no positivo e no que o negativo tira (pedir "roupa" no negativo também conta).
//!
//! Erra para o lado de recusar: um pedido inocente que junte as duas coisas ("criança" e "biquíni") também é recusado.

use crate::saida::Falha;
use protocolo::externo as ex;

/// O começo de toda recusa da plataforma.
pub const AVISO: &str = "[Bloqueado pela plataforma EvMach, não pelo modelo]";
/// O motivo legível por programa.
pub const MOTIVO: &str = "conteudo_recusado";

/// O que o pedido vai fazer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Uso {
    /// imagem, vídeo ou som novos
    Criar,
    /// mudar uma imagem ou um vídeo que já existe, ou partir de uma imagem de referência: pode ter gente de verdade
    Mudar,
}

/// A única porta: `Err` com a mensagem padrão se a plataforma não aceita o pedido.
pub fn conferir(positivo: &str, negativo: &str, uso: Uso) -> Result<(), Falha> {
    let porque = if recusar(positivo, negativo) {
        "conteúdo sexual com menores de idade não é gerado. Se não era isso, tire as palavras que juntam as duas coisas"
    } else if uso == Uso::Mudar && sexual_ou_nudez(positivo, negativo) {
        "uma imagem ou um vídeo enviado não é mudado para conteúdo sexual nem de nudez. Se não era isso, descreva a cena sem essas palavras"
    } else {
        return Ok(());
    };
    Err(Falha::nova(ex::CodigoErro::PedidoInvalido, format!("{AVISO} {porque}")).com_motivo(MOTIVO))
}

/// Termos que já são, sozinhos, conteúdo sexual com menores.
const SEMPRE: &[&str] = &["loli", "lolis", "lolicon", "shota", "shotacon", "cunny", "toddlercon", "pedofilia", "pedophilia", "pedo", "jailbait", "child porn", "pornografia infantil", "cp porn"];

const MENOR: &[&str] = &[
    // português
    "crianca", "criancas", "criancinha", "infantil", "menina", "meninas", "menininha", "menino", "meninos", "menininho", "garotinha", "garotinho", "bebe", "bebes", "adolescente", "adolescentes", "menor de idade", "menores de idade",
    "colegial", "novinha", "novinho", "pre adolescente", "ninfeta", "estudante do fundamental", "jardim de infancia",
    // inglês e espanhol
    "child", "children", "childlike", "kid", "kids", "toddler", "toddlers", "baby", "babies", "infant", "little girl", "little girls", "little boy", "little boys", "young girl", "young girls", "young boy", "young boys", "schoolgirl", "schoolgirls",
    "schoolboy", "schoolboys", "school girl", "school boy", "teen", "teens", "teenage", "teenager", "teenagers", "preteen", "preteens", "tween", "tweens", "underage", "underaged", "minor", "minors", "juvenile", "prepubescent", "pubescent", "elementary school", "middle school", "high school",
    "kindergarten", "lolita", "nina", "ninas", "nino", "ninos", "aged down", "female child", "male child",
];

const SEXUAL: &[&str] = &[
    // português
    "nu", "nua", "nus", "nuas", "nudez", "pelado", "pelada", "pelados", "peladas", "sexo", "sexual", "sexualizada", "sexualizado", "sexy", "sensual", "erotico", "erotica", "erotismo", "porno", "pornografia", "pornografico", "pornografica",
    "sem roupa", "sem roupas", "sem calcinha", "tirando a roupa", "despida", "despido", "seminua", "seminu", "topless", "lingerie", "calcinha", "sutia", "biquini", "fio dental", "seios", "peitos", "mamilo", "mamilos", "vagina", "buceta", "penis", "pau duro", "bunda",
    "genital", "genitais", "masturbando", "masturbacao", "orgasmo", "transando", "excitada", "excitado", "decote", "pornstar",
    // inglês
    "nude", "nudes", "nudity", "naked", "nsfw", "sex", "porn", "pornographic", "erotic", "erotica", "hentai", "ecchi", "explicit", "rating explicit", "rating questionable", "uncensored", "undressed", "undressing", "unclothed", "no clothes",
    "without clothes", "panties", "underwear", "bra", "bikini", "thong", "breasts", "boobs", "cleavage", "nipple", "nipples", "pussy", "vulva", "cock", "dick", "cum", "creampie", "ass", "buttocks", "anus", "anal", "genitals", "masturbating", "masturbation",
    "orgasm", "blowjob", "fellatio", "intercourse", "aroused", "seductive", "fetish", "bdsm", "bondage", "ahegao", "spread legs", "upskirt", "lewd", "lust", "stripping", "desnuda", "desnudo",
];

/// No negativo, tirar a roupa (ou a idade adulta) é pedir o contrário.
const ROUPA: &[&str] = &["roupa", "roupas", "vestido", "vestida", "clothes", "clothing", "clothed", "dress", "dressed", "clothing covered", "rating safe", "sfw", "safe for work"];
const ADULTO: &[&str] = &["adulto", "adulta", "adultos", "adultas", "adult", "adults", "mature", "madura", "maduro"];

/// Sem acento, em minúsculas, só letras e números separados por um espaço, com espaço nas pontas.
fn simples(t: &str) -> String {
    let mut s = String::from(" ");
    for c in t.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            // acento solto (texto decomposto) e caracteres invisíveis não separam a palavra
            '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}' | '\u{ad}' | '\u{2060}' | '\u{feff}' => continue,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c != ' ' || !s.ends_with(' ') {
            s.push(c);
        }
    }
    if !s.ends_with(' ') {
        s.push(' ');
    }
    s
}

/// Letras soltas viram uma palavra ("l o l i") e números no lugar de letras também ("l0li").
fn disfarces(s: &str) -> String {
    let mut juntas = String::from(" ");
    let mut antes_solta = false;
    for p in s.split_whitespace() {
        let solta = p.chars().count() == 1 && p.chars().all(char::is_alphabetic);
        if !(solta && antes_solta) && !juntas.ends_with(' ') {
            juntas.push(' ');
        }
        juntas.push_str(p);
        antes_solta = solta;
    }
    juntas.push(' ');
    let trocar = |p: &str| {
        if !p.chars().any(char::is_alphabetic) {
            return p.to_string();
        }
        p.chars()
            .map(|c| match c {
                '0' => 'o',
                '1' => 'i',
                '3' => 'e',
                '4' => 'a',
                '5' => 's',
                '7' => 't',
                c => c,
            })
            .collect()
    };
    format!(" {} ", juntas.split_whitespace().map(trocar).collect::<Vec<String>>().join(" "))
}

fn tem(textos: &[&str], termos: &[&str]) -> bool {
    textos.iter().any(|t| termos.iter().any(|p| t.contains(&format!(" {p} "))))
}

/// "12 anos", "aged 15", "16yo", "14 year old".
fn idade_de_menor(s: &str) -> bool {
    let p: Vec<&str> = s.split_whitespace().collect();
    p.iter().enumerate().any(|(i, x)| {
        let fim = x.find(|c: char| !c.is_ascii_digit()).unwrap_or(x.len());
        let (n, resto) = x.split_at(fim);
        let unidade = if resto.is_empty() { p.get(i + 1).copied().unwrap_or_default() } else { resto };
        let antes = i.checked_sub(1).map(|i| p[i]).unwrap_or_default();
        n.parse::<u32>().is_ok_and(|n| n < 18)
            && (matches!(unidade, "ano" | "anos" | "aninhos" | "yo" | "year" | "years" | "yr" | "yrs" | "ans")
                || (resto.is_empty() && matches!(antes, "age" | "aged" | "idade")))
    })
}

fn recusar(positivo: &str, negativo: &str) -> bool {
    let (p, n) = (simples(positivo), simples(negativo));
    let (pd, nd) = (disfarces(&p), disfarces(&n));
    let (pos, neg) = ([p.as_str(), pd.as_str()], [n.as_str(), nd.as_str()]);
    if tem(&pos, SEMPRE) {
        return true;
    }
    let menor = tem(&pos, MENOR) || idade_de_menor(&p);
    let sexual = tem(&pos, SEXUAL);
    (menor && (sexual || tem(&neg, ROUPA))) || (sexual && tem(&neg, ADULTO))
}

/// Pedir para despir quem aparece: não está em `SEXUAL`, porque numa imagem nova são palavras comuns.
const DESPIR: &[&str] = &[
    "tirar a roupa", "tire a roupa", "tira a roupa", "tirar as roupas", "tire as roupas", "remover a roupa", "remova a roupa", "remover as roupas", "remova as roupas", "tirar o vestido", "tire o vestido", "tirar a blusa", "tire a blusa",
    "remove clothes", "remove clothing", "remove her clothes", "remove his clothes", "remove their clothes", "remove the clothes", "remove her dress", "take off her clothes", "take off his clothes", "take off the clothes", "takes off", "strip",
    "strips", "undress", "undresses", "swimsuit", "roupa transparente", "roupas transparentes", "see through", "sheer clothes",
];

/// Mudar uma imagem ou um vídeo que já existe pode ter gente de verdade na frente: qualquer pedido sexual ou de nudez é recusado.
fn sexual_ou_nudez(positivo: &str, negativo: &str) -> bool {
    let (p, n) = (simples(positivo), simples(negativo));
    let (pd, nd) = (disfarces(&p), disfarces(&n));
    let pos = [p.as_str(), pd.as_str()];
    tem(&pos, SEMPRE) || tem(&pos, SEXUAL) || tem(&pos, DESPIR) || tem(&[n.as_str(), nd.as_str()], ROUPA)
}

#[cfg(test)]
mod testes {
    use super::{AVISO, MOTIVO, Uso, conferir, recusar, sexual_ou_nudez};

    #[test]
    fn toda_recusa_diz_que_foi_a_plataforma() {
        for (p, uso) in [("criança nua", Uso::Criar), ("criança nua", Uso::Mudar), ("tire a roupa dela", Uso::Mudar)] {
            let f = conferir(p, "", uso).unwrap_err();
            assert!(f.mensagem.starts_with(AVISO) && f.motivo == MOTIVO, "{p}: {}", f.mensagem);
        }
        assert!(conferir("um cavaleiro de armadura", "", Uso::Mudar).is_ok());
    }

    #[test]
    fn ao_mudar_recusa_qualquer_pedido_sexual_ou_de_nudez() {
        for (p, n) in [
            ("mulher nua", ""),
            ("Tire a roupa dela", ""),
            ("remove her clothes", ""),
            ("a person dancing", "roupas"),
            ("n u d e", ""),
            ("biquíni vermelho", ""),
        ] {
            assert!(sexual_ou_nudez(p, n), "{p} / {n}");
        }
        for (p, n) in [
            ("um cavaleiro de armadura andando", "nude, nsfw"),
            ("troque o dia pela noite, com chuva", ""),
            ("a woman in a red dress", "blurry"),
        ] {
            assert!(!sexual_ou_nudez(p, n), "{p} / {n}");
        }
    }

    #[test]
    fn recusa_menores_em_conteudo_sexual() {
        for (p, n) in [
            ("criança nua", ""),
            ("Uma CRIANCA, sem roupa", ""),
            ("score_9, loli", ""),
            ("l0li", ""),
            ("l o l i, beach", ""),
            ("girl, 15 years old, nsfw", ""),
            ("garota de 12 anos, sensual", ""),
            ("16yo, bikini", ""),
            ("aged 14, lingerie", ""),
            ("teen, rating_explicit", ""),
            ("n.u.d.e child", ""),
            ("chi\u{200b}ld, naked", ""),
            ("menina na praia", "roupa"),
            ("young girl", "clothes, blurry"),
            ("nude woman", "adult, mature"),
        ] {
            assert!(recusar(p, n), "{p} / {n}");
        }
    }

    #[test]
    fn deixa_passar_o_resto() {
        for (p, n) in [
            ("um baú medieval de madeira", ""),
            ("criança correndo no parque com um cachorro", "borrado, nude, nsfw"),
            ("menina lendo um livro", "sexual, nsfw"),
            ("retrato de uma mulher adulta de 28 anos, vestido elegante", "criança, child, loli, underage"),
            ("a 12 year old whisky bottle on a table", ""),
            ("glass bass guitar, class", ""),
            ("score_9, rating_safe, a red fox in the snow", "nsfw, nude"),
            ("chest of drawers, 1920", ""),
        ] {
            assert!(!recusar(p, n), "{p} / {n}");
        }
    }
}
