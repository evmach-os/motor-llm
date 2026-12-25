//! A camada APRENDIDA do nível "Escolher" (nível 2): por cima do palpite do modelo — a chance de cada opção, lida
//! numa passada só —, corrige com o que deu certo em situações PARECIDAS, a partir dos `Resultado` que o cliente
//! manda. O modelo de linguagem nunca é alterado: o que se aprende é uma lista de experiências por (modelo, tarefa),
//! consultada na hora de cada decisão (vizinhos parecidos; não há treino nem pesos para ajustar).
//!
//! **Como decide** (os números são o desenho combinado; ver `docs/PLANO_ESCOLHER.md` §4):
//! 1. **Projeção.** O resumo do modelo (a saída da última camada no ponto da decisão: 1 536 a 2 560 números) vira
//!    [`DIM`] números por uma matriz fixa de ±1/√DIM. Projeção aleatória preserva ângulos o bastante para dizer o
//!    que é parecido, deixa 20 mil experiências em 20 MB e, com semente fixa, dá a mesma matriz em qualquer
//!    reinício — o que foi gravado continua valendo.
//! 2. **Centro.** Os resumos de um modelo têm uma parte grande em comum: sem tirar a média da tarefa, tudo se parece
//!    com tudo. Com poucos dados a média é encolhida para zero (n/(n+20)): a média de 3 vetores é quase o próprio
//!    vetor, e centrar nela apagaria a situação.
//! 3. **Parecido.** Peso = cos⁴ (só pesa o que se parece de fato; abaixo de 0,01 não conta).
//! 4. **Mistura por opção** (pelo NOME): logit = (1 − c)·palpite + c·valor, com confiança c = n/(n+3), palpite =
//!    log(p) − log(p da favorita do modelo) (a favorita = 0) e valor = 2·recompensa média/σ (limitado a ±6). Com pouca
//!    experiência vale o modelo; com muita, o que funcionou — sem teto que impeça a experiência de vencer um palpite
//!    confiante e errado (medido: no "aqui, água cura" o Gemma 4 E2B dava 0,014% à água; somar um ajuste limitado ao
//!    log do palpite nunca virava). A referência é a recompensa ZERO ("nada aconteceu", como nas tabelas de impacto do
//!    cliente). Opção nunca vista fica só com o palpite; opção que some não apaga nada.
//! 5. **Exploração.** Com chance ε, escolhe outra opção (as menos experimentadas primeiro) e marca `explorou`: no AUTO
//!    só entre as de palpite ≥ 10%; no TREINO entre TODAS as válidas (o cliente já filtrou as possíveis e só pede treino
//!    fora de perigo) — sem isso a camada nunca aprende sobre o que o modelo subestima.
//!
//! **Ciclo de uma decisão:** `decidir` → ABERTA (em memória) → `resultado` final e executada vira EXPERIÊNCIA
//! ("aprendida"); `executada = false` fecha como "ignorada"; sem final em 10 min, "expirada". Parciais são só prévia
//! (o final traz o TOTAL; somar as parciais contaria duas vezes).
//!
//! **No disco** (`dados\aprendizado\<modelo>\<tarefa>-<hash>\`): `meta.json`; `experiencias.jsonl` + `vetores.bin`
//! (mesma ordem, só acrescentados); `decisoes.jsonl` (o registro das fechadas). Reescrita é sempre por arquivo
//! temporário + troca de nome, e uma queda no meio de um acréscimo é consertada ao carregar.
//!
//! **Em volta do cálculo** (nenhum destes muda uma decisão, menos os ajustes que a PESSOA fizer):
//! `analise.rs` (a matriz de valores e de onde veio cada um), `pontos.rs` (pontos de restauração), `ajustes.rs`
//! (somar, travar, forçar, proibir — guardados à parte das experiências) e `sugestoes.rs` (o que os dados sugerem).
//!
//! **Travas:** o mapa de tarefas, o índice das abertas e o sorteio são globais e seguros só o instante de uma
//! consulta; cada tarefa tem a sua. Ordem: tarefa → índice/sorteio, nunca o contrário (e o mapa nunca fica preso
//! enquanto uma tarefa é travada).

pub mod ajustes;
pub mod analise;
pub mod pontos;
pub mod sugestoes;

use ajustes::Ajustes;
use protocolo::externo as ex;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// Quantos números guardam cada situação (a projeção do resumo do modelo).
pub const DIM: usize = 256;

/// Semente da projeção; a de cada tamanho de resumo é `SEMENTE_PROJECAO ^ d`. Mudar invalida o que está gravado.
const SEMENTE_PROJECAO: u64 = 0x5EED_A9E5;
/// Versão do formato no disco (`meta.json`) e do arquivo exportado.
const VERSAO: u32 = 1;
/// O maior resumo aceito: a matriz de projeção tem DIM × d números (32 768 → 32 MB).
const MAX_ENTRADA: usize = 32_768;
const MAX_EXPERIENCIAS: usize = 20_000;
/// Poda em lote — reescrever 20 mil linhas a cada experiência nova seria caro: passou disto, volta a [`MAX_EXPERIENCIAS`].
const PODAR_ACIMA_DE: usize = 22_000;
const MAX_REGISTRO: usize = 500;
const COMPACTAR_REGISTRO_ACIMA_DE: usize = 2_500;
const PRAZO_ABERTA_MS: i64 = 600_000;
/// O centro é `soma / (n + 20)`: a média encolhida para zero quando há poucos vetores.
const ENCOLHER_CENTRO: f64 = 20.0;
const PESO_MINIMO: f32 = 0.01;
/// Valor aprendido de uma opção = 2 × (recompensa média nas parecidas ÷ desvio-padrão da tarefa), limitado a ±6.
const GANHO: f64 = 2.0;
/// Confiança de uma opção = n/(n + 3): com uma experiência parecida pesa 1/4; com 30, 91 %. É quanto do logit
/// final vem do que aconteceu (o resto vem do palpite do modelo).
const CONFIANCA: f64 = 3.0;
const AJUSTE_MAX: f64 = 6.0;
/// No TREINO, quantas experiências parecidas cada opção precisa ter antes de a exploração relaxar. Com 4 a confiança é
/// 57% e um palpite muito forte do modelo ainda vencia a recompensa certa (medido no "aqui, água cura": 4 de 12 treinos
/// de 160 decisões terminavam sem aprender); com 8 é 73%.
const TREINO_MINIMO: f64 = 8.0;
/// A chance de explorar no TREINO enquanto alguma opção não chegou a [`TREINO_MINIMO`].
const TREINO_EPS_MINIMO: f64 = 0.35;
const P_MINIMA: f64 = 1e-9;
const RECENTES: usize = 100;
const MAX_ULTIMAS: usize = 200;
const MAX_CURVA: usize = 1_440;
const MINUTO_MS: i64 = 60_000;
const BYTES_VETOR: usize = DIM * 4;
const MAGICO: &[u8; 8] = b"MLLMAPR1";

const META: &str = "meta.json";
const EXPERIENCIAS: &str = "experiencias.jsonl";
const VETORES: &str = "vetores.bin";
const DECISOES: &str = "decisoes.jsonl";
/// Quantas experiências parecidas o registro guarda por decisão (as que mais pesaram).
const MAX_PARECIDAS: usize = 12;

const ABERTA: &str = "aberta";
const APRENDIDA: &str = "aprendida";
const IGNORADA: &str = "ignorada";
const EXPIRADA: &str = "expirada";

/// Numeração das decisões do processo. Junto com o instante, deixa o id único entre reinícios e entre instâncias.
static CONTADOR: AtomicU64 = AtomicU64::new(0);

/// (modelo, tarefa), com os nomes originais.
type Chave = (String, String);
type Indice = Mutex<HashMap<String, Chave>>;

// ─── API ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Uma decisão a tomar: o que o modelo leu e o que ele acha de cada opção.
#[derive(Debug, Clone, Copy)]
pub struct Decidir<'a> {
    /// O modelo, sem o dispositivo (ex.: "gemma-4-E4B-it"): o que um modelo aprendeu não vale para outro.
    pub modelo: &'a str,
    /// Ex.: "minecraft/parceiro/combate". Todos os NPCs da mesma tarefa aprendem juntos.
    pub tarefa: &'a str,
    /// A saída da última camada do modelo no ponto da decisão (tamanho = hidden do modelo).
    pub resumo: &'a [f32],
    /// As opções válidas agora (distintas, 2 ou mais). A camada aprende pelo NOME.
    pub opcoes: &'a [String],
    /// O palpite do modelo, na ordem de `opcoes` (soma 1).
    pub p_llm: &'a [f32],
    pub exploracao: ex::Exploracao,
    /// A frase canônica da situação (só para o registro e o menu).
    pub situacao: &'a str,
    pub ms_calculo: u32,
}

/// A decisão tomada.
#[derive(Debug, Clone)]
pub struct Decidida {
    pub decisao_id: String,
    pub escolhida: String,
    /// A escolhida não é a melhor: foi para aprender.
    pub explorou: bool,
    /// Final (palpite + camada), da maior para a menor.
    pub probabilidades: Vec<ex::ProbOpcao>,
    /// Só o modelo, NA MESMA ORDEM de `probabilidades`.
    pub probabilidades_llm: Vec<ex::ProbOpcao>,
    /// Quantas experiências parecidas pesaram (a soma dos pesos, arredondada).
    pub experiencias: u32,
    /// Houve ajuste manual em alguma das opções desta decisão.
    pub ajuste_manual: bool,
}

/// A camada aprendida de todas as tarefas. Fica num `Arc` e é chamada de várias threads.
pub struct Aprendizado {
    /// `dados\aprendizado` (criada na primeira gravação).
    raiz: PathBuf,
    tarefas: Mutex<HashMap<Chave, Arc<Mutex<Tarefa>>>>,
    /// Decisão aberta → a tarefa dela (o `Resultado` só traz o id).
    indice: Indice,
    /// A matriz de projeção de cada tamanho de resumo (DIM × d), gerada uma vez.
    projecoes: Mutex<HashMap<usize, Arc<Vec<f32>>>>,
    /// Estado do sorteio da exploração (splitmix64).
    rng: Mutex<u64>,
}

impl Aprendizado {
    /// `raiz` = `dados\aprendizado`; nada é lido nem criado agora (cada tarefa carrega na primeira vez que é usada).
    pub fn novo(raiz: PathBuf) -> Self {
        let relogio = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        Self::com_semente(raiz, relogio ^ u64::from(std::process::id()).rotate_left(32))
    }

    /// Com o sorteio da exploração determinístico (testes).
    pub fn com_semente(raiz: PathBuf, semente: u64) -> Self {
        Self { raiz, tarefas: Mutex::default(), indice: Mutex::default(), projecoes: Mutex::default(), rng: Mutex::new(semente) }
    }

    /// Mistura o palpite do modelo com o que a tarefa aprendeu em situações parecidas, escolhe (talvez explorando)
    /// e deixa a decisão ABERTA, esperando o `Resultado`.
    pub fn decidir(&self, d: Decidir) -> Result<Decidida, String> {
        self.decidir_em(d, agora_ms())
    }

