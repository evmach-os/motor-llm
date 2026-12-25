//! O que a tarefa aprendeu, para a tela: a matriz situação × opção e de onde veio cada célula.
//!
//! O motor não guarda pesos. A cada decisão ele procura as experiências parecidas e calcula o VALOR de cada opção:
//! 2 × recompensa média (ponderada pela semelhança à quarta) ÷ σ da tarefa, limitado a ±6. A matriz mostra esse mesmo
//! número, calculado agora pela mesma conta, em situações que já aconteceram.
//!
//! **Como agrupa:** situações iguais ou quase (cosseno ≥ [`SEMELHANCA_DO_GRUPO`] entre os resumos, centrados na média da
//! tarefa — a mesma medida da decisão) viram uma linha; quem representa a linha é a mais recente. O valor da célula é o
//! que o motor daria à opção NESSA situação; por isso ela pode ter experiências de linhas vizinhas também.

use super::*;

pub const SEMELHANCA_DO_GRUPO: f32 = 0.9;
/// Linhas da matriz: as situações mais recentes. O que não coube é contado, não escondido.
const MAX_LINHAS: usize = 200;
const MAX_ORIGENS: usize = 200;

#[derive(Debug, Serialize)]
pub struct Celula {
    /// `None` = sem dados (nenhuma experiência parecida em que a opção foi escolhida)
    pub valor: Option<f32>,
    /// Σ dos pesos (quanto de experiência parecida há)
    pub amostras: f32,
    /// quantas experiências entraram na conta
    pub experiencias: u32,
}

#[derive(Debug, Serialize)]
pub struct LinhaMatriz {
    /// a decisão que representa a linha (a mais recente do grupo)
    pub id: String,
    pub situacao: String,
    /// quantas experiências o grupo juntou
    pub experiencias: u32,
    pub ultima_ms: i64,
    /// na ordem de `Matriz.opcoes`
    pub celulas: Vec<Celula>,
}

#[derive(Debug, Serialize)]
pub struct Coluna {
    pub nome: String,
    /// quantas vezes foi a escolhida, em toda a tarefa
    pub vezes: u32,
    pub recompensa_media: Option<f32>,
}

#[derive(Debug, Serialize)]
pub struct Matriz {
    pub opcoes: Vec<Coluna>,
    pub linhas: Vec<LinhaMatriz>,
    pub experiencias: usize,
    /// experiências de situações que não couberam nas linhas
    pub fora: usize,
    pub sigma: f32,
    pub semelhanca_do_grupo: f32,
}

/// Uma experiência que entrou na conta de uma célula.
#[derive(Debug, Serialize)]
pub struct Origem {
    pub decisao_id: String,
    pub instante_ms: i64,
    pub situacao: String,
    pub semelhanca: f32,
    pub peso: f32,
    pub recompensa: f32,
    pub partes: Vec<ex::ParteRecompensa>,
    pub explorou: bool,
    pub nota: String,
    /// quanto ela puxa o valor (a parte dela na média, já na escala do valor)
    pub contribuicao: f32,
}

#[derive(Debug, Serialize)]
pub struct PontoValor {
    pub instante_ms: i64,
    pub valor: f32,
    pub experiencias: u32,
}

#[derive(Debug, Serialize)]
pub struct DetalheCelula {
    pub situacao: String,
    pub opcao: String,
    pub valor: Option<f32>,
    pub amostras: f32,
    /// c = n/(n+3): quanto da nota final vem do aprendido (o resto é o palpite do modelo)
    pub confianca: f32,
    pub experiencias: u32,
    /// das que mais pesam para as que menos (até [`MAX_ORIGENS`])
    pub origens: Vec<Origem>,
    /// o valor depois de cada experiência, refeito com as semelhanças e o σ de hoje
    pub no_tempo: Vec<PontoValor>,
}

/// Uma cópia do que a análise precisa: ela pode levar dezenas de ms, e as decisões não esperam por ela.
struct Foto {
    exps: Vec<Decisao>,
    vetores: Vec<f32>,
    centro: Vec<f32>,
    sigma: f64,
}

impl Foto {
    /// Os pesos de todas as experiências numa situação (a mesma conta da decisão).
    fn pesos(&self, q: &[f32]) -> Vec<f32> {
        let qc: Vec<f32> = q.iter().zip(&self.centro).map(|(a, m)| a - m).collect();
        let nq = qc.iter().map(|x| x * x).sum::<f32>().sqrt();
        if nq < 1e-12 {
            return vec![0.0; self.exps.len()];
        }
        self.vetores.as_chunks::<DIM>().0.iter().map(|e| peso(e, &self.centro, &qc, nq)).collect()
    }

    fn vetor(&self, i: usize) -> &[f32] {
        &self.vetores[i * DIM..(i + 1) * DIM]
    }
}

impl Aprendizado {
    fn foto(&self, modelo: &str, tarefa: &str) -> Result<Foto, String> {
        self.com_tarefa(modelo, tarefa, |t| {
            Ok(Foto { exps: t.exps.clone(), vetores: t.vetores.clone(), centro: t.centro(), sigma: sigma(&t.exps) })
        })
    }

