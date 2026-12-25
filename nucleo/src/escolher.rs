//! O nível "Escolher": o modelo lê a situação e devolve a probabilidade de cada opção de uma lista numa leitura só
//! — nada é escrito, nada é sorteado, nada precisa ser interpretado. A camada aprendida (`crate::aprendizado`)
//! corrige o palpite com o que deu certo em situações parecidas. Desenho: `docs/PLANO_ESCOLHER.md`.
//!
//! Como:
//! 1. o prompt põe o que é estável antes (a ficha da sessão + o papel; a lista de ações) e a situação por último,
//!    e já começa a resposta com `{"acao": "` (o formato da geração por esquema). Com a mesma lista de ações, a
//!    memória de contexto (KV) da sessão derivada cobre tudo menos a frase da situação;
//! 2. cada opção vira a sequência de tokens de `nome"` depois desse começo; a parte comum a todas é o prompt, o
//!    resto forma uma ÁRVORE. Na raiz, os logits do fim do prompt; normaliza só entre os filhos (as opções). Onde
//!    duas opções começam igual, avança um token naquele ramo e desempata ali — a probabilidade final de cada opção
//!    é exatamente a que a geração presa ao esquema daria a ela;
//! 3. o "resumo" (a saída da última camada no fim do prompt) vai para a camada aprendida, junto com o palpite;
//! 4. a memória volta ao fim do prompt: as opções nunca ficam na sessão.
//!
//! A sessão DERIVADA (uma por sessão × tarefa, guardada na instância) não tem o histórico da conversa do principal:
//! só a ficha. Assim o Escolher não esbarra numa resposta em andamento do principal, não mexe na memória dele, e o
//! resumo de duas situações iguais sai igual — é dele que o aprendizado depende.

use crate::aprendizado::{Aprendizado, Decidir};
use crate::contexto::Contexto;
use crate::saida::Falha;
use crate::sessao::{Mensagem, Sessao, montar_prompt};
use motor::comum::Estado;
use protocolo::externo as ex;
use rayon::prelude::*;
use std::time::Instant;
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use tonic::Status;

/// O começo da resposta: o mesmo formato que a geração por esquema JSON produz.
pub const PREFIXO_RESPOSTA: &str = "{\"acao\": \"";
const MAX_OPCOES: usize = 64;
const MAX_NOME: usize = 64;
const MAX_TAREFA: usize = 200;
const MAX_SITUACAO: usize = 4000;

/// Para quem vai a resposta.
pub enum Resposta {
    /// o canal gRPC de um cliente (`DoMotor.escolha` ou `DoMotor.erro`)
    Canal(UnboundedSender<Result<ex::DoMotor, Status>>),
    /// quem chamou espera aqui (o painel)
    Direta(oneshot::Sender<Result<ex::Escolha, Falha>>),
}

/// Um Escolher na fila urgente de uma instância.
pub struct PedidoEscolha {
    pub req: ex::Escolher,
    /// a ficha (system) da sessão indicada, copiada na entrada ("" sem sessão)
    pub sistema: String,
    pub chegada: Instant,
    pub resposta: Resposta,
}

impl PedidoEscolha {
    /// A sessão derivada que este pedido usa: uma por (sessão, tarefa).
    pub fn chave_derivada(&self) -> String {
        format!("{}\u{1}{}", self.req.sessao_id, self.req.tarefa)
    }

    pub fn responder(self, r: Result<ex::Escolha, Falha>) {
        match self.resposta {
            Resposta::Canal(tx) => {
                let conteudo = match r {
                    Ok(e) => ex::do_motor::Conteudo::Escolha(e),
                    Err(f) => ex::do_motor::Conteudo::Erro(f.para_erro(&self.req.pedido_id, &self.req.sessao_id)),
                };
                let _ = tx.send(Ok(ex::DoMotor { conteudo: Some(conteudo) }));
            }
            Resposta::Direta(tx) => {
                let _ = tx.send(r);
            }
        }
    }

    /// O prazo venceu na fila: responde `atrasada` sem calcular.
    pub fn venceu(&self) -> bool {
        self.req.prazo_ms > 0 && self.chegada.elapsed().as_millis() > u128::from(self.req.prazo_ms)
    }

