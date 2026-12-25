//! As vozes salvas, em `dados\vozes\<id>\`: `voz.json` e os WAV de referência, vários por emoção (para os motores locais:
//! eles imitam a gravação, e a emoção vem dela). Uma voz é a MESMA personagem em todo lugar: ela diz qual é em cada provedor (`online`) e tem as
//! referências para os locais. Assim a reserva fala com a mesma personagem, ou não fala.
//!
//! As referências ficam neste computador: nenhum provedor online as recebe.

use super::{EMOCOES, Emocao, provedores};
use crate::registro::agora_ms;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_VOZES: usize = 200;
/// A tomada de uma emoção em que ninguém escolheu outra. A boa depende da gravação, do modelo e da emoção: quem ouve decide.
pub const SEMENTE: u32 = 20;
const MAX_POR_EMOCAO: usize = 10;
pub const MAX_REFERENCIA: usize = 20 << 20;
/// Medido nos dois modelos locais: com 14,1 s falam, com 15,2 s devolvem áudio vazio.
const SEGUNDOS: std::ops::RangeInclusive<f64> = 2.0..=14.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Referencia {
    pub id: String,
    /// o que é dito no áudio (os modelos locais precisam disso para imitar)
    pub transcricao: String,
    /// quem gravou, ou de onde veio
    pub origem: String,
    pub licenca: String,
    pub duracao_ms: u32,
    /// quando a pessoa declarou que a voz é inventada ou autorizada
    pub autorizada_em_ms: u64,
    /// a pessoa disse que a voz é sintética ou inventada (ou que é de alguém real); `None` = não disse
    pub sintetica: Option<bool>,
}

/// De quem a voz soa. Quem usa (um mod, um jogo) casa com o personagem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Genero {
    // os nomes de antes continuam abrindo
    #[serde(alias = "homem")]
    Masculino,
    #[serde(alias = "mulher")]
    Feminino,
    #[serde(alias = "outro")]
    Outros,
}

impl Genero {
    pub fn nome(self) -> &'static str {
        match self {
            Genero::Masculino => "masculino",
            Genero::Feminino => "feminino",
            Genero::Outros => "outros",
        }
    }
}

/// A idade que a voz aparenta.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Faixa {
    Adolescente,
    Jovem,
    Adulto,
    Idoso,
}

impl Faixa {
    pub fn nome(self) -> &'static str {
        match self {
            Faixa::Adolescente => "adolescente",
            Faixa::Jovem => "jovem",
            Faixa::Adulto => "adulto",
            Faixa::Idoso => "idoso",
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Voz {
    pub id: String,
    pub nome: String,
    pub idioma: String,
    /// o modelo para o qual foi criada (local, ou `provedor:modelo`)
    pub modelo: String,
    /// `None` = não informado
    pub genero: Option<Genero>,
    pub faixa: Option<Faixa>,
    /// provedor → a voz lá
    pub online: BTreeMap<String, String>,
    /// emoção → gravações atuadas nela
    pub referencias: BTreeMap<Emocao, Vec<Referencia>>,
    /// modelo → emoção → a tomada escolhida: a mesma semente soa diferente em cada modelo. As que faltam usam [`SEMENTE`]
    pub sementes: BTreeMap<String, BTreeMap<Emocao, u32>>,
    pub criada_ms: u64,
    /// sobe a cada mudança: as falas guardadas na memória deixam de valer
    pub versao: u32,
}

impl Voz {
    pub fn semente(&self, modelo: &str, e: Emocao) -> u32 {
        self.sementes.get(modelo).and_then(|m| m.get(&e)).copied().unwrap_or(SEMENTE)
    }
}

/// De onde veio uma voz, para quem a usa dar o crédito e respeitar a licença (`VozSalva` no contrato).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Procedencia {
    /// uma por linha, sem repetir
    pub origem: String,
    pub licenca: String,
    pub autorizada: bool,
    pub sintetica: Option<bool>,
}

impl Voz {
    /// Junta a procedência de todas as gravações. Na dúvida, o lado que restringe: basta uma sem declaração para a voz não ser
    /// autorizada, e uma de alguém real para ela não ser sintética.
    pub fn procedencia(&self) -> Procedencia {
        let refs: Vec<&Referencia> = self.referencias.values().flatten().collect();
        let juntar = |campo: fn(&Referencia) -> &str| {
            let mut l: Vec<String> = Vec::new();
            for r in &refs {
                // a quebra de linha separa uma da outra: dentro de uma, vira espaço
                let t = campo(r).split_whitespace().collect::<Vec<_>>().join(" ");
                if !t.is_empty() && !l.contains(&t) {
                    l.push(t);
                }
            }
            l.join("\n")
        };
        Procedencia {
            origem: juntar(|r| &r.origem),
            licenca: juntar(|r| &r.licenca),
            autorizada: !refs.is_empty() && refs.iter().all(|r| r.autorizada_em_ms > 0),
            sintetica: match () {
                _ if refs.iter().any(|r| r.sintetica == Some(false)) => Some(false),
                _ if !refs.is_empty() && refs.iter().all(|r| r.sintetica == Some(true)) => Some(true),
                _ => None,
            },
        }
    }
}

/// O que acompanha um áudio importado.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct NovaReferencia {
    pub emocao: String,
    pub transcricao: String,
    pub origem: String,
    pub licenca: String,
    /// a pessoa declarou que a voz é inventada ou autorizada
    pub autorizada: bool,
    /// sintética ou inventada, ou de alguém real; `None` = a pessoa não disse
    pub sintetica: Option<bool>,
}