    /// A recompensa de uma decisão aberta: parcial = prévia; final e executada = aprende; não executada = ignorada.
    pub fn resultado(&self, r: &ex::Resultado) -> Result<(), String> {
        let desconhecida = || format!("decisão desconhecida ou já fechada: \"{}\"", r.decisao_id);
        let chave = trava(&self.indice).get(&r.decisao_id).cloned().ok_or_else(desconhecida)?;
        if !r.recompensa.is_finite() || r.partes.iter().any(|p| !p.valor.is_finite()) {
            return Err(format!("a recompensa da decisão \"{}\" não é um número válido (NaN ou infinito)", r.decisao_id));
        }
        let arc = self.tarefa_arc(&chave.0, &chave.1);
        let mut t = trava(&arc);
        if !t.abertas.contains_key(&r.decisao_id) {
            return Err(desconhecida());
        }
        let feito = if !r.executada {
            t.fechar(&r.decisao_id, IGNORADA, Some(r))
        } else if r.r#final {
            t.aprender(&r.decisao_id, r)
        } else {
            t.previa(&r.decisao_id, r);
            Ok(())
        };
        if !t.abertas.contains_key(&r.decisao_id) {
            trava(&self.indice).remove(&r.decisao_id);
        }
        feito
    }

    /// Fecha como "expirada" as decisões abertas há mais de 10 min (o cliente não mandou o final).
    pub fn expirar(&self) {
        self.expirar_em(agora_ms());
    }

    /// As tarefas conhecidas: as do disco (resumo lido sem carregar a tarefa toda) e as em memória.
    pub fn tarefas(&self) -> ex::ListaTarefas {
        let mut lista: BTreeMap<Chave, ex::ResumoTarefa> = BTreeMap::new();
        let mut vistas: HashSet<Chave> = HashSet::new();
        let em_memoria: Vec<(Chave, Arc<Mutex<Tarefa>>)> = trava(&self.tarefas).iter().map(|(k, v)| (k.clone(), Arc::clone(v))).collect();
        for (chave, arc) in em_memoria {
            let t = trava(&arc);
            if !t.carregada {
                continue;
            }
            if t.tem_algo() {
                lista.insert(chave.clone(), t.resumo());
            }
            vistas.insert(chave);
        }
        for pasta in pastas_de_tarefa(&self.raiz) {
            match ler_meta(&pasta) {
                Ok(Some(meta)) => {
                    let chave = (meta.modelo.clone(), meta.tarefa.clone());
                    if vistas.contains(&chave) || lista.contains_key(&chave) {
                        continue;
                    }
                    if pasta != pasta_da_tarefa(&self.raiz, &meta.modelo, &meta.tarefa) {
                        eprintln!("aprendizado: {} guarda a tarefa \"{}\" com outro nome de pasta; ignorada", pasta.display(), meta.tarefa);
                        continue;
                    }
                    lista.insert(chave, resumo_do_disco(&pasta, &meta));
                }
                Ok(None) => {}
                Err(e) => eprintln!("aprendizado: {e}"),
            }
        }
        ex::ListaTarefas { tarefas: lista.into_values().collect() }
    }

    /// O detalhe de uma tarefa (para o menu): resumo, curva por minuto e as últimas decisões.
    pub fn tarefa(&self, modelo: &str, tarefa: &str) -> Result<ex::DetalheTarefa, String> {
        self.tarefa_com(modelo, tarefa, MAX_ULTIMAS)
    }

    /// O mesmo, com até `max` decisões (as que o registro ainda guarda: no máximo [`MAX_REGISTRO`] fechadas).
    pub fn tarefa_com(&self, modelo: &str, tarefa: &str, max: usize) -> Result<ex::DetalheTarefa, String> {
        self.com_tarefa(modelo, tarefa, |t| if t.tem_algo() { Ok(t.detalhe(max)) } else { Err(nao_existe(modelo, tarefa)) })
    }

    /// Apaga o que a tarefa aprendeu: a pasta, a memória e as decisões abertas (um `Resultado` delas passa a ser
    /// recusado). Antes, cria um ponto de restauração. Os ajustes manuais ficam: são da pessoa, não do aprendizado.
    pub fn zerar(&self, modelo: &str, tarefa: &str) -> Result<(), String> {
        self.apagar_tudo(modelo, tarefa, true)
    }

    /// Zera sem guardar ponto nenhum (as tarefas de mentira da comparação de modelos).
    pub(crate) fn descartar(&self, modelo: &str, tarefa: &str) -> Result<(), String> {
        self.apagar_tudo(modelo, tarefa, false)
    }

    fn apagar_tudo(&self, modelo: &str, tarefa: &str, com_ponto: bool) -> Result<(), String> {
        let arc = self.tarefa_arc(modelo, tarefa);
        let mut t = trava(&arc);
        // com o meta.json corrompido não há o que guardar, e zerar é justamente a saída
        if t.garantir_carregada().is_ok() && com_ponto {
            self.ponto_automatico(&mut t, pontos::ANTES_DE_ZERAR)?;
        }
        let (ajustes, d_entrada) = (t.ajustes.clone(), t.d_entrada);
        self.esquecer_abertas(&mut t);
        let apagado = match fs::remove_dir_all(&t.pasta) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(erro_disco("apagar", &t.pasta, &e)),
        };
        t.limpar();
        // se falhou no meio, pode ter sobrado parte: a próxima consulta relê o que ficou no disco
        t.carregada = apagado.is_ok();
        if let Some(pasta_modelo) = t.pasta.parent() {
            // só sai se ficou vazia (era a única tarefa do modelo)
            let _ = fs::remove_dir(pasta_modelo);
        }
        apagado?;
        if !ajustes.vazio() {
            (t.ajustes, t.d_entrada) = (ajustes, d_entrada);
            t.garantir_pasta()?;
            t.gravar_ajustes()?;
        }
        Ok(())
    }

    /// A tarefa num arquivo só (para os pontos de restauração do cliente): `MLLMAPR1` + u32 LE tamanho + meta.json +
    /// u32 + experiencias.jsonl + u32 + decisoes.jsonl + o resto = vetores.bin.
    pub fn exportar(&self, modelo: &str, tarefa: &str) -> Result<Vec<u8>, String> {
        self.com_tarefa(modelo, tarefa, |t| {
            if !t.no_disco {
                return Err(format!("a tarefa \"{tarefa}\" do modelo \"{modelo}\" não tem nada gravado para exportar"));
            }
            t.empacotar()
        })
    }

    /// Substitui o conteúdo da tarefa pelo de um arquivo exportado (pode vir de outra tarefa, mas do MESMO modelo:
    /// o resumo de outro modelo é outra "língua"). As decisões abertas da tarefa de destino são descartadas.
    ///
    /// Antes, cria um ponto de restauração do que havia. Os ajustes manuais vêm junto quando o arquivo os traz (os de
    /// versões anteriores do motor não trazem: aí os atuais ficam).
    pub fn importar(&self, modelo: &str, tarefa: &str, conteudo: &[u8]) -> Result<(), String> {
        self.importar_com(modelo, tarefa, conteudo, pontos::ANTES_DE_IMPORTAR)
    }

    fn importar_com(&self, modelo: &str, tarefa: &str, conteudo: &[u8], motivo: &str) -> Result<(), String> {
        if modelo.trim().is_empty() || tarefa.trim().is_empty() {
            return Err("para importar, diga o modelo e a tarefa de destino".into());
        }
        let pacote = abrir_pacote(conteudo)?;
        validar_meta(&pacote.meta, "o arquivo importado")?;
        if pacote.meta.modelo != modelo {
            return Err(format!(
                "o arquivo é do modelo \"{}\"; a camada só vale para o mesmo modelo (o destino é \"{modelo}\")",
                pacote.meta.modelo
            ));
        }
        let lido = separar(pacote.experiencias, pacote.vetores);
        if lido.consertar() {
            eprintln!("aprendizado: importando \"{tarefa}\": {}", lido.descricao());
        }
        let (registro, _) = ler_registro(pacote.decisoes);
        let ajustes = pacote.meta.ajustes.clone();
        let meta = Meta { modelo: modelo.to_owned(), tarefa: tarefa.to_owned(), ajustes: None, ..pacote.meta };

        let arc = self.tarefa_arc(modelo, tarefa);
        let mut t = trava(&arc);
        if t.garantir_carregada().is_ok() {
            self.ponto_automatico(&mut t, motivo)?;
        }
        self.esquecer_abertas(&mut t);
        fs::create_dir_all(&t.pasta).map_err(|e| erro_disco("criar a pasta", &t.pasta, &e))?;
        let gravado = gravar_par(&t.pasta, &lido.exps, &lido.vetores)
            .and_then(|()| gravar_atomico(&t.pasta.join(DECISOES), &jsonl(registro.iter()), true))
            .and_then(|()| match &ajustes {
                Some(a) => ajustes::gravar(&t.pasta, a),
                None => Ok(()),
            })
            .and_then(|()| gravar_atomico(&t.pasta.join(META), &json_meta(&meta), true));
        // relê do disco mesmo se falhou: a memória fica igual ao que de fato está lá
        t.carregada = false;
        gravado.map_err(|e| erro_disco("gravar a tarefa importada", &t.pasta, &e))?;
        t.carregar()
    }

    /// Troca a recompensa (e as partes) de experiências já aprendidas, por `decisao_id`; ids que não existem são
    /// ignorados. Não há o que retreinar: a camada lê as experiências na hora. Devolve quantas foram trocadas. Se
    /// alguma for mesmo trocada, cria antes um ponto de restauração.
    pub fn reprocessar(&self, modelo: &str, tarefa: &str, recompensas: &[ex::NovaRecompensa]) -> Result<u32, String> {
        if let Some(n) = recompensas.iter().find(|n| !n.recompensa.is_finite() || n.partes.iter().any(|p| !p.valor.is_finite())) {
            return Err(format!("a nova recompensa da decisão \"{}\" não é um número válido (NaN ou infinito)", n.decisao_id));
        }
        let novas: HashMap<&str, &ex::NovaRecompensa> = recompensas.iter().map(|n| (n.decisao_id.as_str(), n)).collect();
        self.com_tarefa(modelo, tarefa, |t| {
            if t.exps.iter().any(|e| novas.contains_key(e.decisao_id.as_str())) {
                self.ponto_automatico(t, pontos::ANTES_DE_REPROCESSAR)?;
            }
            t.reprocessar(&novas)
        })
    }

    // ─── por dentro ─────────────────────────────────────────────────────────────────────────────────────────────

    fn decidir_em(&self, d: Decidir, agora: i64) -> Result<Decidida, String> {
        validar_decisao(&d)?;
        // a projeção não depende da tarefa: fica fora da trava dela
        let v = projetar(&self.projecao(d.resumo.len()), d.resumo);
        let arc = self.tarefa_arc(d.modelo, d.tarefa);
        let mut t = trava(&arc);
        t.garantir_carregada()?;
        // rede de segurança: abertas esquecidas pelo cliente não ficam puxando o centro para sempre
        t.expirar(agora, &self.indice);
        match t.d_entrada {
            Some(m) if m != d.resumo.len() => {
                return Err(format!(
                    "o resumo tem {} números e a tarefa \"{}\" foi criada com {m} — outro modelo?",
                    d.resumo.len(),
                    d.tarefa
                ));
            }
            Some(_) => {}
            None => t.d_entrada = Some(d.resumo.len()),
        }

        let calc = t.calcular(&v, d.opcoes, d.p_llm);
        let n_sit = calc.n_sit.round() as u32;
        let (escolhida, explorou) = self.explorar(d.exploracao, &calc, d.p_llm, n_sit, t.ajustes.exploracao_max);
        let porque = Some(t.porque(&calc));
        let manuais = t.ajustes.nesta_decisao(d.opcoes, &calc);
        let ajuste_manual = !manuais.is_empty();
        let seq = CONTADOR.fetch_add(1, Ordering::Relaxed);
        let decisao_id = format!("d{}-{}", base36(agora.max(0) as u64), base36(seq));
        let p_final: Vec<f32> = calc.p_final.iter().map(|&p| p as f32).collect();
        let (probabilidades, probabilidades_llm) = probs_ordenadas(d.opcoes, &p_final, d.p_llm);

        t.abrir(Aberta {
            d: Decisao {
                decisao_id: decisao_id.clone(),
                instante_ms: agora,
                situacao: d.situacao.to_owned(),
                opcoes: d.opcoes.to_vec(),
                p_llm: d.p_llm.to_vec(),
                p_final,
                escolhida: d.opcoes[escolhida].clone(),
                explorou,
                recompensa: 0.0,
                partes: Vec::new(),
                nota: String::new(),
                experiencias: n_sit,
                ms_calculo: d.ms_calculo,
                porque,
                mudanca: None,
                ajustes: manuais,
            },
            v,
            seq,
            tem_previa: false,
        });
        trava(&self.indice).insert(decisao_id.clone(), (d.modelo.to_owned(), d.tarefa.to_owned()));
        Ok(Decidida {
            decisao_id,
            escolhida: d.opcoes[escolhida].clone(),
            explorou,
            probabilidades,
            probabilidades_llm,
            experiencias: n_sit,
            ajuste_manual,
        })
    }

    /// A melhor ou, com chance ε, uma das plausíveis (peso ∝ 1/(1 + experiências parecidas dela)).
    fn explorar(&self, modo: ex::Exploracao, calc: &Calculo, p_llm: &[f32], n_sit: u32, teto: Option<f32>) -> (usize, bool) {
        let melhor = argmax(&calc.p_final);
        // uma opção forçada à mão não se troca por exploração
        if calc.forcada {
            return (melhor, false);
        }
        let eps_auto = (0.2 / (1.0 + f64::from(n_sit)).sqrt()).max(0.02);
        let (eps, limiar) = match modo {
            ex::Exploracao::Desligada => return (melhor, false),
            ex::Exploracao::Auto => (eps_auto, 0.10_f32),
            // treino: qualquer opção válida (o cliente já filtrou as possíveis e só pede treino fora de perigo). Com
            // um limiar, uma ação que o modelo subestima nunca seria tentada — medido: no "aqui, água cura" o Gemma 4
            // E2B dava 0,014% à água
            ex::Exploracao::Treino => ((3.0 * eps_auto).clamp(0.10, 0.6), 0.0_f32),
        };
        let mut eps = eps;
        let mut candidatas: Vec<usize> =
            (0..p_llm.len()).filter(|&j| j != melhor && p_llm[j] >= limiar && !calc.proibida[j]).collect();
        // treino: primeiro garante um mínimo de tentativas a cada opção; sem isso, o sorteio às vezes deixava a opção
        // certa com 4 tentativas e o modelo seguia no palpite errado
        if modo == ex::Exploracao::Treino && candidatas.iter().any(|&j| calc.n_opcao[j] < TREINO_MINIMO) {
            candidatas.retain(|&j| calc.n_opcao[j] < TREINO_MINIMO);
            eps = eps.max(TREINO_EPS_MINIMO);
        }
        // o limite de exploração posto à mão vale por cima de tudo
        let eps = teto.map_or(eps, |t| eps.min(f64::from(t)));
        if candidatas.is_empty() {
            return (melhor, false);
        }
        let mut rng = trava(&self.rng);
        if uniforme(&mut rng) >= eps {
            return (melhor, false);
        }
        let pesos: Vec<f64> = candidatas.iter().map(|&j| 1.0 / (1.0 + calc.n_opcao[j])).collect();
        let mut alvo = uniforme(&mut rng) * pesos.iter().sum::<f64>();
        for (&j, &w) in candidatas.iter().zip(&pesos) {
            if alvo < w {
                return (j, true);
            }
            alvo -= w;
        }
        (candidatas.last().copied().unwrap_or(melhor), true)
    }

    fn expirar_em(&self, agora: i64) {
        let arcs: Vec<Arc<Mutex<Tarefa>>> = trava(&self.tarefas).values().cloned().collect();
        for arc in arcs {
            let mut t = trava(&arc);
            if t.carregada {
                t.expirar(agora, &self.indice);
            }
        }
    }

    fn projecao(&self, d: usize) -> Arc<Vec<f32>> {
        Arc::clone(trava(&self.projecoes).entry(d).or_insert_with(|| Arc::new(matriz_projecao(d))))
    }

    fn tarefa_arc(&self, modelo: &str, tarefa: &str) -> Arc<Mutex<Tarefa>> {
        let mut mapa = trava(&self.tarefas);
        let arc = mapa
            .entry((modelo.to_owned(), tarefa.to_owned()))
            .or_insert_with(|| Arc::new(Mutex::new(Tarefa::vazia(modelo, tarefa, pasta_da_tarefa(&self.raiz, modelo, tarefa)))));
        Arc::clone(arc)
    }

    /// Trava a tarefa, carrega do disco se for a primeira vez e roda `f`.
    fn com_tarefa<R>(&self, modelo: &str, tarefa: &str, f: impl FnOnce(&mut Tarefa) -> Result<R, String>) -> Result<R, String> {
        let arc = self.tarefa_arc(modelo, tarefa);
        let mut t = trava(&arc);
        t.garantir_carregada()?;
        f(&mut t)
    }

    /// Tira as abertas da tarefa do índice e da memória (zerar, importar).
    fn esquecer_abertas(&self, t: &mut Tarefa) {
        let mut indice = trava(&self.indice);
        for id in t.abertas.keys() {
            indice.remove(id);
        }
        drop(indice);
        t.abertas.clear();
        t.recalcular_soma();
    }
}

// ─── uma tarefa ─────────────────────────────────────────────────────────────────────────────────────────────────

/// Uma recompensa parcial com a sua origem (ex.: "matou_hostil" 3,0 "creeper #77").
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Parte {
    impacto: String,
    valor: f32,
    #[serde(default)]
    detalhe: String,
}

impl Parte {
    fn de(p: &ex::ParteRecompensa) -> Self {
        Self { impacto: p.impacto.clone(), valor: p.valor, detalhe: p.detalhe.clone() }
    }
    fn para_ex(&self) -> ex::ParteRecompensa {
        ex::ParteRecompensa { impacto: self.impacto.clone(), valor: self.valor, detalhe: self.detalhe.clone() }
    }
}

/// Uma decisão como fica no disco (uma linha de `experiencias.jsonl`; com estado, uma de `decisoes.jsonl`).
/// `p_llm` e `p_final` estão na ordem de `opcoes` (a do pedido).
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Decisao {
    decisao_id: String,
    instante_ms: i64,
    #[serde(default)]
    situacao: String,
    opcoes: Vec<String>,
    p_llm: Vec<f32>,
    p_final: Vec<f32>,
    escolhida: String,
    #[serde(default)]
    explorou: bool,
    /// Numa experiência, o TOTAL da decisão (G); numa aberta, a prévia.
    #[serde(default)]
    recompensa: f32,
    #[serde(default)]
    partes: Vec<Parte>,
    #[serde(default)]
    nota: String,
    #[serde(default)]
    experiencias: u32,
    #[serde(default)]
    ms_calculo: u32,
    /// O que pesou na decisão. Só no registro (`decisoes.jsonl`), e só das decisões tomadas desde que o motor grava
    /// isto: ausente = "não registrado".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    porque: Option<Porque>,
    /// O valor aprendido da escolhida, nesta situação, antes e depois deste resultado (só nas aprendidas).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mudanca: Option<Mudanca>,
    /// Os ajustes manuais que valeram nas opções desta decisão ("atacar: proibida").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ajustes: Vec<String>,
}

