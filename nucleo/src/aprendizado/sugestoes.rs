//! Sugestões calculadas das experiências gravadas, cada uma com os números que a sustentam. Nada se aplica sozinho: a
//! pessoa aceita (vira um ajuste manual, que dá para tirar) ou recusa (não volta com os mesmos dados).

use super::ajustes::{Ajustes, TipoAjuste};
use super::*;

/// Retorno negativo: mínimo de vezes escolhida, e quanto das últimas precisa ter dado errado.
const MIN_NEGATIVO: usize = 20;
const FRACAO_NEGATIVA: f64 = 0.8;
/// Média pelo menos meio desvio abaixo de zero: uma opção só um pouco ruim não vira sugestão.
const DESVIOS_NEGATIVO: f64 = 0.5;
/// Pouco experimentada: oferecida em muitas decisões e quase nunca tentada.
const MIN_OFERTAS: usize = 50;
const MAX_VEZES: usize = 4;
/// Exploração alta demais: janela, fração que explorou e quanto ela perde para as escolhas normais.
const JANELA_EXPLORACAO: usize = 100;
const MIN_EXPLORADAS: usize = 20;
const FRACAO_EXPLORACAO: f64 = 0.30;
const TETO_SUGERIDO: f32 = 0.10;
/// Uma recusada só volta com pelo menos isto de experiências novas sobre o mesmo assunto.
const NOVAS_PARA_VOLTAR: u64 = 20;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Sugestao {
    pub id: String,
    /// retorno_negativo | pouco_experimentada | exploracao_alta
    pub tipo: &'static str,
    /// vazio na de exploração
    pub opcao: String,
    /// o que muda se aceitar, em texto
    pub proposta: String,
    pub motivo: String,
    /// (nome, valor) — os números do motivo
    pub numeros: Vec<(&'static str, String)>,
    /// o ajuste que o aceite cria
    pub ajuste: Option<TipoAjuste>,
    pub valor: f32,
    /// quantas experiências a sustentam (é o que se compara depois de recusar)
    pub amostra: u64,
}

fn br(v: f64) -> String {
    format!("{v:+.2}").replace('.', ",")
}

fn pct(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

fn calcular(exps: &[Decisao], a: &Ajustes) -> Vec<Sugestao> {
    let s = sigma(exps);
    // por opção: as recompensas de quando foi escolhida (na ordem) e quantas vezes foi oferecida
    let mut por_opcao: BTreeMap<&str, (Vec<f64>, usize)> = BTreeMap::new();
    for e in exps {
        for o in &e.opcoes {
            por_opcao.entry(o).or_default().1 += 1;
        }
        por_opcao.entry(&e.escolhida).or_default().0.push(f64::from(e.recompensa));
    }
    let media = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let mut saida = Vec::new();
    for (&o, (g, ofertas)) in &por_opcao {
        // o que a pessoa já decidiu à mão não se discute de novo
        if a.opcoes.contains_key(o) {
            continue;
        }
        let recentes = &g[g.len().saturating_sub(MIN_NEGATIVO)..];
        let ruins = recentes.iter().filter(|x| **x < 0.0).count() as f64 / recentes.len().max(1) as f64;
        if g.len() >= MIN_NEGATIVO && media(g) <= -DESVIOS_NEGATIVO * s && ruins >= FRACAO_NEGATIVA {
            saida.push(Sugestao {
                id: format!("retorno_negativo:{o}"),
                tipo: "retorno_negativo",
                opcao: o.into(),
                proposta: format!("somar −2 à nota de \"{o}\" (ela passa a ser escolhida bem menos, em qualquer situação)"),
                motivo: format!("\"{o}\" vem dando errado de forma constante."),
                numeros: vec![
                    ("vezes escolhida", g.len().to_string()),
                    ("recompensa média", br(media(g))),
                    ("negativas nas últimas 20", pct(ruins)),
                    ("desvio-padrão da tarefa", br(s).trim_start_matches('+').into()),
                ],
                ajuste: Some(TipoAjuste::Somar),
                valor: -2.0,
                amostra: g.len() as u64,
            });
        } else if *ofertas >= MIN_OFERTAS && g.len() <= MAX_VEZES && media(g) >= 0.0 {
            saida.push(Sugestao {
                id: format!("pouco_experimentada:{o}"),
                tipo: "pouco_experimentada",
                opcao: o.into(),
                proposta: format!("somar +1,5 à nota de \"{o}\" até haver experiência dela (depois, tire o ajuste)"),
                motivo: format!("\"{o}\" quase nunca foi tentada: o motor não sabe se ela é boa ou ruim."),
                numeros: vec![
                    ("vezes oferecida", ofertas.to_string()),
                    ("vezes escolhida", g.len().to_string()),
                    ("recompensa média", if g.is_empty() { "sem dados".into() } else { br(media(g)) }),
                ],
                ajuste: Some(TipoAjuste::Somar),
                valor: 1.5,
                amostra: *ofertas as u64,
            });
        }
    }
    let janela = &exps[exps.len().saturating_sub(JANELA_EXPLORACAO)..];
    let recompensas = |explorou: bool| janela.iter().filter(|e| e.explorou == explorou).map(|e| f64::from(e.recompensa)).collect::<Vec<_>>();
    let (exploradas, normais) = (recompensas(true), recompensas(false));
    let fracao = exploradas.len() as f64 / janela.len().max(1) as f64;
    if a.exploracao_max.is_none()
        && janela.len() == JANELA_EXPLORACAO
        && exploradas.len() >= MIN_EXPLORADAS
        && normais.len() >= MIN_EXPLORADAS
        && fracao >= FRACAO_EXPLORACAO
        && media(&normais) - media(&exploradas) >= DESVIOS_NEGATIVO * s
    {
        saida.push(Sugestao {
            id: "exploracao_alta".into(),
            tipo: "exploracao_alta",
            opcao: String::new(),
            proposta: format!("limitar a exploração a {} das decisões", pct(f64::from(TETO_SUGERIDO))),
            motivo: "O motor explora muito, e as escolhas exploradas rendem bem menos que as normais.".into(),
            numeros: vec![
                ("exploração nas últimas 100", pct(fracao)),
                ("recompensa média explorando", br(media(&exploradas))),
                ("recompensa média nas normais", br(media(&normais))),
            ],
            ajuste: None,
            valor: TETO_SUGERIDO,
            amostra: exps.len() as u64,
        });
    }
    saida.retain(|x| a.recusadas.get(&x.id).is_none_or(|&n| x.amostra >= n + NOVAS_PARA_VOLTAR));
    saida
}

impl Aprendizado {
    pub fn sugestoes(&self, modelo: &str, tarefa: &str) -> Result<Vec<Sugestao>, String> {
        self.com_tarefa(modelo, tarefa, |t| Ok(calcular(&t.exps, &t.ajustes)))
    }

    /// Aplica a sugestão como um ajuste manual. Os números são refeitos agora: se ela deixou de valer, avisa.
    pub fn aceitar_sugestao(&self, modelo: &str, tarefa: &str, id: &str) -> Result<Ajustes, String> {
        let s = self.achar_sugestao(modelo, tarefa, id)?;
        match s.ajuste {
            Some(tipo) => self.ajustar(modelo, tarefa, &s.opcao, Some((tipo, s.valor)), "sugestao"),
            None => self.limitar_exploracao(modelo, tarefa, Some(s.valor)),
        }
    }

    pub fn recusar_sugestao(&self, modelo: &str, tarefa: &str, id: &str) -> Result<Ajustes, String> {
        let s = self.achar_sugestao(modelo, tarefa, id)?;
        self.mudar_ajustes(modelo, tarefa, |_, a| {
            a.recusadas.insert(s.id.clone(), s.amostra);
            Ok(())
        })
    }

    fn achar_sugestao(&self, modelo: &str, tarefa: &str, id: &str) -> Result<Sugestao, String> {
        let lista = self.sugestoes(modelo, tarefa)?;
        lista.into_iter().find(|s| s.id == id).ok_or_else(|| "essa sugestão não vale mais com os dados de agora".into())
    }
}