/// O que a tela manda para criar (id vazio) ou mudar uma voz.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Rascunho {
    pub id: String,
    pub nome: String,
    pub idioma: String,
    pub modelo: String,
    pub genero: Option<Genero>,
    pub faixa: Option<Faixa>,
    pub online: BTreeMap<String, String>,
}

#[derive(Default)]
struct Estado {
    vozes: BTreeMap<String, Voz>,
    padrao: String,
}

pub struct Vozes {
    pasta: PathBuf,
    estado: Mutex<Estado>,
}

/// O id vira nome de pasta.
fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 80 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn gravar(caminho: &Path, dados: &[u8]) -> Result<(), String> {
    let tmp = caminho.with_extension("tmp");
    std::fs::write(&tmp, dados).and_then(|()| std::fs::rename(&tmp, caminho)).map_err(|e| format!("não deu para gravar {}: {e}", caminho.display()))
}

impl Vozes {
    pub fn abrir(dados: &Path) -> Self {
        let pasta = dados.join("vozes");
        let vozes: BTreeMap<String, Voz> = std::fs::read_dir(&pasta)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let v: Voz = serde_json::from_slice(&std::fs::read(e.path().join("voz.json")).ok()?).ok()?;
                (id_valido(&v.id) && e.file_name().to_string_lossy() == v.id).then(|| (v.id.clone(), v))
            })
            .collect();
        let padrao = std::fs::read(pasta.join("padrao.json")).ok().and_then(|b| serde_json::from_slice::<String>(&b).ok()).unwrap_or_default();
        Self { pasta, estado: Mutex::new(Estado { vozes, padrao }) }
    }

    /// Por nome.
    pub fn listar(&self) -> Vec<Voz> {
        let mut v: Vec<Voz> = self.estado.lock().unwrap().vozes.values().cloned().collect();
        v.sort_by(|a, b| a.nome.to_lowercase().cmp(&b.nome.to_lowercase()).then(a.id.cmp(&b.id)));
        v
    }

    /// Vazio = nenhuma voz.
    pub fn padrao(&self) -> String {
        let e = self.estado.lock().unwrap();
        if e.vozes.contains_key(&e.padrao) { e.padrao.clone() } else { String::new() }
    }

    /// A voz pedida, ou a padrão.
    pub fn achar(&self, id: &str) -> Option<Voz> {
        let e = self.estado.lock().unwrap();
        e.vozes.get(if id.is_empty() { e.padrao.as_str() } else { id }).cloned()
    }

    fn mudar(&self, id: &str, f: impl FnOnce(&mut Voz) -> Result<(), String>) -> Result<Voz, String> {
        let mut e = self.estado.lock().unwrap();
        let mut v = e.vozes.get(id).cloned().ok_or("esta voz não existe")?;
        f(&mut v)?;
        v.versao += 1;
        gravar(&self.pasta.join(id).join("voz.json"), &serde_json::to_vec_pretty(&v).unwrap_or_default())?;
        e.vozes.insert(id.into(), v.clone());
        Ok(v)
    }

    pub fn gravar(&self, r: Rascunho) -> Result<Voz, String> {
        let nome = r.nome.trim().to_string();
        if nome.is_empty() || nome.chars().count() > 60 || nome.chars().any(char::is_control) {
            return Err("dê um nome de até 60 letras à voz".into());
        }
        let idioma = if r.idioma.trim().is_empty() { "pt-BR".to_string() } else { r.idioma.trim().to_string() };
        if idioma.len() > 20 || !idioma.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(format!("idioma inválido: \"{idioma}\" (ex.: pt-BR)"));
        }
        let mut online = BTreeMap::new();
        for (p, v) in r.online {
            let (p, v) = (p.trim().to_string(), v.trim().to_string());
            if v.is_empty() {
                continue;
            }
            let nome = provedores::provedor(&p).ok_or_else(|| format!("provedor de voz desconhecido: {p}"))?.nome;
            if !provedores::id_de_voz_valido(&v) {
                return Err(format!("{nome}: o id da voz só pode ter letras, números, ponto, hífen e sublinhado"));
            }
            online.insert(p, v);
        }
        let modelo = r.modelo.trim().to_string();
        super::conferir_nome(&modelo)?;
        if let Some((p, _)) = provedores::separar(&modelo)
            && !online.contains_key(p.id)
        {
            return Err(format!("diga qual é a voz na {}", p.nome));
        }
        let aplicar = move |v: &mut Voz| {
            (v.nome, v.idioma, v.modelo, v.online) = (nome, idioma, modelo, online);
            (v.genero, v.faixa) = (r.genero, r.faixa);
            Ok(())
        };
        if !r.id.is_empty() {
            return self.mudar(&r.id, aplicar);
        }
        let id = format!("voz-{}", crate::online::chamadas::novo_id());
        {
            let mut e = self.estado.lock().unwrap();
            if e.vozes.len() >= MAX_VOZES {
                return Err(format!("já há {MAX_VOZES} vozes: apague alguma antes"));
            }
            std::fs::create_dir_all(self.pasta.join(&id)).map_err(|e| format!("não deu para criar a pasta da voz: {e}"))?;
            e.vozes.insert(id.clone(), Voz { id: id.clone(), criada_ms: agora_ms() as u64, ..Default::default() });
        }
        let r = self.mudar(&id, aplicar);
        match &r {
            // a primeira voz já serve: ninguém precisa descobrir que falta escolher
            Ok(_) if self.padrao().is_empty() => self.escolher(&id)?,
            Ok(_) => {}
            Err(_) => {
                self.estado.lock().unwrap().vozes.remove(&id);
                let _ = std::fs::remove_dir(self.pasta.join(&id));
            }
        }
        r
    }

    /// A tomada que vale daqui em diante para a emoção, naquele modelo.
    pub fn escolher_semente(&self, id: &str, modelo: &str, emocao: &str, semente: u32) -> Result<Voz, String> {
        super::conferir_nome(modelo)?;
        let e = Emocao::ler(emocao)?;
        self.mudar(id, |v| {
            v.sementes.entry(modelo.into()).or_default().insert(e, semente);
            Ok(())
        })
    }

    pub fn escolher(&self, id: &str) -> Result<(), String> {
        let mut e = self.estado.lock().unwrap();
        if !e.vozes.contains_key(id) {
            return Err("esta voz não existe".into());
        }
        gravar(&self.pasta.join("padrao.json"), &serde_json::to_vec(id).unwrap_or_default())?;
        e.padrao = id.into();
        Ok(())
    }

    pub fn apagar(&self, id: &str) -> Result<(), String> {
        let mut e = self.estado.lock().unwrap();
        let v = e.vozes.get(id).cloned().ok_or("esta voz não existe")?;
        // só o que é nosso: o que a pessoa colou na pasta fica
        let pasta = self.pasta.join(id);
        std::fs::remove_file(pasta.join("voz.json")).map_err(|e| format!("não deu para apagar a voz: {e}"))?;
        for (emocao, l) in &v.referencias {
            l.iter().for_each(|r| drop(std::fs::remove_file(self.arquivo(&v, *emocao, r))));
        }
        let _ = std::fs::remove_dir(&pasta); // só sai vazia
        e.vozes.remove(id);
        Ok(())
    }

    // ─── referências ─────────────────────────────────────────────────────────────────────────────

    pub fn arquivo(&self, v: &Voz, emocao: Emocao, r: &Referencia) -> PathBuf {
        self.pasta.join(&v.id).join(nome_do_arquivo(emocao, &r.id))
    }

    /// O WAV de uma referência, pelo id dela.
    pub fn referencia(&self, voz: &str, id: &str) -> Option<PathBuf> {
        let v = self.achar(voz).filter(|_| !voz.is_empty())?;
        v.referencias.iter().find_map(|(e, l)| l.iter().find(|r| r.id == id).map(|r| self.arquivo(&v, *e, r)))
    }

    /// Acrescenta um WAV às referências da emoção (mono, 16 bits, sem os metadados do arquivo). Sem a declaração de que a
    /// voz é inventada ou autorizada, e sem dizer de onde ela veio, nada é guardado.
    pub fn guardar_referencia(&self, id: &str, wav: &[u8], n: &NovaReferencia) -> Result<Voz, String> {
        if !n.autorizada {
            return Err("só use vozes inventadas ou com a autorização de quem fala: confirme isso para importar".into());
        }
        let emocao = Emocao::ler(&n.emocao)?;
        if wav.len() > MAX_REFERENCIA {
            return Err("o áudio é grande demais (até 20 MB)".into());
        }
        let campo = |t: &str, max: usize, falta: &str| match t.trim() {
            "" => Err(falta.to_string()),
            t if t.chars().count() > max => Err(format!("texto longo demais (até {max} caracteres)")),
            t => Ok(t.to_string()),
        };
        let transcricao = campo(&n.transcricao, 1000, "escreva o que é dito no áudio")?;
        let origem = campo(&n.origem, 300, "diga a origem do áudio (quem gravou, ou o endereço)")?;
        let licenca = campo(&n.licenca, 300, "diga a licença ou a autorização do áudio")?;
        let (taxa, amostras) = crate::fala::ler_wav_mono(wav)?;
        let segundos = amostras.len() as f64 / f64::from(taxa);
        if !SEGUNDOS.contains(&segundos) {
            return Err(format!("o áudio tem {segundos:.1} s: use de {:.0} a {:.0} s", SEGUNDOS.start(), SEGUNDOS.end()));
        }
        let pcm: Vec<u8> = amostras.iter().flat_map(|a| ((a.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
        let r = Referencia { id: crate::online::chamadas::novo_id(), transcricao, origem, licenca, duracao_ms: (segundos * 1000.0) as u32, autorizada_em_ms: agora_ms() as u64, sintetica: n.sintetica };
        let arquivo = self.pasta.join(id).join(nome_do_arquivo(emocao, &r.id));
        self.mudar(id, |v| {
            let l = v.referencias.entry(emocao).or_default();
            if l.len() >= MAX_POR_EMOCAO {
                return Err(format!("já há {MAX_POR_EMOCAO} gravações desta emoção: apague alguma antes"));
            }
            gravar(&arquivo, &super::wav(taxa, &pcm))?;
            l.push(r);
            Ok(())
        })
    }

    /// Corrige o que é dito numa gravação já salva.
    pub fn corrigir_transcricao(&self, id: &str, referencia: &str, texto: &str) -> Result<Voz, String> {
        let texto = texto.trim();
        if texto.is_empty() || texto.chars().count() > 1000 {
            return Err("escreva o que é dito no áudio (até 1000 caracteres)".into());
        }
        self.mudar(id, |v| {
            let r = v.referencias.values_mut().flatten().find(|r| r.id == referencia).ok_or("a voz não tem esta referência")?;
            r.transcricao = texto.into();
            Ok(())
        })
    }

    pub fn apagar_referencia(&self, id: &str, referencia: &str) -> Result<Voz, String> {
        let arquivo = self.referencia(id, referencia).ok_or("a voz não tem esta referência")?;
        self.mudar(id, |v| {
            v.referencias.values_mut().for_each(|l| l.retain(|r| r.id != referencia));
            v.referencias.retain(|_, l| !l.is_empty());
            match std::fs::remove_file(&arquivo) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("não deu para apagar a referência: {e}")),
                _ => Ok(()),
            }
        })
    }
}

pub(super) fn nome_do_arquivo(emocao: Emocao, id: &str) -> String {
    format!("{}-{id}.wav", emocao.nome())
}

pub fn emocoes_com_referencia(v: &Voz) -> Vec<String> {
    EMOCOES.iter().filter(|e| v.referencias.contains_key(e)).map(|e| e.nome().to_string()).collect()
}