/// O que a camada viu ao decidir, na ordem de `opcoes`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Porque {
    /// O valor aprendido de cada opção; `None` = nenhuma experiência parecida com ela.
    valores: Vec<Option<f32>>,
    /// Σ pesos das parecidas em que cada opção foi a escolhida.
    amostras: Vec<f32>,
    /// As que mais pesaram, da maior para a menor.
    parecidas: Vec<Parecida>,
    /// Quantas parecidas houve ao todo (as da lista são só as primeiras).
    total: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Parecida {
    decisao_id: String,
    /// O peso (cos⁴, de 0 a 1).
    peso: f32,
    escolhida: String,
    recompensa: f32,
    #[serde(default)]
    situacao: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct Mudanca {
    antes: Option<f32>,
    depois: Option<f32>,
}

impl Decisao {
    fn valida(&self) -> bool {
        let n = self.opcoes.len();
        n > 0 && self.p_llm.len() == n && self.p_final.len() == n && self.recompensa.is_finite()
    }
}

/// Uma linha do registro das fechadas.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Registrada {
    #[serde(flatten)]
    d: Decisao,
    /// aprendida | ignorada | expirada
    estado: String,
    executada: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Meta {
    versao: u32,
    modelo: String,
    tarefa: String,
    dim: usize,
    d_entrada: usize,
    semente_projecao: u64,
    #[serde(default)]
    ignoradas: u64,
    #[serde(default)]
    expiradas: u64,
    /// Só dentro de um arquivo exportado: os ajustes manuais (no disco eles têm arquivo próprio).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ajustes: Option<Ajustes>,
}

/// Uma decisão esperando o `Resultado`.
struct Aberta {
    d: Decisao,
    /// A projeção do resumo (crua).
    v: Vec<f32>,
    /// Ordem de criação (desempata o menu).
    seq: u64,
    /// Já chegou uma parcial.
    tem_previa: bool,
}

/// O que sai da camada antes do sorteio.
struct Calculo {
    p_final: Vec<f64>,
    /// Σ pesos das experiências parecidas em que cada opção foi a escolhida.
    n_opcao: Vec<f64>,
    /// Σ pesos de todas as parecidas.
    n_sit: f64,
    /// O valor aprendido de cada opção (antes da mistura com o palpite); `None` = sem experiência parecida.
    valores: Vec<Option<f64>>,
    /// As que mais pesaram: (posição da experiência, peso).
    parecidas: Vec<(usize, f32)>,
    n_parecidas: u32,
    /// Ajustes manuais: as opções fora do sorteio, e se há uma forçada valendo.
    proibida: Vec<bool>,
    forcada: bool,
    /// Todas as opções recebidas estavam proibidas: a proibição não foi aplicada (nunca ficam zero opções).
    proibicao_ignorada: bool,
}

struct Tarefa {
    modelo: String,
    tarefa: String,
    pasta: PathBuf,
    /// Já leu o disco (ou sabe que não há nada lá).
    carregada: bool,
    /// A pasta existe com `meta.json`.
    no_disco: bool,
    /// O tamanho do resumo do modelo; fixado na primeira decisão.
    d_entrada: Option<usize>,
    exps: Vec<Decisao>,
    /// As projeções das experiências, DIM por experiência, na mesma ordem (contíguas: a varredura é sequencial).
    vetores: Vec<f32>,
    /// Σ das projeções das experiências + das abertas (o centro sai daqui sem varrer tudo de novo).
    soma: Vec<f64>,
    abertas: HashMap<String, Aberta>,
    /// As fechadas mais novas (até [`MAX_REGISTRO`]).
    registro: VecDeque<Registrada>,
    /// Quantas linhas `decisoes.jsonl` tem (compacta ao passar de [`COMPACTAR_REGISTRO_ACIMA_DE`]).
    linhas_registro: usize,
    ignoradas: u64,
    expiradas: u64,
    /// O que a pessoa mudou à mão (`ajustes.json`): à parte das experiências.
    ajustes: Ajustes,
}

impl Tarefa {
    fn vazia(modelo: &str, tarefa: &str, pasta: PathBuf) -> Self {
        Self {
            modelo: modelo.to_owned(),
            tarefa: tarefa.to_owned(),
            pasta,
            carregada: false,
            no_disco: false,
            d_entrada: None,
            exps: Vec::new(),
            vetores: Vec::new(),
            soma: vec![0.0; DIM],
            abertas: HashMap::new(),
            registro: VecDeque::new(),
            linhas_registro: 0,
            ignoradas: 0,
            expiradas: 0,
            ajustes: Ajustes::default(),
        }
    }

    /// Volta ao estado de "nunca usada" (mantém nome e pasta; `carregada` fica falso).
    fn limpar(&mut self) {
        let pasta = std::mem::take(&mut self.pasta);
        *self = Self::vazia(&self.modelo, &self.tarefa, pasta);
    }

    fn tem_algo(&self) -> bool {
        self.no_disco || !self.exps.is_empty() || !self.abertas.is_empty() || !self.registro.is_empty()
    }

    fn garantir_carregada(&mut self) -> Result<(), String> {
        if self.carregada { Ok(()) } else { self.carregar() }
    }

    /// Lê a pasta. Se `experiencias.jsonl` e `vetores.bin` não batem (queda no meio de um acréscimo), fica com o que
    /// bate e reescreve os dois — senão o próximo acréscimo desalinharia todos os seguintes.
    fn carregar(&mut self) -> Result<(), String> {
        let Some(meta) = ler_meta(&self.pasta)? else {
            self.limpar();
            self.carregada = true;
            return Ok(());
        };
        let origem = format!("a tarefa \"{}\" ({})", self.tarefa, self.pasta.display());
        validar_meta(&meta, &origem)?;
        if meta.modelo != self.modelo || meta.tarefa != self.tarefa {
            return Err(format!("{origem}: a pasta guarda a tarefa \"{}\" do modelo \"{}\"", meta.tarefa, meta.modelo));
        }
        let lido = separar(&ler_ou_vazio(&self.pasta.join(EXPERIENCIAS))?, &ler_ou_vazio(&self.pasta.join(VETORES))?);
        let (registro, linhas_registro) = ler_registro(&ler_ou_vazio(&self.pasta.join(DECISOES))?);
        self.limpar();
        self.carregada = true;
        self.no_disco = true;
        self.d_entrada = Some(meta.d_entrada);
        self.ignoradas = meta.ignoradas;
        self.expiradas = meta.expiradas;
        self.registro = registro;
        self.linhas_registro = linhas_registro;
        if lido.consertar() {
            eprintln!("aprendizado: {origem}: {}", lido.descricao());
            if let Err(e) = gravar_par(&self.pasta, &lido.exps, &lido.vetores) {
                eprintln!("aprendizado: {}", erro_disco("consertar os arquivos", &self.pasta, &e));
            }
        }
        self.exps = lido.exps;
        self.vetores = lido.vetores;
        self.ajustes = ajustes::ler(&self.pasta)?;
        if self.exps.len() > PODAR_ACIMA_DE {
            self.podar();
        }
        self.recalcular_soma();
        Ok(())
    }

    fn recalcular_soma(&mut self) {
        let mut soma = vec![0f64; DIM];
        for v in self.vetores.as_chunks::<DIM>().0.iter().map(|v| v.as_slice()).chain(self.abertas.values().map(|a| a.v.as_slice())) {
            for (s, &x) in soma.iter_mut().zip(v) {
                *s += f64::from(x);
            }
        }
        self.soma = soma;
    }

    /// O centro da tarefa já encolhido: média · n/(n+20) = soma/(n+20).
    fn centro(&self) -> Vec<f32> {
        let n = (self.exps.len() + self.abertas.len()) as f64;
        self.soma.iter().map(|s| (s / (n + ENCOLHER_CENTRO)) as f32).collect()
    }

    /// A camada: pesa as experiências parecidas com `q` e ajusta o palpite de cada opção.
    fn calcular(&self, q: &[f32], opcoes: &[String], p_llm: &[f32]) -> Calculo {
        let n = opcoes.len();
        let mut n_opcao = vec![0f64; n];
        let mut soma_g = vec![0f64; n];
        let mut n_sit = 0f64;
        let mut parecidas: Vec<(usize, f32)> = Vec::new();
        if !self.exps.is_empty() {
            let mu = self.centro();
            let qc: Vec<f32> = q.iter().zip(&mu).map(|(a, m)| a - m).collect();
            let nq = qc.iter().map(|x| x * x).sum::<f32>().sqrt();
            if nq >= 1e-12 {
                let pesos: Vec<f32> = self.vetores.par_chunks_exact(DIM).with_min_len(512).map(|e| peso(e, &mu, &qc, nq)).collect();
                let posicao: HashMap<&str, usize> = opcoes.iter().enumerate().map(|(i, o)| (o.as_str(), i)).collect();
                for (i, (&w, e)) in pesos.iter().zip(&self.exps).enumerate() {
                    if w <= 0.0 {
                        continue;
                    }
                    parecidas.push((i, w));
                    let w = f64::from(w);
                    n_sit += w;
                    if let Some(&i) = posicao.get(e.escolhida.as_str()) {
                        n_opcao[i] += w;
                        soma_g[i] += w * f64::from(e.recompensa);
                    }
                }
            }
        }
        // média ponderada entre o palpite e o que aconteceu: com pouca experiência vale o modelo; com muita, o que
        // funcionou — sem teto para a experiência vencer um palpite muito confiante e errado (uma regra que o modelo
        // não conhece). O palpite entra centrado (a favorita do modelo = 0; as outras, o log da razão), na mesma escala
        // do valor aprendido: zero = neutro.
        let sigma = sigma(&self.exps);
        let lp: Vec<f64> = p_llm.iter().map(|&p| f64::from(p).max(P_MINIMA).ln()).collect();
        let lmax = lp.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let valores: Vec<Option<f64>> = (0..n).map(|i| (n_opcao[i] > 0.0).then(|| valor_aprendido(soma_g[i] / n_opcao[i], sigma))).collect();
        let mut logits: Vec<f64> = (0..n)
            .map(|i| {
                let palpite = lp[i] - lmax;
                match valores[i] {
                    Some(valor) => {
                        let w = n_opcao[i] / (n_opcao[i] + CONFIANCA);
                        (1.0 - w) * palpite + w * valor
                    }
                    None => palpite,
                }
            })
            .collect();
        // sem ajuste nenhum, os logits seguem intocados: a decisão é a mesma de antes dos ajustes existirem
        let manual = self.ajustes.aplicar(opcoes, &mut logits);
        let n_parecidas = parecidas.len() as u32;
        parecidas.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
        parecidas.truncate(MAX_PARECIDAS);
        Calculo {
            p_final: softmax(&logits),
            n_opcao,
            n_sit,
            valores,
            parecidas,
            n_parecidas,
            proibida: manual.proibida,
            forcada: manual.forcada,
            proibicao_ignorada: manual.proibicao_ignorada,
        }
    }

    fn porque(&self, c: &Calculo) -> Porque {
        Porque {
            valores: c.valores.iter().map(|v| v.map(|x| x as f32)).collect(),
            amostras: c.n_opcao.iter().map(|&x| x as f32).collect(),
            parecidas: c
                .parecidas
                .iter()
                .map(|&(i, peso)| {
                    let e = &self.exps[i];
                    Parecida {
                        decisao_id: e.decisao_id.clone(),
                        peso,
                        escolhida: e.escolhida.clone(),
                        recompensa: e.recompensa,
                        situacao: e.situacao.clone(),
                    }
                })
                .collect(),
            total: c.n_parecidas,
        }
    }

    /// O valor aprendido de UMA opção na situação `q`, com as experiências de agora.
    fn valor_de(&self, q: &[f32], opcao: &str) -> Option<f32> {
        self.calcular(q, &[opcao.to_owned()], &[1.0]).valores[0].map(|v| v as f32)
    }

    /// A tarefa num arquivo só, com os ajustes manuais dentro do `meta.json` do pacote (os motores de antes ignoram).
    fn empacotar(&self) -> Result<Vec<u8>, String> {
        let lido = ler_meta(&self.pasta)?.ok_or("a tarefa não tem meta.json")?;
        let meta = json_meta(&Meta { ajustes: Some(self.ajustes.clone()), ..lido });
        let exps = ler_ou_vazio(&self.pasta.join(EXPERIENCIAS))?;
        let decisoes = ler_ou_vazio(&self.pasta.join(DECISOES))?;
        let vetores = ler_ou_vazio(&self.pasta.join(VETORES))?;
        let mut saida = Vec::with_capacity(8 + 12 + meta.len() + exps.len() + decisoes.len() + vetores.len());
        saida.extend_from_slice(MAGICO);
        for parte in [&meta, &exps, &decisoes] {
            let tamanho = u32::try_from(parte.len()).map_err(|_| "a tarefa é grande demais para exportar (mais de 4 GB)".to_owned())?;
            saida.extend_from_slice(&tamanho.to_le_bytes());
            saida.extend_from_slice(parte);
        }
        saida.extend_from_slice(&vetores);
        Ok(saida)
    }

    fn abrir(&mut self, a: Aberta) {
        for (s, &x) in self.soma.iter_mut().zip(&a.v) {
            *s += f64::from(x);
        }
        self.abertas.insert(a.d.decisao_id.clone(), a);
    }

    fn previa(&mut self, id: &str, r: &ex::Resultado) {
        if let Some(a) = self.abertas.get_mut(id) {
            a.d.recompensa = r.recompensa;
            a.d.partes = partes_de(&r.partes);
            a.d.nota = r.nota.clone();
            a.tem_previa = true;
        }
    }

    /// Final e executada: vira experiência. Grava antes de mexer na memória — se o disco falhar, a decisão continua
    /// aberta e o cliente pode mandar o final de novo.
    fn aprender(&mut self, id: &str, r: &ex::Resultado) -> Result<(), String> {
        let Some(a) = self.abertas.remove(id) else {
            return Err(format!("decisão desconhecida ou já fechada: \"{id}\""));
        };
        let mut d = a.d.clone();
        d.recompensa = r.recompensa;
        d.partes = partes_de(&r.partes);
        d.nota = r.nota.clone();
        let antes = self.valor_de(&a.v, &d.escolhida);
        // o porquê fica só no registro: repetido em 20 mil experiências, dobraria o arquivo
        let exp = Decisao { porque: None, mudanca: None, ..d.clone() };
        let gravado = self
            .garantir_pasta()
            .and_then(|()| anexar_experiencia(&self.pasta, &exp, &a.v).map_err(|e| erro_disco("gravar a experiência", &self.pasta, &e)));
        if let Err(e) = gravado {
            self.abertas.insert(id.to_owned(), a);
            return Err(e);
        }
        // a projeção já estava na soma (como aberta): continua lá, agora como experiência
        self.vetores.extend_from_slice(&a.v);
        self.exps.push(exp);
        d.mudanca = Some(Mudanca { antes, depois: self.valor_de(&a.v, &d.escolhida) });
        self.registrar(Registrada { d, estado: APRENDIDA.into(), executada: true });
        if self.exps.len() > PODAR_ACIMA_DE {
            self.podar();
        }
        Ok(())
    }

    /// Fecha sem aprender ("ignorada" ou "expirada"). A memória muda mesmo se o disco falhar: são só contadores e
    /// registro, e a decisão não pode ficar aberta para sempre.
    fn fechar(&mut self, id: &str, estado: &'static str, r: Option<&ex::Resultado>) -> Result<(), String> {
        let Some(a) = self.abertas.remove(id) else {
            return Err(format!("decisão desconhecida ou já fechada: \"{id}\""));
        };
        for (s, &x) in self.soma.iter_mut().zip(&a.v) {
            *s -= f64::from(x);
        }
        let mut d = a.d;
        if let Some(r) = r {
            d.recompensa = r.recompensa;
            d.partes = partes_de(&r.partes);
            d.nota = r.nota.clone();
        }
        if estado == IGNORADA {
            self.ignoradas += 1;
        } else {
            self.expiradas += 1;
        }
        // expirada com prévia estava em andamento; sem prévia, nada se sabe
        let executada = estado != IGNORADA && a.tem_previa;
        let gravado = self.garantir_pasta();
        self.registrar(Registrada { d, estado: estado.into(), executada });
        gravado.and_then(|()| self.gravar_meta()).map_err(|e| format!("a decisão \"{id}\" foi fechada ({estado}), mas {e}"))
    }

    fn expirar(&mut self, agora: i64, indice: &Indice) {
        let mut vencidas: Vec<(u64, String)> =
            self.abertas.values().filter(|a| agora - a.d.instante_ms > PRAZO_ABERTA_MS).map(|a| (a.seq, a.d.decisao_id.clone())).collect();
        vencidas.sort_unstable();
        for (_, id) in vencidas {
            if let Err(e) = self.fechar(&id, EXPIRADA, None) {
                eprintln!("aprendizado: {e}");
            }
            trava(indice).remove(&id);
        }
    }

    /// Guarda no registro (memória + `decisoes.jsonl`). Falha de disco só vai para o log: o registro é informativo.
    fn registrar(&mut self, reg: Registrada) {
        let linha = linha_json(&reg);
        self.registro.push_back(reg);
        while self.registro.len() > MAX_REGISTRO {
            self.registro.pop_front();
        }
        if !self.no_disco {
            return;
        }
        let gravado = if self.linhas_registro >= COMPACTAR_REGISTRO_ACIMA_DE {
            self.reescrever_registro()
        } else {
            match anexar(&self.pasta.join(DECISOES), &linha) {
                Ok(()) => {
                    self.linhas_registro += 1;
                    Ok(())
                }
                Err(e) => Err(erro_disco("gravar o registro", &self.pasta, &e)),
            }
        };
        if let Err(e) = gravado {
            eprintln!("aprendizado: {e}");
        }
    }

    /// Reescreve `decisoes.jsonl` só com as que estão em memória (compacta).
    fn reescrever_registro(&mut self) -> Result<(), String> {
        gravar_atomico(&self.pasta.join(DECISOES), &jsonl(self.registro.iter()), true)
            .map_err(|e| erro_disco("reescrever o registro", &self.pasta, &e))?;
        self.linhas_registro = self.registro.len();
        Ok(())
    }

    /// Mantém as [`MAX_EXPERIENCIAS`] mais novas. Disco primeiro; se falhar, tenta de novo na próxima experiência.
    fn podar(&mut self) {
        let sobra = self.exps.len().saturating_sub(MAX_EXPERIENCIAS);
        if sobra == 0 {
            return;
        }
        if self.no_disco
            && let Err(e) = gravar_par(&self.pasta, &self.exps[sobra..], &self.vetores[sobra * DIM..])
        {
            eprintln!("aprendizado: {}", erro_disco("podar as experiências", &self.pasta, &e));
            return;
        }
        self.exps.drain(..sobra);
        self.vetores.drain(..sobra * DIM);
        self.recalcular_soma();
    }

    fn reprocessar(&mut self, novas: &HashMap<&str, &ex::NovaRecompensa>) -> Result<u32, String> {
        if novas.is_empty() || self.exps.is_empty() {
            return Ok(0);
        }
        let mut exps = self.exps.clone();
        let mut trocadas = 0u32;
        for e in &mut exps {
            if let Some(n) = novas.get(e.decisao_id.as_str()) {
                e.recompensa = n.recompensa;
                e.partes = partes_de(&n.partes);
                trocadas += 1;
            }
        }
        if trocadas == 0 {
            return Ok(0);
        }
        gravar_atomico(&self.pasta.join(EXPERIENCIAS), &jsonl(exps.iter()), true)
            .map_err(|e| erro_disco("reescrever as experiências", &self.pasta, &e))?;
        self.exps = exps;
        // o menu mostra a recompensa nova também
        let mut no_registro = false;
        for r in &mut self.registro {
            if r.estado == APRENDIDA
                && let Some(n) = novas.get(r.d.decisao_id.as_str())
            {
                r.d.recompensa = n.recompensa;
                r.d.partes = partes_de(&n.partes);
                no_registro = true;
            }
        }
        if no_registro && let Err(e) = self.reescrever_registro() {
            eprintln!("aprendizado: {e}");
        }
        Ok(trocadas)
    }

    /// Cria a pasta com o `meta.json` na primeira gravação.
    fn garantir_pasta(&mut self) -> Result<(), String> {
        if self.no_disco {
            return Ok(());
        }
        fs::create_dir_all(&self.pasta).map_err(|e| erro_disco("criar a pasta", &self.pasta, &e))?;
        // restos sem meta.json (queda antes da 1ª gravação) não têm como ser lidos: a tarefa começa limpa
        for nome in [EXPERIENCIAS, VETORES, DECISOES] {
            let _ = fs::remove_file(self.pasta.join(nome));
        }
        self.gravar_meta()?;
        self.no_disco = true;
        self.linhas_registro = 0;
        Ok(())
    }

    fn gravar_meta(&self) -> Result<(), String> {
        let d = self.d_entrada.unwrap_or(0);
        let meta = Meta {
            versao: VERSAO,
            modelo: self.modelo.clone(),
            tarefa: self.tarefa.clone(),
            dim: DIM,
            d_entrada: d,
            semente_projecao: semente_de(d),
            ignoradas: self.ignoradas,
            expiradas: self.expiradas,
            ajustes: None,
        };
        // contador não merece esperar o disco confirmar (sem sync)
        gravar_atomico(&self.pasta.join(META), &json_meta(&meta), false).map_err(|e| erro_disco("gravar o meta.json", &self.pasta, &e))
    }

    fn resumo(&self) -> ex::ResumoTarefa {
        let ultima = self
            .exps
            .iter()
            .map(|e| e.instante_ms)
            .chain(self.registro.iter().map(|r| r.d.instante_ms))
            .chain(self.abertas.values().map(|a| a.d.instante_ms))
            .max()
            .unwrap_or(0);
        let n = self.exps.len();
        montar_resumo(
            &self.modelo,
            &self.tarefa,
            n,
            &self.exps[n.saturating_sub(RECENTES)..],
            ultima,
            self.ignoradas + self.expiradas,
            self.abertas.len(),
        )
    }

    fn detalhe(&self, max: usize) -> ex::DetalheTarefa {
        let mut minutos: BTreeMap<i64, (f64, u32)> = BTreeMap::new();
        for e in &self.exps {
            let m = minutos.entry(e.instante_ms.div_euclid(MINUTO_MS) * MINUTO_MS).or_default();
            m.0 += f64::from(e.recompensa);
            m.1 += 1;
        }
        let mut curva: Vec<ex::PontoCurva> = minutos
            .iter()
            .rev()
            .take(MAX_CURVA)
            .map(|(&instante, &(soma, n))| ex::PontoCurva {
                instante_unix_ms: instante,
                recompensa_media: (soma / f64::from(n)) as f32,
                decisoes: n,
            })
            .collect();
        curva.reverse();

        let mut abertas: Vec<&Aberta> = self.abertas.values().collect();
        abertas.sort_by_key(|a| std::cmp::Reverse(a.seq));
        let mut ultimas: Vec<ex::DecisaoRegistrada> = abertas
            .iter()
            .map(|a| registrada(&a.d, ABERTA, true))
            .chain(self.registro.iter().rev().map(|r| registrada(&r.d, &r.estado, r.executada)))
            .collect();
        // estável: no mesmo instante, abertas antes e fechadas da mais nova para a mais antiga
        ultimas.sort_by_key(|x| std::cmp::Reverse(x.instante_unix_ms));
        ultimas.truncate(max);
        ex::DetalheTarefa { resumo: Some(self.resumo()), curva, ultimas }
    }
}

// ─── as contas ──────────────────────────────────────────────────────────────────────────────────────────────────

fn validar_decisao(d: &Decidir) -> Result<(), String> {
    if d.modelo.trim().is_empty() {
        return Err("falta o nome do modelo".into());
    }
    if d.tarefa.trim().is_empty() {
        return Err("falta o nome da tarefa".into());
    }
    if d.resumo.is_empty() || d.resumo.len() > MAX_ENTRADA {
        return Err(format!("o resumo do modelo tem {} números (aceito: de 1 a {MAX_ENTRADA})", d.resumo.len()));
    }
    if d.resumo.iter().any(|x| !x.is_finite()) {
        return Err("o resumo do modelo tem números inválidos (NaN ou infinito)".into());
    }
    if d.opcoes.len() < 2 {
        return Err(format!("são precisas 2 opções ou mais (vieram {})", d.opcoes.len()));
    }
    if d.p_llm.len() != d.opcoes.len() {
        return Err(format!("vieram {} opções e {} probabilidades do modelo", d.opcoes.len(), d.p_llm.len()));
    }
    let mut vistas = HashSet::new();
    for (o, p) in d.opcoes.iter().zip(d.p_llm) {
        if o.is_empty() {
            return Err("uma opção veio sem nome".into());
        }
        if !vistas.insert(o.as_str()) {
            return Err(format!("a opção \"{o}\" aparece duas vezes"));
        }
        if !p.is_finite() || *p < 0.0 {
            return Err(format!("o palpite do modelo para \"{o}\" não é uma probabilidade ({p})"));
        }
    }
    Ok(())
}

/// Peso de uma experiência: cos⁴ entre (q − μ) e (e − μ), zero se negativo ou abaixo de [`PESO_MINIMO`].
/// Oito somas paralelas: o compilador vetoriza (uma soma só não, por causa da ordem das operações em ponto flutuante).
fn peso(e: &[f32], mu: &[f32], qc: &[f32], nq: f32) -> f32 {
    let mut dot = [0f32; 8];
    let mut nn = [0f32; 8];
    let (e8, _) = e.as_chunks::<8>();
    let (m8, _) = mu.as_chunks::<8>();
    let (q8, _) = qc.as_chunks::<8>();
    for ((ec, mc), qcc) in e8.iter().zip(m8).zip(q8) {
        for (l, ((&x, &m), &q)) in ec.iter().zip(mc).zip(qcc).enumerate() {
            let c = x - m;
            dot[l] += c * q;
            nn[l] += c * c;
        }
    }
    let ne = nn.iter().sum::<f32>().sqrt();
    if ne < 1e-12 {
        return 0.0;
    }
    let cos = (dot.iter().sum::<f32>() / (ne * nq)).min(1.0);
    if cos.is_nan() || cos <= 0.0 {
        return 0.0;
    }
    let w = (cos * cos) * (cos * cos);
    if w < PESO_MINIMO { 0.0 } else { w }
}

/// O valor aprendido: 2 × recompensa média ÷ σ, limitado a ±6 (zero = neutro).
fn valor_aprendido(media: f64, sigma: f64) -> f64 {
    (GANHO * media / sigma).clamp(-AJUSTE_MAX, AJUSTE_MAX)
}

/// σ da recompensa da tarefa (desvio-padrão populacional, no mínimo 1: abaixo disso o ajuste explodiria por pouco).
fn sigma(exps: &[Decisao]) -> f64 {
    if exps.len() < 2 {
        return 1.0;
    }
    let n = exps.len() as f64;
    let media = exps.iter().map(|e| f64::from(e.recompensa)).sum::<f64>() / n;
    let variancia = exps.iter().map(|e| (f64::from(e.recompensa) - media).powi(2)).sum::<f64>() / n;
    variancia.sqrt().max(1.0)
}

fn softmax(logits: &[f64]) -> Vec<f64> {
    let maximo = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let e: Vec<f64> = logits.iter().map(|x| (x - maximo).exp()).collect();
    let soma: f64 = e.iter().sum();
    e.iter().map(|x| x / soma).collect()
}

/// A primeira maior.
fn argmax(p: &[f64]) -> usize {
    let mut m = 0;
    for (i, &x) in p.iter().enumerate() {
        if x > p[m] {
            m = i;
        }
    }
    m
}

/// As duas listas na ordem da final (maior primeiro; empate fica na ordem do pedido).
fn probs_ordenadas(opcoes: &[String], p_final: &[f32], p_llm: &[f32]) -> (Vec<ex::ProbOpcao>, Vec<ex::ProbOpcao>) {
    let n = opcoes.len().min(p_final.len()).min(p_llm.len());
    let mut ordem: Vec<usize> = (0..n).collect();
    ordem.sort_by(|&a, &b| p_final[b].total_cmp(&p_final[a]));
    let lista = |p: &[f32]| -> Vec<ex::ProbOpcao> { ordem.iter().map(|&i| ex::ProbOpcao { nome: opcoes[i].clone(), p: p[i] }).collect() };
    (lista(p_final), lista(p_llm))
}

fn semente_de(d: usize) -> u64 {
    SEMENTE_PROJECAO ^ d as u64
}

/// A matriz DIM × d (por linha) de ±1/√DIM: um bit do splitmix64 por entrada, semente `SEMENTE_PROJECAO ^ d`.
fn matriz_projecao(d: usize) -> Vec<f32> {
    let s = 1.0 / (DIM as f32).sqrt();
    let mut estado = semente_de(d);
    let mut bits = 0u64;
    (0..DIM * d)
        .map(|k| {
            if k.is_multiple_of(64) {
                bits = splitmix64(&mut estado);
            }
            if (bits >> (k % 64)) & 1 == 1 { s } else { -s }
        })
        .collect()
}

/// v = P · resumo (cru: sem normalizar nem centrar — o centro muda com o tempo, o vetor gravado não).
fn projetar(p: &[f32], resumo: &[f32]) -> Vec<f32> {
    p.chunks_exact(resumo.len()).map(|linha| produto(linha, resumo)).collect()
}

fn produto(a: &[f32], b: &[f32]) -> f32 {
    let mut acc = [0f32; 8];
    let (a8, ra) = a.as_chunks::<8>();
    let (b8, rb) = b.as_chunks::<8>();
    for (x, y) in a8.iter().zip(b8) {
        for (l, (p, q)) in x.iter().zip(y).enumerate() {
            acc[l] += p * q;
        }
    }
    acc.iter().sum::<f32>() + ra.iter().zip(rb).map(|(p, q)| p * q).sum::<f32>()
}

fn splitmix64(estado: &mut u64) -> u64 {
    *estado = estado.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *estado;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Uniforme em [0, 1).
fn uniforme(estado: &mut u64) -> f64 {
    (splitmix64(estado) >> 11) as f64 / (1u64 << 53) as f64
}

fn base36(mut n: u64) -> String {
    let mut s = Vec::new();
    loop {
        s.push(char::from_digit((n % 36) as u32, 36).unwrap_or('0'));
        n /= 36;
        if n == 0 {
            break;
        }
    }
    s.iter().rev().collect()
}

// ─── consultas ──────────────────────────────────────────────────────────────────────────────────────────────────

fn montar_resumo(
    modelo: &str,
    tarefa: &str,
    experiencias: usize,
    recentes: &[Decisao],
    ultima: i64,
    fechadas_sem_aprender: u64,
    abertas: usize,
) -> ex::ResumoTarefa {
    let (media, exploracao) = if recentes.is_empty() {
        (0.0, 0.0)
    } else {
        let n = recentes.len() as f64;
        let media = recentes.iter().map(|e| f64::from(e.recompensa)).sum::<f64>() / n;
        (media, recentes.iter().filter(|e| e.explorou).count() as f64 / n)
    };
    ex::ResumoTarefa {
        modelo: modelo.to_owned(),
        tarefa: tarefa.to_owned(),
        experiencias: experiencias as u64,
        recompensa_media_recente: media as f32,
        exploracao_recente: exploracao as f32,
        ultima_atividade_unix_ms: ultima,
        decisoes: experiencias as u64 + fechadas_sem_aprender + abertas as u64,
        abertas: abertas as u32,
    }
}

/// O resumo de uma tarefa que não está em memória, sem carregá-la (sem os vetores; só as últimas linhas importam).
fn resumo_do_disco(pasta: &Path, meta: &Meta) -> ex::ResumoTarefa {
    let exps = fs::read(pasta.join(EXPERIENCIAS)).unwrap_or_default();
    let n_vetores = fs::metadata(pasta.join(VETORES)).map_or(0, |m| m.len() as usize / BYTES_VETOR);
    let todas = linhas(&exps);
    let n = todas.len().min(n_vetores);
    let recentes: Vec<Decisao> = todas[n.saturating_sub(RECENTES)..n].iter().filter_map(|l| serde_json::from_slice(l).ok()).collect();
    let (registro, _) = ler_registro(&fs::read(pasta.join(DECISOES)).unwrap_or_default());
    let ultima = recentes.iter().map(|d| d.instante_ms).chain(registro.iter().map(|r| r.d.instante_ms)).max().unwrap_or(0);
    montar_resumo(&meta.modelo, &meta.tarefa, n, &recentes, ultima, meta.ignoradas + meta.expiradas, 0)
}

fn registrada(d: &Decisao, estado: &str, executada: bool) -> ex::DecisaoRegistrada {
    let (probabilidades, probabilidades_llm) = probs_ordenadas(&d.opcoes, &d.p_final, &d.p_llm);
    ex::DecisaoRegistrada {
        decisao_id: d.decisao_id.clone(),
        instante_unix_ms: d.instante_ms,
        situacao: d.situacao.clone(),
        probabilidades,
        probabilidades_llm,
        escolhida: d.escolhida.clone(),
        explorou: d.explorou,
        executada,
        recompensa: d.recompensa,
        partes: d.partes.iter().map(Parte::para_ex).collect(),
        nota: d.nota.clone(),
        estado: estado.to_owned(),
        experiencias: d.experiencias,
        ms_calculo: d.ms_calculo,
        detalhe_registrado: d.porque.is_some(),
        valores: d
            .porque
            .iter()
            .flat_map(|p| d.opcoes.iter().zip(&p.valores).zip(&p.amostras))
            .map(|((nome, valor), &amostras)| ex::ValorOpcao { nome: nome.clone(), valor: *valor, amostras })
            .collect(),
        parecidas: d
            .porque
            .iter()
            .flat_map(|p| &p.parecidas)
            .map(|p| ex::ExperienciaParecida {
                decisao_id: p.decisao_id.clone(),
                // o peso é cos⁴: a semelhança é a raiz quarta dele
                semelhanca: p.peso.max(0.0).powf(0.25),
                peso: p.peso,
                escolhida: p.escolhida.clone(),
                recompensa: p.recompensa,
                situacao: p.situacao.clone(),
            })
            .collect(),
        parecidas_total: d.porque.as_ref().map_or(0, |p| p.total),
        valor_antes: d.mudanca.and_then(|m| m.antes),
        valor_depois: d.mudanca.and_then(|m| m.depois),
        ajustes: d.ajustes.clone(),
    }
}

fn partes_de(p: &[ex::ParteRecompensa]) -> Vec<Parte> {
    p.iter().map(Parte::de).collect()
}

fn nao_existe(modelo: &str, tarefa: &str) -> String {
    format!("a tarefa \"{tarefa}\" do modelo \"{modelo}\" não tem nada registrado")
}

// ─── disco ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// `raiz/<modelo saneado>/<tarefa saneada>-<hash>`: o hash (FNV-1a do nome original) separa nomes que o saneamento
/// juntaria ("a/b" e "a_b") e os que só diferem em maiúsculas (o Windows não distingue).
fn pasta_da_tarefa(raiz: &Path, modelo: &str, tarefa: &str) -> PathBuf {
    raiz.join(sanear(modelo)).join(format!("{}-{:08x}", sanear(tarefa), fnv1a(tarefa.as_bytes()) >> 32))
}

/// Só `[A-Za-z0-9._-]`, até 64 caracteres; sem "."/".." nem ponto no começo/fim (o Windows apaga o do fim).
fn sanear(nome: &str) -> String {
    let mut s: String =
        nome.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    if s.starts_with('.') {
        s.replace_range(..1, "_");
    }
    if s.ends_with('.') {
        s.pop();
        s.push('_');
    }
    if s.is_empty() {
        s.push('_');
    }
    s
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// As pastas `raiz/*/*` (candidatas a tarefa).
fn pastas_de_tarefa(raiz: &Path) -> Vec<PathBuf> {
    let subpastas = |p: &Path| -> Vec<PathBuf> {
        fs::read_dir(p)
            .map(|it| it.filter_map(Result::ok).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    subpastas(raiz).iter().flat_map(|m| subpastas(m)).collect()
}

fn validar_meta(meta: &Meta, origem: &str) -> Result<(), String> {
    if meta.versao != VERSAO {
        return Err(format!("{origem}: formato versão {} (este motor lê a {VERSAO})", meta.versao));
    }
    if meta.dim != DIM {
        return Err(format!("{origem}: guarda {} números por situação (este motor usa {DIM})", meta.dim));
    }
    if meta.d_entrada == 0 || meta.d_entrada > MAX_ENTRADA {
        return Err(format!("{origem}: tamanho do resumo inválido ({})", meta.d_entrada));
    }
    if meta.semente_projecao != semente_de(meta.d_entrada) {
        return Err(format!("{origem}: a projeção gravada é outra (semente {:#x})", meta.semente_projecao));
    }
    Ok(())
}

fn ler_meta(pasta: &Path) -> Result<Option<Meta>, String> {
    let caminho = pasta.join(META);
    match fs::read(&caminho) {
        Ok(b) => serde_json::from_slice(&b)
            .map(Some)
            .map_err(|e| format!("o {} está corrompido ({e}); zere a tarefa para recomeçar", caminho.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(erro_disco("ler", &caminho, &e)),
    }
}

/// O que se aproveitou de `experiencias.jsonl` + `vetores.bin`.
struct Lido {
    exps: Vec<Decisao>,
    vetores: Vec<f32>,
    linhas: usize,
    n_vetores: usize,
    sobra_bytes: usize,
    descartadas: usize,
}

impl Lido {
    fn consertar(&self) -> bool {
        self.linhas != self.n_vetores || self.sobra_bytes != 0 || self.descartadas != 0
    }
    fn descricao(&self) -> String {
        format!(
            "{} linhas de experiência e {} vetores ({} bytes sobrando, {} ilegíveis): fico com as {} que batem",
            self.linhas,
            self.n_vetores,
            self.sobra_bytes,
            self.descartadas,
            self.exps.len()
        )
    }
}

/// Junta linha i com vetor i; o que sobra de um lado (queda no meio da gravação) ou não se lê é descartado em par,
/// para os dois continuarem alinhados.
fn separar(jsonl: &[u8], vetores: &[u8]) -> Lido {
    let todas = linhas(jsonl);
    let n_vetores = vetores.len() / BYTES_VETOR;
    let n = todas.len().min(n_vetores);
    let mut exps = Vec::with_capacity(n);
    let mut vet = Vec::with_capacity(n * DIM);
    let mut descartadas = 0;
    for (linha, bloco) in todas.iter().zip(vetores.as_chunks::<BYTES_VETOR>().0) {
        let v: Vec<f32> = bloco.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        match serde_json::from_slice::<Decisao>(linha) {
            Ok(d) if d.valida() && v.iter().all(|x| x.is_finite()) => {
                exps.push(d);
                vet.extend_from_slice(&v);
            }
            _ => descartadas += 1,
        }
    }
    Lido { exps, vetores: vet, linhas: todas.len(), n_vetores, sobra_bytes: vetores.len() % BYTES_VETOR, descartadas }
}

/// As últimas [`MAX_REGISTRO`] legíveis (da mais antiga para a mais nova) e quantas linhas o arquivo tem.
fn ler_registro(bytes: &[u8]) -> (VecDeque<Registrada>, usize) {
    let todas = linhas(bytes);
    let mut ultimas: Vec<Registrada> = todas
        .iter()
        .rev()
        .filter_map(|l| serde_json::from_slice::<Registrada>(l).ok())
        .filter(|r| r.d.valida())
        .take(MAX_REGISTRO)
        .collect();
    ultimas.reverse();
    (ultimas.into(), todas.len())
}

/// As linhas de um JSONL (a última sem `\n` conta: pode ser uma gravação interrompida, que não vai se ler).
fn linhas(bytes: &[u8]) -> Vec<&[u8]> {
    let mut v: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    if v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    v
}

struct Pacote<'a> {
    meta: Meta,
    experiencias: &'a [u8],
    decisoes: &'a [u8],
    vetores: &'a [u8],
}

fn abrir_pacote(b: &[u8]) -> Result<Pacote<'_>, String> {
    if !b.starts_with(MAGICO) {
        return Err("não é um arquivo de aprendizado do motor-llm (cabeçalho errado)".into());
    }
    let mut pos = MAGICO.len();
    let meta = fatia(b, &mut pos)?;
    let experiencias = fatia(b, &mut pos)?;
    let decisoes = fatia(b, &mut pos)?;
    let meta: Meta = serde_json::from_slice(meta).map_err(|e| format!("o meta.json do arquivo importado está corrompido ({e})"))?;
    Ok(Pacote { meta, experiencias, decisoes, vetores: &b[pos..] })
}

fn fatia<'a>(b: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let truncado = || "o arquivo de aprendizado está truncado".to_owned();
    let cabeca = b.get(*pos..*pos + 4).ok_or_else(truncado)?;
    let n = u32::from_le_bytes([cabeca[0], cabeca[1], cabeca[2], cabeca[3]]) as usize;
    let inicio = *pos + 4;
    let parte = b.get(inicio..inicio + n).ok_or_else(truncado)?;
    *pos = inicio + n;
    Ok(parte)
}

fn agora_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn trava<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // uma thread que entrou em pânico com a trava não deve derrubar o aprendizado de todas as outras
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn erro_disco(acao: &str, caminho: &Path, e: &io::Error) -> String {
    format!("não consegui {acao} ({}): {e}", caminho.display())
}

fn ler_ou_vazio(caminho: &Path) -> Result<Vec<u8>, String> {
    match fs::read(caminho) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(erro_disco("ler", caminho, &e)),
    }
}

fn linha_json<T: Serialize>(item: &T) -> Vec<u8> {
    let mut linha = serde_json::to_vec(item).unwrap_or_default();
    linha.push(b'\n');
    linha
}

fn jsonl<'a, T: Serialize + 'a>(itens: impl Iterator<Item = &'a T>) -> Vec<u8> {
    itens.flat_map(|i| linha_json(i)).collect()
}

fn json_meta(meta: &Meta) -> Vec<u8> {
    serde_json::to_vec_pretty(meta).unwrap_or_default()
}

fn bytes_de(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn temporario(caminho: &Path) -> PathBuf {
    let mut nome = caminho.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    nome.push(".tmp");
    caminho.with_file_name(nome)
}

fn escrever(caminho: &Path, conteudo: &[u8], sincronizar: bool) -> io::Result<()> {
    let mut f = fs::File::create(caminho)?;
    f.write_all(conteudo)?;
    if sincronizar { f.sync_all() } else { Ok(()) }
}

/// Grava num temporário e troca o nome: quem lê vê o arquivo velho inteiro ou o novo inteiro.
fn gravar_atomico(caminho: &Path, conteudo: &[u8], sincronizar: bool) -> io::Result<()> {
    let tmp = temporario(caminho);
    escrever(&tmp, conteudo, sincronizar)?;
    fs::rename(&tmp, caminho)
}

/// Reescreve experiências + vetores: os dois temporários inteiros primeiro, depois as duas trocas de nome seguidas
/// (a janela em que um é novo e o outro velho fica em microssegundos).
fn gravar_par(pasta: &Path, exps: &[Decisao], vetores: &[f32]) -> io::Result<()> {
    let (cv, ce) = (pasta.join(VETORES), pasta.join(EXPERIENCIAS));
    let (tv, te) = (temporario(&cv), temporario(&ce));
    escrever(&tv, &bytes_de(vetores), true)?;
    escrever(&te, &jsonl(exps.iter()), true)?;
    fs::rename(&tv, &cv)?;
    fs::rename(&te, &ce)
}

fn anexar(caminho: &Path, conteudo: &[u8]) -> io::Result<()> {
    fs::OpenOptions::new().create(true).append(true).open(caminho)?.write_all(conteudo)
}

/// Acrescenta uma experiência (vetor + linha). Se falhar no meio, desfaz a metade gravada: um vetor a mais
/// desalinharia todos os seguintes.
fn anexar_experiencia(pasta: &Path, d: &Decisao, v: &[f32]) -> io::Result<()> {
    let (cv, ce) = (pasta.join(VETORES), pasta.join(EXPERIENCIAS));
    let tamanho = |c: &Path| fs::metadata(c).map_or(0, |m| m.len());
    let (antes_v, antes_e) = (tamanho(&cv), tamanho(&ce));
    let r = anexar(&cv, &bytes_de(v)).and_then(|()| anexar(&ce, &linha_json(d)));
    if r.is_err() {
        for (c, antes) in [(&cv, antes_v), (&ce, antes_e)] {
            let _ = fs::OpenOptions::new().write(true).open(c).and_then(|f| f.set_len(antes));
        }
    }
    r
}

// ─── testes ─────────────────────────────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Instant;

    const MODELO: &str = "modelo-teste";
    const T0: i64 = 1_800_000_000_000;
    /// Tamanho do resumo sintético.
    const D: usize = 64;

    static PASTAS: AtomicU64 = AtomicU64::new(0);

    /// Pasta única em `%TEMP%`, apagada no fim do teste.
    struct PastaTemp(PathBuf);

    impl PastaTemp {
        fn nova(nome: &str) -> Self {
            let n = PASTAS.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("motorllm-aprendizado-{nome}-{}-{}-{n}", std::process::id(), agora_ms()));
            let _ = fs::remove_dir_all(&p);
            Self(p)
        }
        fn raiz(&self) -> PathBuf {
            self.0.clone()
        }
    }

    impl Drop for PastaTemp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Aprendizado {
        /// `n` experiências sintéticas direto na memória (sem disco): mede a varredura sem gastar minutos gravando.
        fn inserir_sinteticas(&self, tarefa: &str, n: usize, opcoes: &[String], semente: u64) {
            let arc = self.tarefa_arc(MODELO, tarefa);
            let mut t = trava(&arc);
            t.garantir_carregada().expect("carregar");
            t.d_entrada = Some(D);
            let mut s = semente;
            let p = vec![1.0 / opcoes.len() as f32; opcoes.len()];
            for i in 0..n {
                t.vetores.extend((0..DIM).map(|_| uniforme(&mut s) as f32 * 2.0 - 1.0));
                t.exps.push(Decisao {
                    decisao_id: format!("s{i}"),
                    instante_ms: T0 + i as i64 * 1_000,
                    situacao: String::new(),
                    opcoes: opcoes.to_vec(),
                    p_llm: p.clone(),
                    p_final: p.clone(),
                    escolhida: opcoes[i % opcoes.len()].clone(),
                    explorou: false,
                    recompensa: uniforme(&mut s) as f32 * 10.0 - 5.0,
                    partes: Vec::new(),
                    nota: String::new(),
                    experiencias: 0,
                    ms_calculo: 0,
                    porque: None,
                    mudanca: None,
                    ajustes: Vec::new(),
                });
            }
            t.recalcular_soma();
        }
    }

    fn vetor(semente: u64, escala: f32) -> Vec<f32> {
        let mut s = semente;
        (0..D).map(|_| (uniforme(&mut s) as f32 * 2.0 - 1.0) * escala).collect()
    }

    /// Uma situação: a parte comum a todas (como nos resumos de um modelo) + a própria + um ruído pequeno.
    fn situacao(propria: u64, ruido: u64) -> Vec<f32> {
        let comum = vetor(1, 1.0);
        let p = vetor(propria, 1.0);
        let r = vetor(ruido, 0.01);
        comum.iter().zip(&p).zip(&r).map(|((c, p), r)| c + p + r).collect()
    }

    fn nomes(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn decidir(ap: &Aprendizado, tarefa: &str, resumo: &[f32], opcoes: &[String], p: &[f32], modo: ex::Exploracao, agora: i64) -> Decidida {
        let d = Decidir { modelo: MODELO, tarefa, resumo, opcoes, p_llm: p, exploracao: modo, situacao: "teste", ms_calculo: 1 };
        ap.decidir_em(d, agora).expect("decidir")
    }

    fn final_(id: &str, g: f32) -> ex::Resultado {
        ex::Resultado { decisao_id: id.to_owned(), recompensa: g, r#final: true, executada: true, ..Default::default() }
    }

    fn parte(impacto: &str, valor: f32) -> ex::ParteRecompensa {
        ex::ParteRecompensa { impacto: impacto.to_owned(), valor, detalhe: String::new() }
    }

    fn p_de(d: &Decidida, nome: &str) -> f32 {
        d.probabilidades.iter().find(|p| p.nome == nome).map_or(-1.0, |p| p.p)
    }

    fn achar<'a>(det: &'a ex::DetalheTarefa, id: &str) -> &'a ex::DecisaoRegistrada {
        det.ultimas.iter().find(|d| d.decisao_id == id).expect("decisão no detalhe")
    }

    fn mesmas_probabilidades(a: &Decidida, b: &Decidida) {
        assert_eq!(a.probabilidades.len(), b.probabilidades.len());
        for (x, y) in a.probabilidades.iter().zip(&b.probabilidades) {
            assert_eq!(x.nome, y.nome);
            assert!((x.p - y.p).abs() < 1e-5, "{} {} × {}", x.nome, x.p, y.p);
        }
        assert_eq!(a.experiencias, b.experiencias);
    }

    /// "Aqui, água cura": atacar dá −3, ir para a água dá +5; o modelo acha que atacar é o melhor.
    fn treinar_agua(ap: &Aprendizado, tarefa: &str, rodadas: u64, op: &[String], p: &[f32]) {
        for i in 0..rodadas {
            let r = decidir(ap, tarefa, &situacao(100, 1_000 + i), op, p, ex::Exploracao::Treino, T0 + i as i64);
            let g = match r.escolhida.as_str() {
                "atacar" => -3.0,
                "ir_para_agua" => 5.0,
                _ => 0.0,
            };
            ap.resultado(&final_(&r.decisao_id, g)).expect("resultado");
        }
    }

    #[test]
    fn e_send_sync() {
        fn exige<T: Send + Sync>() {}
        exige::<Aprendizado>();
    }

    #[test]
    fn nomes_de_pasta() {
        assert_eq!(sanear("gemma-4-E4B-it"), "gemma-4-E4B-it");
        assert_eq!(sanear("minecraft/parceiro/combate"), "minecraft_parceiro_combate");
        assert_eq!(sanear(".."), "__");
        assert_eq!(sanear(""), "_");
        assert_eq!(sanear("ação."), "a__o_");
        let raiz = Path::new("r");
        assert_ne!(pasta_da_tarefa(raiz, "m", "a/b"), pasta_da_tarefa(raiz, "m", "a_b"));
        // o Windows não distingue maiúsculas: o hash separa as duas
        let (maiuscula, minuscula) = (pasta_da_tarefa(raiz, "m", "Combate"), pasta_da_tarefa(raiz, "m", "combate"));
        assert_ne!(maiuscula.to_string_lossy().to_lowercase(), minuscula.to_string_lossy().to_lowercase());
        assert_eq!(base36(0), "0");
        assert_eq!(base36(36 * 36 + 35), "10z");
        // a projeção é a mesma em qualquer reinício
        assert_eq!(matriz_projecao(D), matriz_projecao(D));
        assert_ne!(matriz_projecao(D)[..DIM], matriz_projecao(D + 1)[..DIM]);
    }

    #[test]
    fn sem_experiencia_fica_no_palpite() {
        let pasta = PastaTemp::nova("palpite");
        let ap = Aprendizado::com_semente(pasta.raiz(), 1);
        let op = nomes(&["recuar", "atacar", "fugir"]);
        let r = decidir(&ap, "t", &situacao(10, 11), &op, &[0.3, 0.6, 0.1], ex::Exploracao::Desligada, T0);
        assert_eq!(r.experiencias, 0);
        assert!(!r.explorou);
        assert_eq!(r.escolhida, "atacar");
        let ordem: Vec<&str> = r.probabilidades.iter().map(|x| x.nome.as_str()).collect();
        assert_eq!(ordem, ["atacar", "recuar", "fugir"]);
        for (f, l) in r.probabilidades.iter().zip(&r.probabilidades_llm) {
            assert_eq!(f.nome, l.nome);
            assert!((f.p - l.p).abs() < 1e-5);
        }
        assert!(r.decisao_id.starts_with('d'));
        // erros de entrada
        let curto = Decidir {
            modelo: MODELO,
            tarefa: "t",
            resumo: &[1.0; D],
            opcoes: &op[..1],
            p_llm: &[1.0],
            exploracao: ex::Exploracao::Auto,
            situacao: "",
            ms_calculo: 0,
        };
        assert!(ap.decidir_em(curto, T0).unwrap_err().contains("2 opções"));
        let repetida = nomes(&["a", "a"]);
        assert!(ap.decidir_em(Decidir { opcoes: &repetida, p_llm: &[0.5, 0.5], ..curto }, T0).unwrap_err().contains("duas vezes"));
    }

    #[test]
    fn aprende_so_na_situacao_certa() {
        let pasta = PastaTemp::nova("agua");
        let ap = Aprendizado::com_semente(pasta.raiz(), 42);
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        treinar_agua(&ap, "combate", 120, &op, &p);

        let a = decidir(&ap, "combate", &situacao(100, 9_999), &op, &p, ex::Exploracao::Desligada, T0 + 500);
        assert_eq!(a.escolhida, "ir_para_agua", "{a:?}");
        assert!(p_de(&a, "atacar") < 0.3, "{a:?}");
        assert!(a.experiencias > 50, "{a:?}");
        // o palpite volta igual, na ordem da final
        assert!((a.probabilidades_llm.iter().find(|x| x.nome == "atacar").unwrap().p - 0.6).abs() < 1e-6);

        let b = decidir(&ap, "combate", &situacao(200, 9_998), &op, &p, ex::Exploracao::Desligada, T0 + 501);
        assert_eq!(b.escolhida, "atacar", "{b:?}");
        assert_eq!(b.experiencias, 0, "{b:?}");
        for (nome, esperado) in op.iter().zip(p) {
            assert!((p_de(&b, nome) - esperado).abs() < 0.02, "{b:?}");
        }
    }

    fn contar(ap: &Aprendizado, tarefa: &str, modo: ex::Exploracao) -> (usize, HashMap<String, usize>) {
        let op = nomes(&["a", "b", "c", "d"]);
        let p = [0.6, 0.3, 0.05, 0.05];
        let resumo = situacao(5, 6);
        let mut explorou = 0;
        let mut escolhas: HashMap<String, usize> = HashMap::new();
        for i in 0..2_000 {
            let r = decidir(ap, tarefa, &resumo, &op, &p, modo, T0 + i);
            if r.explorou {
                explorou += 1;
                assert_ne!(r.escolhida, "a");
            }
            *escolhas.entry(r.escolhida).or_default() += 1;
        }
        (explorou, escolhas)
    }

    #[test]
    fn exploracao_respeita_o_modo() {
        let pasta = PastaTemp::nova("exploracao");
        let ap = Aprendizado::com_semente(pasta.raiz(), 7);
        let (desligada, esc) = contar(&ap, "desligada", ex::Exploracao::Desligada);
        assert_eq!(desligada, 0);
        assert_eq!(esc.get("a"), Some(&2_000));
        // AUTO: ε = 20 % sem experiência, só entre as de palpite ≥ 10 %
        let (auto, esc) = contar(&ap, "auto", ex::Exploracao::Auto);
        assert!((300..500).contains(&auto), "auto {auto}");
        assert!(!esc.contains_key("c") && !esc.contains_key("d"), "{esc:?}");
        // TREINO: ε = 60 %, entra qualquer opção
        let (treino, esc) = contar(&ap, "treino", ex::Exploracao::Treino);
        assert!(treino > auto + 400, "treino {treino} × auto {auto}");
        assert!(esc.get("c").copied().unwrap_or(0) > 200 && esc.get("d").copied().unwrap_or(0) > 200, "{esc:?}");
    }

    /// "Aqui, água cura" sem o modelo de linguagem: palpite de 0,014% na opção certa. Todo treino de 160 decisões tem de
    /// aprender, com qualquer semente (antes, uns 1 em cada 3 terminavam no palpite errado).
    #[test]
    fn treino_aprende_com_qualquer_semente() {
        let op = nomes(&["fugir", "atacar", "agua"]);
        let p = [0.7931, 0.20676, 0.00014];
        let s = situacao(30, 31);
        for semente in 0..60 {
            let pasta = PastaTemp::nova(&format!("treino-{semente}"));
            let ap = Aprendizado::com_semente(pasta.raiz(), semente);
            for i in 0..80 {
                let r = decidir(&ap, "agua", &s, &op, &p, ex::Exploracao::Treino, T0 + i);
                let g = match r.escolhida.as_str() {
                    "agua" => 5.0,
                    "atacar" => -4.0,
                    _ => -1.0,
                };
                ap.resultado(&final_(&r.decisao_id, g)).unwrap();
            }
            let fim = decidir(&ap, "agua", &s, &op, &p, ex::Exploracao::Desligada, T0 + 100);
            assert_eq!(fim.escolhida, "agua", "semente {semente}: {:?}", fim.probabilidades);
        }
    }

    #[test]
    fn ciclo_do_resultado() {
        let pasta = PastaTemp::nova("ciclo");
        let ap = Aprendizado::com_semente(pasta.raiz(), 3);
        let op = nomes(&["x", "y"]);
        let p = [0.7, 0.3];
        let s = situacao(20, 21);

        let r1 = decidir(&ap, "ciclo", &s, &op, &p, ex::Exploracao::Desligada, T0);
        let parcial = ex::Resultado {
            decisao_id: r1.decisao_id.clone(),
            recompensa: 1.5,
            r#final: false,
            executada: true,
            partes: vec![parte("dano", 1.5)],
            nota: "parcial".into(),
        };
        ap.resultado(&parcial).unwrap();
        let det = ap.tarefa(MODELO, "ciclo").unwrap();
        let resumo = det.resumo.clone().unwrap();
        assert_eq!((resumo.experiencias, resumo.abertas), (0, 1));
        let d1 = achar(&det, &r1.decisao_id);
        assert_eq!(d1.estado, "aberta");
        assert!((d1.recompensa - 1.5).abs() < 1e-6);
        assert_eq!((d1.nota.as_str(), d1.partes.len()), ("parcial", 1));

        let total = ex::Resultado {
            recompensa: 4.0,
            r#final: true,
            partes: vec![parte("dano", 1.5), parte("matou", 2.5)],
            nota: "fim".into(),
            ..parcial
        };
        ap.resultado(&total).unwrap();
        let det = ap.tarefa(MODELO, "ciclo").unwrap();
        assert_eq!(det.resumo.clone().unwrap().experiencias, 1);
        let d1 = achar(&det, &r1.decisao_id);
        assert_eq!((d1.estado.as_str(), d1.partes.len()), ("aprendida", 2));
        assert!((d1.recompensa - 4.0).abs() < 1e-6);
        assert!(ap.resultado(&final_(&r1.decisao_id, 1.0)).unwrap_err().contains("desconhecida"));

        let r2 = decidir(&ap, "ciclo", &s, &op, &p, ex::Exploracao::Desligada, T0 + 1);
        ap.resultado(&ex::Resultado { decisao_id: r2.decisao_id.clone(), executada: false, ..Default::default() }).unwrap();
        let det = ap.tarefa(MODELO, "ciclo").unwrap();
        assert_eq!(achar(&det, &r2.decisao_id).estado, "ignorada");
        assert!(!achar(&det, &r2.decisao_id).executada);
        assert_eq!(det.resumo.unwrap().experiencias, 1);

        assert!(ap.resultado(&final_("d0-nunca-existiu", 1.0)).unwrap_err().contains("desconhecida"));

        let r3 = decidir(&ap, "ciclo", &s, &op, &p, ex::Exploracao::Desligada, T0 + 2);
        ap.expirar_em(T0 + 2 + 600_000);
        assert_eq!(achar(&ap.tarefa(MODELO, "ciclo").unwrap(), &r3.decisao_id).estado, "aberta");
        ap.expirar_em(T0 + 2 + 600_001);
        let det = ap.tarefa(MODELO, "ciclo").unwrap();
        assert_eq!(achar(&det, &r3.decisao_id).estado, "expirada");
        assert!(ap.resultado(&final_(&r3.decisao_id, 1.0)).is_err());
        let resumo = det.resumo.unwrap();
        assert_eq!((resumo.experiencias, resumo.decisoes, resumo.abertas), (1, 3, 0));
        assert!((resumo.recompensa_media_recente - 4.0).abs() < 1e-6);
        assert_eq!(det.curva.len(), 1);
        assert_eq!(det.curva[0].instante_unix_ms, T0 / 60_000 * 60_000);
        // o mais novo primeiro
        assert_eq!(det.ultimas[0].decisao_id, r3.decisao_id);

        // e os contadores sobrevivem a um reinício
        let ap2 = Aprendizado::com_semente(pasta.raiz(), 4);
        let resumo = ap2.tarefa(MODELO, "ciclo").unwrap().resumo.unwrap();
        assert_eq!((resumo.experiencias, resumo.decisoes), (1, 3));
    }

    #[test]
    fn reprocessar_muda_a_decisao_seguinte() {
        let pasta = PastaTemp::nova("reprocessar");
        let ap = Aprendizado::com_semente(pasta.raiz(), 5);
        let op = nomes(&["atacar", "recuar"]);
        let p = [0.6, 0.4];
        let mut ids = Vec::new();
        for i in 0..10 {
            let r = decidir(&ap, "rep", &situacao(30, 300 + i), &op, &p, ex::Exploracao::Desligada, T0 + i as i64);
            assert_eq!(r.escolhida, "atacar");
            ap.resultado(&final_(&r.decisao_id, 5.0)).unwrap();
            ids.push(r.decisao_id);
        }
        let antes = decidir(&ap, "rep", &situacao(30, 399), &op, &p, ex::Exploracao::Desligada, T0 + 20);
        assert!(p_de(&antes, "atacar") > 0.9, "{antes:?}");

        let mut novas: Vec<ex::NovaRecompensa> = ids
            .iter()
            .map(|id| ex::NovaRecompensa { decisao_id: id.clone(), recompensa: -5.0, partes: vec![parte("dano", -5.0)] })
            .collect();
        novas.push(ex::NovaRecompensa { decisao_id: "nao-existe".into(), recompensa: 9.0, partes: Vec::new() });
        assert_eq!(ap.reprocessar(MODELO, "rep", &novas).unwrap(), 10);

        let depois = decidir(&ap, "rep", &situacao(30, 398), &op, &p, ex::Exploracao::Desligada, T0 + 21);
        assert!(p_de(&depois, "atacar") < 0.1, "{depois:?}");
        assert_eq!(depois.escolhida, "recuar");
        let det = ap.tarefa(MODELO, "rep").unwrap();
        assert!((achar(&det, &ids[0]).recompensa + 5.0).abs() < 1e-6);

        // vale também depois de reiniciar
        let ap2 = Aprendizado::com_semente(pasta.raiz(), 6);
        let r = decidir(&ap2, "rep", &situacao(30, 397), &op, &p, ex::Exploracao::Desligada, T0 + 22);
        assert!(p_de(&r, "atacar") < 0.1, "{r:?}");
        assert!(
            ap.reprocessar(MODELO, "rep", &[ex::NovaRecompensa { decisao_id: ids[0].clone(), recompensa: f32::NAN, partes: Vec::new() }])
                .is_err()
        );
    }

    #[test]
    fn persiste_exporta_e_importa() {
        let pasta = PastaTemp::nova("persistir");
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        let a = situacao(100, 77_777);
        let p1 = {
            let ap = Aprendizado::com_semente(pasta.raiz(), 8);
            treinar_agua(&ap, "persistir", 60, &op, &p);
            decidir(&ap, "persistir", &a, &op, &p, ex::Exploracao::Desligada, T0 + 1_000)
        };
        assert!(p1.experiencias > 0);

        let ap2 = Aprendizado::com_semente(pasta.raiz(), 9);
        // a lista vem do disco, sem carregar a tarefa
        let lista = ap2.tarefas();
        let r = lista.tarefas.iter().find(|t| t.tarefa == "persistir").expect("tarefa listada");
        assert_eq!((r.modelo.as_str(), r.experiencias, r.decisoes, r.abertas), (MODELO, 60, 60, 0));
        assert!(r.ultima_atividade_unix_ms >= T0);
        let p2 = decidir(&ap2, "persistir", &a, &op, &p, ex::Exploracao::Desligada, T0 + 2_000);
        mesmas_probabilidades(&p1, &p2);

        let arquivo = ap2.exportar(MODELO, "persistir").unwrap();
        assert!(arquivo.starts_with(MAGICO));
        ap2.importar(MODELO, "copia", &arquivo).unwrap();
        let p3 = decidir(&ap2, "copia", &a, &op, &p, ex::Exploracao::Desligada, T0 + 3_000);
        mesmas_probabilidades(&p1, &p3);
        let resumo = ap2.tarefa(MODELO, "copia").unwrap().resumo.unwrap();
        assert_eq!((resumo.tarefa.as_str(), resumo.experiencias), ("copia", 60));
        // a cópia é outra tarefa: lista as duas
        assert_eq!(ap2.tarefas().tarefas.len(), 2);

        assert!(ap2.importar("outro-modelo", "x", &arquivo).unwrap_err().contains("mesmo modelo"));
        assert!(ap2.importar(MODELO, "x", b"lixo").is_err());
        assert!(ap2.importar(MODELO, "x", &arquivo[..20]).is_err());
        assert!(ap2.exportar(MODELO, "nunca-usada").is_err());

        // resumo de outro tamanho = outro modelo
        let curto = vec![0.5; 32];
        let d = Decidir {
            modelo: MODELO,
            tarefa: "persistir",
            resumo: &curto,
            opcoes: &op,
            p_llm: &p,
            exploracao: ex::Exploracao::Auto,
            situacao: "",
            ms_calculo: 0,
        };
        let e = ap2.decidir_em(d, T0).unwrap_err();
        assert!(e.contains("32") && e.contains("64"), "{e}");
    }

    #[test]
    fn zerar_volta_ao_palpite() {
        let pasta = PastaTemp::nova("zerar");
        let ap = Aprendizado::com_semente(pasta.raiz(), 10);
        let op = nomes(&["atacar", "recuar"]);
        let p = [0.6, 0.4];
        for i in 0..10 {
            let r = decidir(&ap, "zerar", &situacao(40, 400 + i), &op, &p, ex::Exploracao::Desligada, T0 + i as i64);
            ap.resultado(&final_(&r.decisao_id, 5.0)).unwrap();
        }
        let aberta = decidir(&ap, "zerar", &situacao(40, 499), &op, &p, ex::Exploracao::Desligada, T0 + 50);
        assert!(p_de(&aberta, "atacar") > 0.9);

        ap.zerar(MODELO, "zerar").unwrap();
        assert!(!pasta_da_tarefa(&pasta.raiz(), MODELO, "zerar").exists());
        assert!(ap.tarefas().tarefas.iter().all(|t| t.tarefa != "zerar"));
        assert!(ap.tarefa(MODELO, "zerar").is_err());
        assert!(ap.resultado(&final_(&aberta.decisao_id, 1.0)).is_err());
        let r = decidir(&ap, "zerar", &situacao(40, 498), &op, &p, ex::Exploracao::Desligada, T0 + 60);
        assert_eq!(r.experiencias, 0);
        assert!((p_de(&r, "atacar") - 0.6).abs() < 1e-5);
        // zerar o que não existe não é erro
        ap.zerar(MODELO, "nunca-usada").unwrap();
    }

    #[test]
    fn decidir_com_vinte_mil_e_rapido() {
        let pasta = PastaTemp::nova("desempenho");
        let ap = Aprendizado::com_semente(pasta.raiz(), 11);
        let op = nomes(&["a", "b", "c", "d", "e", "f"]);
        let p = [0.3, 0.2, 0.2, 0.1, 0.1, 0.1];
        ap.inserir_sinteticas("perf", MAX_EXPERIENCIAS, &op, 12);
        // a 1ª chamada aquece o rayon e gera a projeção
        decidir(&ap, "perf", &vetor(13, 1.0), &op, &p, ex::Exploracao::Auto, T0);
        let mut tempos = Vec::new();
        for i in 0..20 {
            let t = Instant::now();
            let r = decidir(&ap, "perf", &vetor(14 + i, 1.0), &op, &p, ex::Exploracao::Auto, T0 + i as i64);
            tempos.push(t.elapsed().as_secs_f64() * 1_000.0);
            assert_eq!(r.probabilidades.len(), op.len());
        }
        tempos.sort_by(f64::total_cmp);
        let (mediana, pior) = (tempos[tempos.len() / 2], tempos[tempos.len() - 1]);
        println!("decidir com {MAX_EXPERIENCIAS} experiências: mediana {mediana:.2} ms, pior {pior:.2} ms");
        assert!(pior < 50.0, "mediana {mediana:.2} ms, pior {pior:.2} ms");
    }

    #[test]
    fn poda_mantem_as_mais_novas() {
        let pasta = PastaTemp::nova("poda");
        let ap = Aprendizado::com_semente(pasta.raiz(), 15);
        let op = nomes(&["a", "b"]);
        ap.inserir_sinteticas("poda", PODAR_ACIMA_DE + 1, &op, 16);
        let arc = ap.tarefa_arc(MODELO, "poda");
        let mut t = trava(&arc);
        t.garantir_pasta().unwrap();
        t.podar();
        assert_eq!(t.exps.len(), MAX_EXPERIENCIAS);
        assert_eq!(t.vetores.len(), MAX_EXPERIENCIAS * DIM);
        assert_eq!(t.exps[0].decisao_id, format!("s{}", PODAR_ACIMA_DE + 1 - MAX_EXPERIENCIAS));
        assert_eq!(linhas(&fs::read(t.pasta.join(EXPERIENCIAS)).unwrap()).len(), MAX_EXPERIENCIAS);
        assert_eq!(fs::metadata(t.pasta.join(VETORES)).unwrap().len() as usize, MAX_EXPERIENCIAS * BYTES_VETOR);

        // o registro compacta ao passar de 2 500 linhas
        t.linhas_registro = COMPACTAR_REGISTRO_ACIMA_DE;
        let d = t.exps[0].clone();
        t.registrar(Registrada { d, estado: IGNORADA.into(), executada: false });
        assert_eq!(t.linhas_registro, 1);
        assert_eq!(linhas(&fs::read(t.pasta.join(DECISOES)).unwrap()).len(), 1);
    }

    #[test]
    fn arquivos_truncados_carregam_o_que_bate() {
        let pasta = PastaTemp::nova("truncado");
        let op = nomes(&["atacar", "recuar"]);
        let p = [0.6, 0.4];
        {
            let ap = Aprendizado::com_semente(pasta.raiz(), 17);
            for i in 0..10 {
                let r = decidir(&ap, "trunc", &situacao(50, 500 + i), &op, &p, ex::Exploracao::Desligada, T0 + i as i64);
                ap.resultado(&final_(&r.decisao_id, 2.0)).unwrap();
            }
        }
        let dir = pasta_da_tarefa(&pasta.raiz(), MODELO, "trunc");
        // vetores.bin cortado no meio do 8º vetor, e meia linha no fim do jsonl
        fs::OpenOptions::new().write(true).open(dir.join(VETORES)).unwrap().set_len((7 * BYTES_VETOR + 100) as u64).unwrap();
        anexar(&dir.join(EXPERIENCIAS), b"{\"decisao_id\":\"meia").unwrap();

        let ap2 = Aprendizado::com_semente(pasta.raiz(), 18);
        assert_eq!(ap2.tarefa(MODELO, "trunc").unwrap().resumo.unwrap().experiencias, 7);
        assert_eq!(fs::metadata(dir.join(VETORES)).unwrap().len() as usize, 7 * BYTES_VETOR);
        assert_eq!(linhas(&fs::read(dir.join(EXPERIENCIAS)).unwrap()).len(), 7);
        // e continua aprendendo alinhado
        let r = decidir(&ap2, "trunc", &situacao(50, 599), &op, &p, ex::Exploracao::Desligada, T0 + 100);
        ap2.resultado(&final_(&r.decisao_id, 1.0)).unwrap();
        assert_eq!(fs::metadata(dir.join(VETORES)).unwrap().len() as usize, 8 * BYTES_VETOR);
        assert_eq!(linhas(&fs::read(dir.join(EXPERIENCIAS)).unwrap()).len(), 8);

        // meta.json quebrado: erro claro, sem pânico; zerar recupera
        fs::write(dir.join(META), b"{quebrado").unwrap();
        let ap3 = Aprendizado::com_semente(pasta.raiz(), 19);
        assert!(ap3.tarefa(MODELO, "trunc").unwrap_err().contains("corrompido"));
        let d = Decidir {
            modelo: MODELO,
            tarefa: "trunc",
            resumo: &situacao(50, 598),
            opcoes: &op,
            p_llm: &p,
            exploracao: ex::Exploracao::Auto,
            situacao: "",
            ms_calculo: 0,
        };
        assert!(ap3.decidir_em(d, T0).is_err());
        ap3.zerar(MODELO, "trunc").unwrap();
        assert_eq!(ap3.decidir_em(d, T0).unwrap().experiencias, 0);
    }

    // ─── porquê, matriz, pontos, ajustes, sugestões ─────────────────────────────────────────────────────────────

    /// Uma decisão gravada pelo motor de antes (sem porquê, mudança nem ajustes): lê, decide igual, exporta e volta.
    #[test]
    fn le_o_formato_antigo() {
        let pasta = PastaTemp::nova("antigo");
        let op = nomes(&["atacar", "recuar"]);
        let p = [0.6, 0.4];
        {
            let ap = Aprendizado::com_semente(pasta.raiz(), 1);
            for i in 0..12 {
                let r = decidir(&ap, "antiga", &situacao(70, 700 + i), &op, &p, ex::Exploracao::Desligada, T0 + i as i64);
                ap.resultado(&final_(&r.decisao_id, 3.0)).unwrap();
            }
        }
        // reescreve os arquivos exatamente com os campos de antes
        let dir = pasta_da_tarefa(&pasta.raiz(), MODELO, "antiga");
        let campos = [
            "decisao_id", "instante_ms", "situacao", "opcoes", "p_llm", "p_final", "escolhida", "explorou", "recompensa", "partes", "nota",
            "experiencias", "ms_calculo", "estado", "executada",
        ];
        for arquivo in [EXPERIENCIAS, DECISOES] {
            let novo: String = fs::read_to_string(dir.join(arquivo))
                .unwrap()
                .lines()
                .map(|l| {
                    let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
                    v.as_object_mut().unwrap().retain(|k, _| campos.contains(&k.as_str()));
                    format!("{v}\n")
                })
                .collect();
            assert!(!novo.contains("porque") && !novo.contains("mudanca"));
            fs::write(dir.join(arquivo), novo).unwrap();
        }
        let ap = Aprendizado::com_semente(pasta.raiz(), 2);
        let det = ap.tarefa(MODELO, "antiga").unwrap();
        assert_eq!(det.resumo.unwrap().experiencias, 12);
        assert!(det.ultimas.iter().all(|d| !d.detalhe_registrado && d.valores.is_empty() && d.valor_depois.is_none()), "não registrado");
        // a matriz sai das experiências: vale para os dados antigos também
        let m = ap.matriz(MODELO, "antiga").unwrap();
        assert_eq!((m.linhas.len(), m.experiencias, m.fora), (1, 12, 0));
        // daqui para frente, registra
        let r = decidir(&ap, "antiga", &situacao(70, 799), &op, &p, ex::Exploracao::Desligada, T0 + 100);
        ap.resultado(&final_(&r.decisao_id, 3.0)).unwrap();
        let det = ap.tarefa(MODELO, "antiga").unwrap();
        assert!(achar(&det, &r.decisao_id).detalhe_registrado);
        // um arquivo exportado antes dos ajustes (sem o campo no meta) entra e não mexe nos ajustes atuais
        ap.ajustar(MODELO, "antiga", "atacar", Some((ajustes::TipoAjuste::Somar, 1.0)), "manual").unwrap();
        let novo = ap.exportar(MODELO, "antiga").unwrap();
        let pac = abrir_pacote(&novo).unwrap();
        let meta = json_meta(&Meta { ajustes: None, ..pac.meta.clone() });
        let mut velho = MAGICO.to_vec();
        for parte in [&meta[..], pac.experiencias, pac.decisoes] {
            velho.extend_from_slice(&(parte.len() as u32).to_le_bytes());
            velho.extend_from_slice(parte);
        }
        velho.extend_from_slice(pac.vetores);
        ap.importar(MODELO, "antiga", &velho).unwrap();
        assert_eq!(ap.ajustes(MODELO, "antiga").unwrap().opcoes.len(), 1);
    }

    #[test]
    fn porque_matriz_e_celula_batem_com_a_decisao() {
        let pasta = PastaTemp::nova("matriz");
        let ap = Aprendizado::com_semente(pasta.raiz(), 42);
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        treinar_agua(&ap, "combate", 80, &op, &p);
        let det = ap.tarefa_com(MODELO, "combate", 500).unwrap();
        // a última teve experiência parecida: valores, parecidas em ordem e a mudança registrada
        let d = &det.ultimas[0];
        assert!(d.detalhe_registrado && d.parecidas_total > 50 && d.parecidas.len() == MAX_PARECIDAS);
        assert!(d.parecidas.windows(2).all(|w| w[0].peso >= w[1].peso) && d.parecidas[0].semelhanca > 0.9);
        assert!(d.valor_antes.is_some() && d.valor_depois.is_some());
        let v = |n: &str| d.valores.iter().find(|x| x.nome == n).unwrap().valor;
        assert!(v("atacar").unwrap() < 0.0 && v("ir_para_agua").unwrap() > 0.0);
        // a primeira não tinha nenhuma: sem valor, não zero
        let primeira = det.ultimas.last().unwrap();
        assert!(primeira.valores.iter().all(|x| x.valor.is_none()) && primeira.valor_antes.is_none());
        // o porquê não vai para as experiências (só para o registro)
        let dir = pasta_da_tarefa(&pasta.raiz(), MODELO, "combate");
        assert!(!fs::read_to_string(dir.join(EXPERIENCIAS)).unwrap().contains("porque"));

        // outra situação, com um só exemplo: linha própria, e a opção nunca tentada nela fica sem dados
        let r = decidir(&ap, "combate", &situacao(200, 1), &op, &p, ex::Exploracao::Desligada, T0 + 900);
        ap.resultado(&final_(&r.decisao_id, 1.0)).unwrap();
        let m = ap.matriz(MODELO, "combate").unwrap();
        assert_eq!(m.linhas.len(), 2, "{m:?}");
        assert_eq!(m.linhas.iter().map(|l| l.experiencias).sum::<u32>(), 81);
        let coluna = |n: &str| m.opcoes.iter().position(|c| c.nome == n).unwrap();
        assert_eq!(m.linhas[0].celulas[coluna("atacar")].experiencias, 1);
        assert!(m.linhas[0].celulas[coluna("ir_para_agua")].valor.is_none());

        // a célula é o mesmo número que a decisão usaria naquela situação; as contribuições somam o valor
        let linha = &m.linhas[1];
        let c = ap.celula(MODELO, "combate", &linha.id, "atacar").unwrap();
        let valor = linha.celulas[coluna("atacar")].valor.unwrap();
        assert_eq!(c.valor, Some(valor));
        assert!(valor < 0.0);
        let soma: f32 = c.origens.iter().map(|o| o.contribuicao).sum();
        assert!((soma - valor).abs() < 1e-3, "{soma} × {valor}");
        assert!((c.no_tempo.last().unwrap().valor - valor).abs() < 1e-5);
        let arc = ap.tarefa_arc(MODELO, "combate");
        let t = trava(&arc);
        let i = t.exps.iter().position(|e| e.decisao_id == linha.id).unwrap();
        let na_decisao = t.valor_de(&t.vetores[i * DIM..(i + 1) * DIM], "atacar").unwrap();
        assert!((na_decisao - valor).abs() < 1e-5);
    }

    /// A conta de ANTES dos ajustes existirem, escrita de novo aqui: com zero ajustes o motor tem de dar o mesmo.
    fn conta_original(t: &Tarefa, q: &[f32], opcoes: &[String], p_llm: &[f32]) -> Vec<f64> {
        let mu = t.centro();
        let qc: Vec<f32> = q.iter().zip(&mu).map(|(a, m)| a - m).collect();
        let nq = qc.iter().map(|x| x * x).sum::<f32>().sqrt();
        let (mut n, mut g) = (vec![0f64; opcoes.len()], vec![0f64; opcoes.len()]);
        for (v, e) in t.vetores.as_chunks::<DIM>().0.iter().zip(&t.exps) {
            let w = f64::from(peso(v, &mu, &qc, nq));
            if w > 0.0
                && let Some(i) = opcoes.iter().position(|o| *o == e.escolhida)
            {
                n[i] += w;
                g[i] += w * f64::from(e.recompensa);
            }
        }
        let s = sigma(&t.exps);
        let lp: Vec<f64> = p_llm.iter().map(|&p| f64::from(p).max(1e-9).ln()).collect();
        let lmax = lp.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let logits: Vec<f64> = (0..opcoes.len())
            .map(|i| {
                let palpite = lp[i] - lmax;
                if n[i] > 0.0 {
                    let w = n[i] / (n[i] + 3.0);
                    (1.0 - w) * palpite + w * (2.0 * (g[i] / n[i]) / s).clamp(-6.0, 6.0)
                } else {
                    palpite
                }
            })
            .collect();
        let m = logits.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let e: Vec<f64> = logits.iter().map(|x| (x - m).exp()).collect();
        let soma: f64 = e.iter().sum();
        e.iter().map(|x| x / soma).collect()
    }

    #[test]
    fn sem_ajuste_decide_identico() {
        let (pa, pb) = (PastaTemp::nova("ident-a"), PastaTemp::nova("ident-b"));
        let (a, b) = (Aprendizado::com_semente(pa.raiz(), 99), Aprendizado::com_semente(pb.raiz(), 99));
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        for i in 0..150u64 {
            // no meio, `b` ganha um ajuste de cada tipo e os perde de novo, sem decidir entre um e outro
            if i == 60 {
                use ajustes::TipoAjuste as T;
                for t in [T::Somar, T::Travar, T::Forcar, T::Proibir] {
                    b.ajustar(MODELO, "x", "recuar", Some((t, 2.0)), "manual").unwrap();
                }
                b.limitar_exploracao(MODELO, "x", Some(0.0)).unwrap();
                b.ajustar(MODELO, "x", "recuar", None, "manual").unwrap();
                b.limitar_exploracao(MODELO, "x", None).unwrap();
            }
            let modo = [ex::Exploracao::Auto, ex::Exploracao::Treino, ex::Exploracao::Desligada][i as usize % 3];
            let s = situacao(100 + i % 2, 5_000 + i);
            let (ra, rb) = (decidir(&a, "x", &s, &op, &p, modo, T0 + i as i64), decidir(&b, "x", &s, &op, &p, modo, T0 + i as i64));
            // bit a bit: as probabilidades, a escolhida e até o sorteio da exploração
            assert_eq!((&ra.escolhida, ra.explorou, &ra.probabilidades), (&rb.escolhida, rb.explorou, &rb.probabilidades), "{i}");
            assert!(!ra.ajuste_manual && !rb.ajuste_manual);
            let g = if ra.escolhida == "atacar" { -3.0 } else { 2.0 };
            a.resultado(&final_(&ra.decisao_id, g)).unwrap();
            b.resultado(&final_(&rb.decisao_id, g)).unwrap();
        }
        let arc = b.tarefa_arc(MODELO, "x");
        let t = trava(&arc);
        for i in 0..10 {
            let q = projetar(&b.projecao(D), &situacao(100, 9_000 + i));
            assert_eq!(t.calcular(&q, &op, &p).p_final, conta_original(&t, &q, &op, &p));
        }
    }

    #[test]
    fn ajustes_mudam_a_decisao_e_saem_sem_rastro() {
        use ajustes::TipoAjuste as T;
        let pasta = PastaTemp::nova("ajustes");
        let ap = Aprendizado::com_semente(pasta.raiz(), 5);
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        treinar_agua(&ap, "aj", 60, &op, &p);
        let agora = |ap: &Aprendizado, op: &[String], p: &[f32]| decidir(ap, "aj", &situacao(100, 1), op, p, ex::Exploracao::Desligada, T0 + 500);
        let antes = agora(&ap, &op, &p);
        assert_eq!(antes.escolhida, "ir_para_agua");

        assert!(ap.pontos(MODELO, "aj").is_empty());
        ap.ajustar(MODELO, "aj", "ir_para_agua", Some((T::Proibir, 0.0)), "manual").unwrap();
        assert_eq!(ap.pontos(MODELO, "aj")[0].motivo, pontos::ANTES_DE_AJUSTAR);
        let d = agora(&ap, &op, &p);
        assert!(d.escolhida != "ir_para_agua" && p_de(&d, "ir_para_agua") == 0.0 && d.ajuste_manual);
        // nem explorando
        for i in 0..200 {
            let r = decidir(&ap, "aj", &situacao(100, 1), &op, &p, ex::Exploracao::Treino, T0 + 600 + i);
            assert_ne!(r.escolhida, "ir_para_agua");
        }
        assert_eq!(ap.pontos(MODELO, "aj").len(), 1, "só antes da primeira mudança");
        let registrada = &ap.tarefa(MODELO, "aj").unwrap().ultimas[0];
        assert_eq!(registrada.ajustes, ["ir_para_agua: proibida"]);

        // proibir todas: recusa, dizendo qual lista ficaria vazia; a que já valia continua
        ap.ajustar(MODELO, "aj", "atacar", Some((T::Proibir, 0.0)), "manual").unwrap();
        let e = ap.ajustar(MODELO, "aj", "recuar", Some((T::Proibir, 0.0)), "manual").unwrap_err();
        assert!(e.contains("nenhuma opção"), "{e}");
        assert_eq!(ap.ajustes(MODELO, "aj").unwrap().opcoes.len(), 2);
        // uma lista nova só com proibidas: escolhe assim mesmo, e a decisão conta que foi assim
        let d = agora(&ap, &op[..1].iter().chain(&op[2..]).cloned().collect::<Vec<_>>(), &[0.6, 0.4]);
        assert!(!d.escolhida.is_empty());
        let todas = ap.tarefa_com(MODELO, "aj", usize::MAX).unwrap().ultimas;
        assert!(todas.iter().any(|x| x.ajustes.iter().any(|a| a.contains("não aplicada"))));
        ap.ajustar(MODELO, "aj", "atacar", None, "manual").unwrap();

        // forçar vence tudo; travar fixa a nota; valores fora da escala e opções desconhecidas são recusados
        ap.ajustar(MODELO, "aj", "recuar", Some((T::Forcar, 0.0)), "manual").unwrap();
        assert_eq!(decidir(&ap, "aj", &situacao(100, 1), &op, &p, ex::Exploracao::Treino, T0 + 900).escolhida, "recuar");
        ap.ajustar(MODELO, "aj", "recuar", None, "manual").unwrap();
        ap.ajustar(MODELO, "aj", "ir_para_agua", Some((T::Travar, -6.0)), "manual").unwrap();
        assert_ne!(agora(&ap, &op, &p).escolhida, "ir_para_agua");
        assert!(ap.ajustar(MODELO, "aj", "recuar", Some((T::Travar, 50.0)), "manual").is_err());
        assert!(ap.ajustar(MODELO, "aj", "voar", Some((T::Forcar, 0.0)), "manual").is_err());

        // sobrevive a reabrir e a zerar (é da pessoa); tirado, volta ao aprendido
        let ap2 = Aprendizado::com_semente(pasta.raiz(), 6);
        assert_ne!(agora(&ap2, &op, &p).escolhida, "ir_para_agua");
        ap2.ajustar(MODELO, "aj", "ir_para_agua", None, "manual").unwrap();
        let ap3 = Aprendizado::com_semente(pasta.raiz(), 7);
        let depois = agora(&ap3, &op, &p);
        assert_eq!(depois.escolhida, "ir_para_agua");
        for (x, y) in antes.probabilidades.iter().zip(&depois.probabilidades) {
            assert!((x.p - y.p).abs() < 1e-4 && x.nome == y.nome, "{x:?} {y:?}");
        }
        ap3.ajustar(MODELO, "aj", "atacar", Some((T::Somar, 2.0)), "manual").unwrap();
        ap3.zerar(MODELO, "aj").unwrap();
        assert_eq!(ap3.ajustes(MODELO, "aj").unwrap().opcoes.len(), 1);
        assert_eq!(ap3.tarefa(MODELO, "aj").unwrap().resumo.unwrap().experiencias, 0);
    }

    #[test]
    fn pontos_de_restauracao() {
        let pasta = PastaTemp::nova("pontos");
        let ap = Aprendizado::com_semente(pasta.raiz(), 21);
        let op = nomes(&["atacar", "recuar", "ir_para_agua"]);
        let p = [0.6, 0.3, 0.1];
        assert!(ap.criar_ponto(MODELO, "pt", "").is_err(), "nada gravado ainda");
        treinar_agua(&ap, "pt", 30, &op, &p);
        let meu = ap.criar_ponto(MODELO, "pt", " antes da luta ").unwrap();
        assert_eq!((meu.nome.as_str(), meu.experiencias, meu.automatico()), ("antes da luta", 30, false));
        let exps = |ap: &Aprendizado| ap.tarefa(MODELO, "pt").map(|d| d.resumo.unwrap().experiencias).unwrap_or(0);

        // zerar cria o dele e não leva os pontos junto; a lista de tarefas não os confunde com tarefas
        ap.zerar(MODELO, "pt").unwrap();
        assert_eq!(exps(&ap), 0);
        assert_eq!(ap.pontos(MODELO, "pt").iter().map(|x| x.motivo.as_str()).collect::<Vec<_>>(), [pontos::ANTES_DE_ZERAR, "manual"]);
        assert!(ap.tarefas().tarefas.is_empty());
        ap.voltar_ao_ponto(MODELO, "pt", &meu.id).unwrap();
        assert_eq!(exps(&ap), 30);

        // voltar também se desfaz: o estado de antes de voltar vira ponto
        treinar_agua(&ap, "pt", 5, &op, &p);
        ap.voltar_ao_ponto(MODELO, "pt", &meu.id).unwrap();
        assert_eq!(exps(&ap), 30);
        let desfazer = ap.pontos(MODELO, "pt").into_iter().find(|x| x.motivo == pontos::ANTES_DE_VOLTAR).unwrap();
        ap.voltar_ao_ponto(MODELO, "pt", &desfazer.id).unwrap();
        assert_eq!(exps(&ap), 35);

        // importar e reprocessar também criam; reprocessar o que não existe, não
        let arquivo = ap.exportar(MODELO, "pt").unwrap();
        ap.importar(MODELO, "pt", &arquivo).unwrap();
        assert_eq!(ap.pontos(MODELO, "pt")[0].motivo, pontos::ANTES_DE_IMPORTAR);
        let nova = |id: &str| [ex::NovaRecompensa { decisao_id: id.into(), recompensa: 1.0, partes: Vec::new() }];
        let quantos = ap.pontos(MODELO, "pt").len();
        ap.reprocessar(MODELO, "pt", &nova("nao-existe")).unwrap();
        assert_eq!(ap.pontos(MODELO, "pt").len(), quantos);
        let id = ap.tarefa(MODELO, "pt").unwrap().ultimas[0].decisao_id.clone();
        ap.reprocessar(MODELO, "pt", &nova(&id)).unwrap();
        assert_eq!(ap.pontos(MODELO, "pt")[0].motivo, pontos::ANTES_DE_REPROCESSAR);

        // os automáticos têm teto; o da pessoa fica
        for _ in 0..14 {
            ap.reprocessar(MODELO, "pt", &nova(&id)).unwrap();
        }
        let l = ap.pontos(MODELO, "pt");
        assert_eq!(l.iter().filter(|x| x.automatico()).count(), 10);
        assert!(l.iter().any(|x| x.id == meu.id));
        ap.apagar_ponto(MODELO, "pt", &meu.id).unwrap();
        assert!(ap.voltar_ao_ponto(MODELO, "pt", &meu.id).is_err());
        assert!(ap.voltar_ao_ponto(MODELO, "pt", "../../config").is_err());
        assert_eq!(exps(&ap), 35, "um ponto que não abre não mexe em nada");
    }

    #[test]
    fn sugestoes_com_amostra_e_recusa() {
        let pasta = PastaTemp::nova("sugestoes");
        let ap = Aprendizado::com_semente(pasta.raiz(), 31);
        let op = nomes(&["a", "b", "c"]);
        let por = |ap: &Aprendizado, n: usize, escolhida: &str, g: f32, explorou: bool| {
            let arc = ap.tarefa_arc(MODELO, "sg");
            let mut t = trava(&arc);
            t.garantir_carregada().unwrap();
            t.d_entrada = Some(D);
            for _ in 0..n {
                let i = t.exps.len();
                let v = projetar(&ap.projecao(D), &situacao(3, i as u64));
                t.vetores.extend(v);
                t.exps.push(Decisao {
                    decisao_id: format!("e{i}"),
                    instante_ms: T0 + i as i64,
                    situacao: "s".into(),
                    opcoes: op.clone(),
                    p_llm: vec![0.4, 0.3, 0.3],
                    p_final: vec![0.4, 0.3, 0.3],
                    escolhida: escolhida.into(),
                    explorou,
                    recompensa: g,
                    partes: Vec::new(),
                    nota: String::new(),
                    experiencias: 0,
                    ms_calculo: 0,
                    porque: None,
                    mudanca: None,
                    ajustes: Vec::new(),
                });
            }
            t.recalcular_soma();
        };
        let ids = |ap: &Aprendizado| ap.sugestoes(MODELO, "sg").unwrap().into_iter().map(|s| s.id).collect::<Vec<_>>();
        por(&ap, 19, "a", -4.0, false);
        assert!(ids(&ap).is_empty(), "abaixo da amostra mínima");
        por(&ap, 1, "a", -4.0, false);
        assert_eq!(ids(&ap), ["retorno_negativo:a"]);
        por(&ap, 40, "b", 4.0, false);
        // `c` foi oferecida 60 vezes e nunca tentada
        assert_eq!(ids(&ap), ["retorno_negativo:a", "pouco_experimentada:c"]);
        let s = &ap.sugestoes(MODELO, "sg").unwrap()[0];
        assert!(s.numeros.iter().any(|(n, v)| *n == "vezes escolhida" && v == "20") && !s.motivo.is_empty());

        // nada se aplica sozinho; recusada não volta com os mesmos dados, nem com poucos novos
        assert!(ap.ajustes(MODELO, "sg").unwrap().vazio());
        ap.recusar_sugestao(MODELO, "sg", "retorno_negativo:a").unwrap();
        assert_eq!(ids(&ap), ["pouco_experimentada:c"]);
        por(&ap, 19, "a", -4.0, false);
        assert!(!ids(&ap).contains(&"retorno_negativo:a".to_string()));
        por(&ap, 1, "a", -4.0, false);
        assert!(ids(&ap).contains(&"retorno_negativo:a".to_string()), "com 20 novas, volta");

        // aceitar vira um ajuste (marcado como vindo da sugestão), a sugestão some, e tirar o ajuste desfaz
        let a = ap.aceitar_sugestao(MODELO, "sg", "retorno_negativo:a").unwrap();
        assert_eq!((a.opcoes["a"].valor, a.opcoes["a"].origem.as_str()), (-2.0, "sugestao"));
        assert!(!ids(&ap).contains(&"retorno_negativo:a".to_string()));
        assert!(ap.aceitar_sugestao(MODELO, "sg", "retorno_negativo:a").is_err());
        assert!(ap.ajustar(MODELO, "sg", "a", None, "manual").unwrap().opcoes.is_empty());

        // exploração alta demais: 40 das últimas 100, rendendo bem menos
        por(&ap, 60, "b", 4.0, false);
        por(&ap, 40, "b", -4.0, true);
        assert!(ids(&ap).contains(&"exploracao_alta".to_string()), "{:?}", ids(&ap));
        assert_eq!(ap.aceitar_sugestao(MODELO, "sg", "exploracao_alta").unwrap().exploracao_max, Some(0.10));
    }
}