    pub fn atrasada(self, modelo: &str) -> ex::Escolha {
        let ms_fila = ms_u32(self.chegada.elapsed().as_secs_f64() * 1000.0);
        let e = ex::Escolha { pedido_id: self.req.pedido_id.clone(), atrasada: true, ms_fila, modelo: modelo.into(), ..Default::default() };
        self.responder(Ok(e.clone()));
        e
    }
}

fn ms_u32(ms: f64) -> u32 {
    ms.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

fn invalido(m: impl Into<String>) -> Falha {
    Falha::nova(ex::CodigoErro::PedidoInvalido, m)
}

/// Confere o pedido antes de enfileirar (o erro volta na hora, com a explicação).
pub fn conferir(r: &ex::Escolher) -> Result<(), Falha> {
    let tarefa = r.tarefa.trim();
    if tarefa.is_empty() {
        return Err(invalido("Escolher sem tarefa: diga o nome da tarefa (ex.: \"minecraft/parceiro/combate\") — o aprendizado é por tarefa"));
    }
    if tarefa.chars().count() > MAX_TAREFA {
        return Err(invalido(format!("o nome da tarefa passa de {MAX_TAREFA} caracteres")));
    }
    if r.situacao.trim().is_empty() {
        return Err(invalido("Escolher sem situação: mande a frase da situação"));
    }
    if r.situacao.chars().count() > MAX_SITUACAO {
        return Err(invalido(format!("a situação passa de {MAX_SITUACAO} caracteres")));
    }
    if !r.imagens.is_empty() {
        return Err(invalido("imagens no Escolher ainda não: mande a situação em texto"));
    }
    if r.opcoes.len() < 2 {
        return Err(invalido("Escolher precisa de pelo menos 2 opções"));
    }
    if r.opcoes.len() > MAX_OPCOES {
        return Err(invalido(format!("Escolher aceita até {MAX_OPCOES} opções")));
    }
    let mut vistos = std::collections::HashSet::new();
    for o in &r.opcoes {
        let n = o.nome.trim();
        if n.is_empty() {
            return Err(invalido("uma das opções está sem nome"));
        }
        if n != o.nome {
            return Err(invalido(format!("o nome da opção {:?} tem espaço no começo ou no fim", o.nome)));
        }
        if n.chars().count() > MAX_NOME {
            return Err(invalido(format!("o nome da opção {n:?} passa de {MAX_NOME} caracteres")));
        }
        if n.contains(['"', '\\', '\n', '\r']) {
            return Err(invalido(format!("o nome da opção {n:?} não pode ter aspas, barra invertida nem quebra de linha")));
        }
        if o.descricao.contains(['\n', '\r']) {
            return Err(invalido(format!("a descrição da opção {n:?} não pode ter quebra de linha")));
        }
        if !vistos.insert(n) {
            return Err(invalido(format!("a opção {n:?} aparece duas vezes")));
        }
    }
    if ex::Exploracao::try_from(r.exploracao).is_err() {
        return Err(invalido(format!("exploração desconhecida: {}", r.exploracao)));
    }
    Ok(())
}

/// O system da sessão derivada: a ficha da sessão + o papel.
fn sistema_de(p: &PedidoEscolha) -> String {
    [p.sistema.trim(), p.req.papel.trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// A mensagem do usuário: a lista de ações (estável) antes, a situação por último.
pub fn mensagem_usuario(r: &ex::Escolher) -> String {
    let mut s = String::from("Ações possíveis agora:\n");
    for o in &r.opcoes {
        let d = o.descricao.trim();
        if d.is_empty() {
            s.push_str(&format!("- {}\n", o.nome));
        } else {
            s.push_str(&format!("- {}: {d}\n", o.nome));
        }
    }
    s.push_str("\nEscolha a melhor ação para a situação abaixo. Responda só com JSON: {\"acao\": \"<nome da ação>\"}.\n\nSituação: ");
    s.push_str(r.situacao.trim());
    s
}

/// O texto do prompt até o começo da resposta (`{"acao": "`), renderizado pelo template do modelo, sem raciocínio.
pub fn texto_do_prompt(ctx: &Contexto, sistema: &str, r: &ex::Escolher) -> anyhow::Result<String> {
    let msgs = vec![Mensagem::texto("user", mensagem_usuario(r))];
    let p = montar_prompt(ctx, sistema, &msgs, &[], false, true)?;
    Ok(format!("{}{PREFIXO_RESPOSTA}", p.texto))
}

/// Um nó da árvore das opções: os próximos tokens possíveis e, numa folha, a opção que termina ali.
#[derive(Default)]
struct No {
    filhos: Vec<(u32, No)>,
    opcao: Option<usize>,
}

impl No {
    fn inserir(&mut self, seq: &[u32], opcao: usize) {
        match seq.split_first() {
            None => self.opcao = Some(opcao),
            Some((t, resto)) => {
                let i = match self.filhos.iter().position(|(x, _)| x == t) {
                    Some(i) => i,
                    None => {
                        self.filhos.push((*t, No::default()));
                        self.filhos.len() - 1
                    }
                };
                self.filhos[i].1.inserir(resto, opcao);
            }
        }
    }
}

/// Os tokens de cada opção no contexto do prompt e o tamanho da parte comum a todas (a raiz da árvore).
pub struct Sequencias {
    pub completas: Vec<Vec<u32>>,
    pub raiz: usize,
}

/// Tokeniza `prompt + nome"` para cada opção (em paralelo: o tokenizador é o mesmo para todas) e acha a parte comum.
/// Tokenizar o texto inteiro, e não só o pedaço da opção, garante que as junções na fronteira (`": "` + o começo
/// do nome) saiam como o modelo as veria.
pub fn sequencias(ctx: &Contexto, prompt: &str, opcoes: &[ex::OpcaoEscolha]) -> anyhow::Result<Sequencias> {
    let completas: Vec<Vec<u32>> = opcoes.par_iter().map(|o| ctx.tokenizar(&format!("{prompt}{}\"", o.nome))).collect::<anyhow::Result<_>>()?;
    let mut raiz = completas[0].len();
    for c in &completas[1..] {
        raiz = raiz.min(completas[0].iter().zip(c).take_while(|(a, b)| a == b).count());
    }
    // a raiz precisa deixar ao menos um token próprio para cada opção (o fim de cada uma é diferente)
    if completas.iter().any(|c| c.len() <= raiz) {
        anyhow::bail!("duas opções viraram os mesmos tokens");
    }
    if raiz == 0 {
        anyhow::bail!("prompt vazio");
    }
    Ok(Sequencias { completas, raiz })
}

/// Probabilidade de cada opção a partir dos `logits` da raiz (o estado está no fim do prompt). Desempates mais fundos
/// avançam o estado e voltam depois (cortando o KV; num modelo recorrente, restaurando uma cópia).
fn pontuar(ctx: &Contexto, no: &No, logits: &[f32], estado: &mut Estado, acumulada: f64, probs: &mut [f64]) -> Result<(), Falha> {
    let maior = no.filhos.iter().map(|(t, _)| logits[*t as usize]).fold(f32::NEG_INFINITY, f32::max);
    let soma: f64 = no.filhos.iter().map(|(t, _)| f64::from(logits[*t as usize] - maior).exp()).sum();
    for (t, filho) in &no.filhos {
        let p = acumulada * f64::from(logits[*t as usize] - maior).exp() / soma;
        // desce sem contar enquanto só há um caminho (a chance de "seguir o único caminho" é 1)
        let mut cadeia = vec![*t];
        let mut n = filho;
        while n.opcao.is_none() && n.filhos.len() == 1 {
            cadeia.push(n.filhos[0].0);
            n = &n.filhos[0].1;
        }
        if let Some(i) = n.opcao {
            probs[i] += p;
            continue;
        }
        // duas ou mais opções continuam daqui: precisa dos logits depois da cadeia
        let pos = estado.posicao;
        let copia = if estado.truncavel() { None } else { estado.clonar() };
        if !estado.truncavel() && copia.is_none() {
            return Err(invalido("este modelo não consegue desempatar opções que começam igual: use nomes que comecem diferente"));
        }
        let l = ctx.modelo.forward(ctx.calc.as_ref(), &cadeia, estado, None);
        pontuar(ctx, n, &l, estado, p, probs)?;
        if !estado.truncar(pos) {
            *estado = copia.expect("cópia do estado recorrente");
        }
    }
    Ok(())
}

/// Calcula as probabilidades do modelo (a leitura) na sessão derivada `s`: devolve (palpite por opção, resumo).
pub fn ler(ctx: &Contexto, s: &mut Sessao, sistema: &str, r: &ex::Escolher) -> Result<(Vec<f32>, Vec<f32>), Falha> {
    let texto = texto_do_prompt(ctx, sistema, r).map_err(|e| invalido(format!("{e:#}")))?;
    let seq = sequencias(ctx, &texto, &r.opcoes).map_err(|e| invalido(format!("{e:#}")))?;
    let maior = seq.completas.iter().map(Vec::len).max().unwrap_or(0);
    if ctx.contexto_max > 0 && maior as u64 > u64::from(ctx.contexto_max) {
        return Err(Falha::nova(ex::CodigoErro::ContextoExcedido, format!("o Escolher tem {maior} tokens e o modelo aceita {}", ctx.contexto_max)));
    }
    let ids = &seq.completas[0][..seq.raiz];
    let chaves: Vec<u64> = ids.iter().map(|&i| u64::from(i)).collect();

    // reaproveita a memória da sessão derivada: o maior prefixo comum já está lido
    let (mut estado, comum) = crate::geracao::alinhar(ctx, s, &chaves);
    // modelo recorrente (não corta o KV): uma cópia no fim da parte estável, para o próximo Escolher recomeçar dela
    let ponto = if estado.truncavel() { None } else { fim_estavel(ctx, sistema, r, ids).filter(|&p| p > comum && p < ids.len()) };
    let calc = ctx.calc.as_ref();
    let mut ini = comum;
    if let Some(p) = ponto {
        ctx.modelo.forward(calc, &ids[ini..p], &mut estado, None);
        if let Some(c) = estado.clonar() {
            s.instantaneo = Some((p, c));
        }
        ini = p;
    }
    let (logits, resumo) = ctx.modelo.forward_resumo(calc, &ids[ini..], &mut estado);
    s.chaves.extend_from_slice(&chaves[comum..]);

    // a árvore das opções a partir da raiz
    let mut arvore = No::default();
    for (i, c) in seq.completas.iter().enumerate() {
        arvore.inserir(&c[seq.raiz..], i);
    }
    let mut probs = vec![0.0f64; r.opcoes.len()];
    let r_pontuar = pontuar(ctx, &arvore, &logits, &mut estado, 1.0, &mut probs);
    // volta ao fim do prompt (cada ramo já voltou; isto é a garantia) e devolve a memória à sessão
    if estado.posicao != seq.raiz && !estado.truncar(seq.raiz) {
        s.descartar_kv();
    } else {
        s.estado = Some(estado);
    }
    r_pontuar?;
    let soma: f64 = probs.iter().sum();
    let palpite = probs.iter().map(|p| (p / soma.max(1e-30)) as f32).collect();
    Ok((palpite, resumo))
}

/// Onde termina a parte estável do prompt (tudo antes da frase da situação): o prefixo comum com o mesmo prompt de
/// outra situação, menos um token (a junção na fronteira pode mudar com a palavra seguinte).
fn fim_estavel(ctx: &Contexto, sistema: &str, r: &ex::Escolher, ids: &[u32]) -> Option<usize> {
    let mut outro = r.clone();
    outro.situacao = "—".into();
    let t = texto_do_prompt(ctx, sistema, &outro).ok()?;
    let o = ctx.tokenizar(&t).ok()?;
    let comum = ids.iter().zip(&o).take_while(|(a, b)| a == b).count();
    comum.checked_sub(1).filter(|&p| p > 0)
}

/// O executor atende um Escolher: lê, passa pela camada aprendida e monta a resposta.
pub fn atender(ctx: &Contexto, s: &mut Sessao, p: &PedidoEscolha, apr: &Aprendizado, modelo: &str) -> Result<ex::Escolha, Falha> {
    let inicio = Instant::now();
    let ms_fila = ms_u32(inicio.duration_since(p.chegada).as_secs_f64() * 1000.0);
    let sistema = sistema_de(p);
    if s.system != sistema {
        // a ficha mudou: a memória da sessão derivada não vale mais
        s.system = sistema.clone();
        s.descartar_kv();
    }
    s.ultimo_uso = Instant::now();
    let (palpite, resumo) = ler(ctx, s, &sistema, &p.req)?;
    let nomes: Vec<String> = p.req.opcoes.iter().map(|o| o.nome.clone()).collect();
    let exploracao = ex::Exploracao::try_from(p.req.exploracao).unwrap_or(ex::Exploracao::Auto);
    let ms_leitura = ms_u32(inicio.elapsed().as_secs_f64() * 1000.0);
    let d = apr
        .decidir(Decidir {
            modelo,
            tarefa: p.req.tarefa.trim(),
            resumo: &resumo,
            opcoes: &nomes,
            p_llm: &palpite,
            exploracao,
            situacao: p.req.situacao.trim(),
            ms_calculo: ms_leitura,
        })
        .map_err(invalido)?;
    Ok(ex::Escolha {
        pedido_id: p.req.pedido_id.clone(),
        decisao_id: d.decisao_id,
        escolhida: d.escolhida,
        explorou: d.explorou,
        probabilidades: d.probabilidades,
        probabilidades_llm: d.probabilidades_llm,
        experiencias: d.experiencias,
        ms_fila,
        ms_calculo: ms_u32(inicio.elapsed().as_secs_f64() * 1000.0),
        atrasada: false,
        modelo: modelo.into(),
        ajuste_manual: d.ajuste_manual,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn op(n: &str) -> ex::OpcaoEscolha {
        ex::OpcaoEscolha { nome: n.into(), descricao: String::new() }
    }

    fn pedido(opcoes: Vec<ex::OpcaoEscolha>) -> ex::Escolher {
        ex::Escolher { tarefa: "t".into(), situacao: "um zumbi a 3 blocos".into(), opcoes, ..Default::default() }
    }

    #[test]
    fn confere_o_pedido() {
        assert!(conferir(&pedido(vec![op("atacar"), op("fugir")])).is_ok());
        assert!(conferir(&pedido(vec![op("atacar")])).is_err(), "uma opção só");
        assert!(conferir(&pedido(vec![op("atacar"), op("atacar")])).is_err(), "repetida");
        assert!(conferir(&pedido(vec![op("atacar"), op("fu\"gir")])).is_err(), "aspas");
        assert!(conferir(&pedido(vec![op("atacar"), op(" fugir")])).is_err(), "espaço");
        let mut sem_tarefa = pedido(vec![op("a"), op("b")]);
        sem_tarefa.tarefa = " ".into();
        assert!(conferir(&sem_tarefa).is_err());
        let mut sem_situacao = pedido(vec![op("a"), op("b")]);
        sem_situacao.situacao.clear();
        assert!(conferir(&sem_situacao).is_err());
        let mut exp = pedido(vec![op("a"), op("b")]);
        exp.exploracao = 7;
        assert!(conferir(&exp).is_err());
    }

    #[test]
    fn situacao_por_ultimo() {
        let mut r = pedido(vec![op("atacar"), ex::OpcaoEscolha { nome: "fugir".into(), descricao: "corre para longe".into() }]);
        r.situacao = "  creeper chiando  ".into();
        let m = mensagem_usuario(&r);
        assert!(m.starts_with("Ações possíveis agora:\n- atacar\n- fugir: corre para longe\n"));
        assert!(m.ends_with("Situação: creeper chiando"));
    }

    #[test]
    fn arvore_desempata_onde_precisa() {
        let mut a = No::default();
        a.inserir(&[1, 2, 9], 0);
        a.inserir(&[1, 3, 9], 1);
        a.inserir(&[4, 9], 2);
        assert_eq!(a.filhos.len(), 2);
        assert_eq!(a.filhos[0].1.filhos.len(), 2, "1 → (2 | 3): ponto de desempate");
        assert_eq!(a.filhos[1].1.filhos[0].1.opcao, Some(2));
    }
}
