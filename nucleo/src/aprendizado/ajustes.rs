//! Ajustes MANUAIS: o que a pessoa muda por cima do que a tarefa aprendeu — somar um valor à nota de uma opção, travar
//! a nota, forçar ou proibir uma opção, e limitar a exploração. Ficam em `ajustes.json`, à parte das experiências:
//! tirar o ajuste devolve exatamente o valor aprendido, e sem ajuste nenhum o cálculo não passa por aqui.

use super::*;

const ARQUIVO: &str = "ajustes.json";
/// A escala é a do valor aprendido (±6): além disso, travar ou somar mais não muda nada que se perceba.
pub const LIMITE: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoAjuste {
    /// soma `valor` à nota final da opção (o aprendizado continua valendo por baixo)
    Somar,
    /// a nota da opção passa a ser `valor`, seja qual for o palpite e o aprendido
    Travar,
    /// sempre que ela estiver entre as opções, é a escolhida
    Forcar,
    /// nunca é escolhida (a não ser que todas as recebidas estejam proibidas)
    Proibir,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ajuste {
    pub tipo: TipoAjuste,
    /// só em somar e travar
    #[serde(default)]
    pub valor: f32,
    /// "manual" | "sugestao"
    #[serde(default)]
    pub origem: String,
    #[serde(default)]
    pub instante_ms: i64,
}

impl Ajuste {
    pub fn descricao(&self) -> String {
        let v = format!("{:+.2}", self.valor).replace('.', ",");
        match self.tipo {
            TipoAjuste::Somar => format!("soma {v}"),
            TipoAjuste::Travar => format!("travada em {v}"),
            TipoAjuste::Forcar => "forçada".into(),
            TipoAjuste::Proibir => "proibida".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub opcoes: BTreeMap<String, Ajuste>,
    /// teto da chance de explorar (0 a 1)
    pub exploracao_max: Option<f32>,
    /// sugestões recusadas → quantas experiências havia (elas só voltam com dados novos)
    pub recusadas: BTreeMap<String, u64>,
}

/// O que os ajustes fizeram numa decisão.
pub(super) struct Manual {
    pub proibida: Vec<bool>,
    pub forcada: bool,
    pub proibicao_ignorada: bool,
}

impl Ajustes {
    /// Nada que mude uma decisão.
    pub fn vazio(&self) -> bool {
        self.opcoes.is_empty() && self.exploracao_max.is_none()
    }

    /// Muda os logits das opções ajustadas. Sem ajuste, não toca em nada.
    pub(super) fn aplicar(&self, opcoes: &[String], logits: &mut [f64]) -> Manual {
        let mut m = Manual { proibida: vec![false; opcoes.len()], forcada: false, proibicao_ignorada: false };
        if self.opcoes.is_empty() {
            return m;
        }
        let tipo = |o: &String| self.opcoes.get(o).map(|a| a.tipo);
        for (o, l) in opcoes.iter().zip(logits.iter_mut()) {
            match self.opcoes.get(o) {
                Some(a) if a.tipo == TipoAjuste::Somar => *l += f64::from(a.valor),
                Some(a) if a.tipo == TipoAjuste::Travar => *l = f64::from(a.valor),
                _ => {}
            }
        }
        // a lista de opções é do cliente e muda a cada pedido: se só sobraram proibidas, a proibição não vale aqui —
        // melhor uma opção proibida do que nenhuma resposta (a decisão registra que foi assim)
        if opcoes.iter().all(|o| tipo(o) == Some(TipoAjuste::Proibir)) {
            m.proibicao_ignorada = true;
            return m;
        }
        m.forcada = opcoes.iter().any(|o| tipo(o) == Some(TipoAjuste::Forcar));
        for (i, o) in opcoes.iter().enumerate() {
            let fora = tipo(o) == Some(TipoAjuste::Proibir);
            m.proibida[i] = fora;
            if fora || (m.forcada && tipo(o) != Some(TipoAjuste::Forcar)) {
                logits[i] = f64::NEG_INFINITY;
            }
        }
        m
    }

    /// Os ajustes que valeram nestas opções, em texto (vão para o registro da decisão).
    pub(super) fn nesta_decisao(&self, opcoes: &[String], c: &Calculo) -> Vec<String> {
        let mut v: Vec<String> = opcoes.iter().filter_map(|o| self.opcoes.get(o).map(|a| format!("{o}: {}", a.descricao()))).collect();
        if c.proibicao_ignorada {
            v.push("proibição não aplicada: todas as opções recebidas estavam proibidas".into());
        }
        if let Some(t) = self.exploracao_max {
            v.push(format!("exploração limitada a {:.0}%", t * 100.0));
        }
        v
    }
}

pub(super) fn ler(pasta: &Path) -> Result<Ajustes, String> {
    let bytes = ler_ou_vazio(&pasta.join(ARQUIVO))?;
    if bytes.is_empty() {
        return Ok(Ajustes::default());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("o {} está corrompido ({e})", pasta.join(ARQUIVO).display()))
}

pub(super) fn gravar(pasta: &Path, a: &Ajustes) -> io::Result<()> {
    if *a == Ajustes::default() {
        return match fs::remove_file(pasta.join(ARQUIVO)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    gravar_atomico(&pasta.join(ARQUIVO), &serde_json::to_vec_pretty(a).unwrap_or_default(), true)
}

impl Tarefa {
    pub(super) fn gravar_ajustes(&self) -> Result<(), String> {
        gravar(&self.pasta, &self.ajustes).map_err(|e| erro_disco("gravar os ajustes", &self.pasta, &e))
    }

    /// As listas de opções diferentes que já passaram por esta tarefa.
    fn listas_de_opcoes(&self) -> HashSet<Vec<&str>> {
        self.exps
            .iter()
            .chain(self.registro.iter().map(|r| &r.d))
            .chain(self.abertas.values().map(|a| &a.d))
            .map(|d| {
                let mut v: Vec<&str> = d.opcoes.iter().map(String::as_str).collect();
                v.sort_unstable();
                v
            })
            .collect()
    }
}

impl Aprendizado {
    pub fn ajustes(&self, modelo: &str, tarefa: &str) -> Result<Ajustes, String> {
        self.com_tarefa(modelo, tarefa, |t| Ok(t.ajustes.clone()))
    }

    /// Põe (ou tira, com `None`) o ajuste de uma opção. Antes da PRIMEIRA mudança, cria um ponto de restauração.
    pub fn ajustar(&self, modelo: &str, tarefa: &str, opcao: &str, novo: Option<(TipoAjuste, f32)>, origem: &str) -> Result<Ajustes, String> {
        self.mudar_ajustes(modelo, tarefa, |t, a| {
            let Some((tipo, valor)) = novo else {
                a.opcoes.remove(opcao);
                return Ok(());
            };
            let listas = t.listas_de_opcoes();
            if !listas.iter().any(|l| l.contains(&opcao)) {
                return Err(format!("a tarefa nunca teve a opção \"{opcao}\""));
            }
            let com_valor = matches!(tipo, TipoAjuste::Somar | TipoAjuste::Travar);
            if com_valor && !(valor.is_finite() && valor.abs() <= LIMITE) {
                return Err(format!("o valor precisa ser um número de −{LIMITE} a +{LIMITE} (a escala do valor aprendido)"));
            }
            if tipo == TipoAjuste::Somar && valor == 0.0 {
                return Err("somar 0 não muda nada: para tirar o ajuste, use \"voltar ao aprendido\"".into());
            }
            let ajuste = Ajuste { tipo, valor: if com_valor { valor } else { 0.0 }, origem: origem.into(), instante_ms: agora_ms() };
            a.opcoes.insert(opcao.to_owned(), ajuste);
            if tipo == TipoAjuste::Proibir {
                let proibida = |o: &&str| a.opcoes.get(*o).is_some_and(|x| x.tipo == TipoAjuste::Proibir);
                if let Some(l) = listas.iter().find(|l| l.iter().all(proibida)) {
                    return Err(format!(
                        "não dá para proibir \"{opcao}\": quando o programa mandar só [{}], não sobraria nenhuma opção. Libere uma delas antes",
                        l.join(", ")
                    ));
                }
            }
            Ok(())
        })
    }

    /// Limita (ou solta, com `None`) a chance de explorar.
    pub fn limitar_exploracao(&self, modelo: &str, tarefa: &str, teto: Option<f32>) -> Result<Ajustes, String> {
        if teto.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
            return Err("o limite da exploração vai de 0% a 100%".into());
        }
        self.mudar_ajustes(modelo, tarefa, |_, a| {
            a.exploracao_max = teto;
            Ok(())
        })
    }

    /// Muda os ajustes de uma vez só: confere, cria o ponto se é a primeira mudança, grava e só então vale.
    pub(super) fn mudar_ajustes(
        &self,
        modelo: &str,
        tarefa: &str,
        f: impl FnOnce(&Tarefa, &mut Ajustes) -> Result<(), String>,
    ) -> Result<Ajustes, String> {
        self.com_tarefa(modelo, tarefa, |t| {
            if !t.tem_algo() {
                return Err(nao_existe(modelo, tarefa));
            }
            let mut novo = t.ajustes.clone();
            f(t, &mut novo)?;
            if t.ajustes.vazio() && !novo.vazio() {
                self.ponto_automatico(t, pontos::ANTES_DE_AJUSTAR)?;
            }
            t.garantir_pasta()?;
            let antigo = std::mem::replace(&mut t.ajustes, novo);
            if let Err(e) = t.gravar_ajustes() {
                t.ajustes = antigo;
                return Err(e);
            }
            Ok(t.ajustes.clone())
        })
    }
}