    pub fn matriz(&self, modelo: &str, tarefa: &str) -> Result<Matriz, String> {
        let f = self.foto(modelo, tarefa)?;
        let mut colunas: BTreeMap<&str, (u32, f64)> = BTreeMap::new();
        for e in &f.exps {
            for o in &e.opcoes {
                colunas.entry(o).or_default();
            }
            let c = colunas.entry(&e.escolhida).or_default();
            c.0 += 1;
            c.1 += f64::from(e.recompensa);
        }

        // os grupos, da situação mais nova para a mais antiga: entra no mais parecido, ou começa um
        let minimo = SEMELHANCA_DO_GRUPO.powi(4);
        let normal = |i: usize| -> Option<Vec<f32>> {
            let c: Vec<f32> = f.vetor(i).iter().zip(&f.centro).map(|(a, m)| a - m).collect();
            let n = c.iter().map(|x| x * x).sum::<f32>().sqrt();
            (n >= 1e-12).then(|| c.iter().map(|x| x / n).collect())
        };
        let mut grupos: Vec<(usize, Vec<f32>, u32)> = Vec::new();
        let mut fora = 0;
        for i in (0..f.exps.len()).rev() {
            let Some(v) = normal(i) else {
                fora += 1;
                continue;
            };
            let melhor = grupos.iter().enumerate().map(|(g, (_, r, _))| (g, produto(r, &v).max(0.0).powi(4))).max_by(|a, b| a.1.total_cmp(&b.1));
            match melhor {
                Some((g, w)) if w >= minimo => grupos[g].2 += 1,
                _ if grupos.len() < MAX_LINHAS => grupos.push((i, v, 1)),
                _ => fora += 1,
            }
        }

        let nomes: Vec<&str> = colunas.keys().copied().collect();
        let posicao: HashMap<&str, usize> = nomes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let linhas = grupos
            .par_iter()
            .map(|(rep, _, quantas)| {
                let mut soma = vec![(0f64, 0f64, 0u32); nomes.len()];
                for (w, e) in f.pesos(f.vetor(*rep)).iter().zip(&f.exps) {
                    if *w > 0.0
                        && let Some(&i) = posicao.get(e.escolhida.as_str())
                    {
                        let w = f64::from(*w);
                        soma[i].0 += w;
                        soma[i].1 += w * f64::from(e.recompensa);
                        soma[i].2 += 1;
                    }
                }
                let e = &f.exps[*rep];
                LinhaMatriz {
                    id: e.decisao_id.clone(),
                    situacao: e.situacao.clone(),
                    experiencias: *quantas,
                    ultima_ms: e.instante_ms,
                    celulas: soma
                        .into_iter()
                        .map(|(n, g, experiencias)| Celula {
                            valor: (n > 0.0).then(|| valor_aprendido(g / n, f.sigma) as f32),
                            amostras: n as f32,
                            experiencias,
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(Matriz {
            opcoes: colunas
                .iter()
                .map(|(nome, &(vezes, soma))| Coluna {
                    nome: (*nome).into(),
                    vezes,
                    recompensa_media: (vezes > 0).then(|| (soma / f64::from(vezes)) as f32),
                })
                .collect(),
            linhas,
            experiencias: f.exps.len(),
            fora,
            sigma: f.sigma as f32,
            semelhanca_do_grupo: SEMELHANCA_DO_GRUPO,
        })
    }

    /// De onde veio o valor de uma célula (a linha é a decisão que a representa) e como ele mudou no tempo.
    pub fn celula(&self, modelo: &str, tarefa: &str, linha: &str, opcao: &str) -> Result<DetalheCelula, String> {
        let f = self.foto(modelo, tarefa)?;
        let rep = f.exps.iter().position(|e| e.decisao_id == linha).ok_or("essa situação não está mais guardada: atualize a matriz")?;
        let mut usadas: Vec<(f64, &Decisao)> =
            f.pesos(f.vetor(rep)).iter().zip(&f.exps).filter(|(w, e)| **w > 0.0 && e.escolhida == opcao).map(|(w, e)| (f64::from(*w), e)).collect();
        // na ordem em que aconteceram: o valor depois de cada uma
        usadas.sort_by_key(|(_, e)| e.instante_ms);
        let (mut n, mut g) = (0f64, 0f64);
        let mut no_tempo: Vec<PontoValor> = usadas
            .iter()
            .enumerate()
            .map(|(i, (w, e))| {
                n += w;
                g += w * f64::from(e.recompensa);
                PontoValor { instante_ms: e.instante_ms, valor: valor_aprendido(g / n, f.sigma) as f32, experiencias: i as u32 + 1 }
            })
            .collect();
        // muitas: pontos espaçados por igual, sempre com o último (o de agora)
        if no_tempo.len() > MAX_ORIGENS {
            let (total, passo) = (no_tempo.len(), no_tempo.len().div_ceil(MAX_ORIGENS));
            no_tempo = no_tempo.into_iter().enumerate().filter(|(i, _)| i % passo == 0 || i + 1 == total).map(|(_, p)| p).collect();
        }
        let experiencias = usadas.len() as u32;
        usadas.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.instante_ms.cmp(&a.1.instante_ms)));
        let origens = usadas
            .iter()
            .take(MAX_ORIGENS)
            .map(|(w, e)| Origem {
                decisao_id: e.decisao_id.clone(),
                instante_ms: e.instante_ms,
                situacao: e.situacao.clone(),
                semelhanca: w.powf(0.25) as f32,
                peso: *w as f32,
                recompensa: e.recompensa,
                partes: e.partes.iter().map(Parte::para_ex).collect(),
                explorou: e.explorou,
                nota: e.nota.clone(),
                contribuicao: (GANHO * w * f64::from(e.recompensa) / n / f.sigma) as f32,
            })
            .collect();
        Ok(DetalheCelula {
            situacao: f.exps[rep].situacao.clone(),
            opcao: opcao.into(),
            valor: (n > 0.0).then(|| valor_aprendido(g / n, f.sigma) as f32),
            amostras: n as f32,
            confianca: (n / (n + CONFIANCA)) as f32,
            experiencias,
            origens,
            no_tempo,
        })
    }
}
