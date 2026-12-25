//! Conversas de clientes que reenviam tudo a cada pedido (a API compatível com a OpenAI: VS Code, Continue, Cline…).
//!
//! 1. **KV vivo**: o pedido traz a conversa inteira; as marcas das mensagens acham a sessão que já a leu, e só o que é
//!    novo passa pelo modelo.
//! 2. **O que o cliente não vê volta para o lugar**: as rodadas das ferramentas internas (busca na web) e o raciocínio
//!    ficam na sessão e são recolocados no histórico que ele reenvia.
//! 3. **Compactação**: aos 90% da janela, o modelo escreve nos 10% que sobram a memória da conversa (objetivo, decisões,
//!    arquivos, onde parou), que é gravada em `dados\memorias`. O começo da conversa dá lugar a ela, e as mensagens
//!    recentes ficam como estão. O cliente segue mandando tudo: o corte é reconhecido e aplicado de novo.
//! 4. **Placa enchendo**: a janela é medida de novo a cada passo. O cache dobra de tamanho quando enche; se o próximo
//!    dobro não deixar a folga livre (2 GB), a janela encolhe para o que já cabe, e a compactação acontece ali.

use crate::contexto::Contexto;
use crate::geracao::{Depuracao, PedidoGeracao};
use crate::registro::Registro;
use crate::saida::{Falha, Saida};
use crate::sessao::{Mensagem, ParteSessao, Sessao, montar_prompt};
use protocolo::externo as ex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// Quantas conversas ficam com sessão aberta (cada uma segura o seu KV).
pub const MAX_CONVERSAS: usize = 3;
/// A janela de um modelo que não diz a sua.
pub const JANELA_SEM_INFORMACAO: u32 = 32_768;
/// Menos que isso não serve para programar: o modelo tenta mesmo assim (e passa para a RAM se faltar placa).
pub const JANELA_MINIMA: u32 = 8192;
/// O menos que se anuncia aos programas (se o modelo tiver): as ferramentas do VS Code sozinhas passam de 10 mil tokens. Com
/// a placa cheia naquele momento, a compactação a cada passo cuida do resto.
pub const JANELA_ANUNCIADA: u32 = 32_768;
/// Arquivos de memória guardados.
const MAX_MEMORIAS: usize = 50;

const PEDIDO_DE_MEMORIA: &str = "[Aviso do sistema, não é um pedido do usuário] O contexto está quase cheio. A conversa acima será apagada e só a sua próxima resposta ficará. \
Escreva agora a MEMÓRIA dela, para continuar o trabalho exatamente de onde parou. NÃO chame ferramentas e NÃO continue a tarefa. Junte o que uma memória anterior já trazia e ainda vale. \
Use o idioma do usuário e estas seções:\n\
## Objetivo\nO que o usuário pediu, com as exigências e preferências nas palavras dele.\n\
## Decisões e fatos\nO que foi decidido e descoberto, e por quê.\n\
## Arquivos\nCada caminho completo lido, criado ou mudado, com o que importa dele (funções, linhas, o que mudou).\n\
## Feito\nO que já está pronto e conferido, e os erros já resolvidos.\n\
## Onde parou\nO que estava sendo feito neste momento, com nomes, valores e comandos exatos.\n\
## Plano para continuar\nLista de etapas atualizada: [x] para as prontas, [ ] para as que faltam. Em cada uma que falta: o que fazer, em qual arquivo e como conferir. Comece as que faltam pela próxima ação.";

/// O que um pedido destes leva a mais para o executor.
pub struct NovaConversa {
    pub system: String,
    pub ferramentas: Vec<ex::Ferramenta>,
    pub janela: u32,
    /// uma por mensagem do pedido ([`marca`])
    pub marcas: Vec<u64>,
    /// o próprio cliente está compactando: a resposta é a memória, e também vai para o arquivo
    pub resumo: bool,
}

/// O começo da conversa que já virou memória.
#[derive(Clone)]
struct Corte {
    /// a primeira mensagem que ficou, e a que vinha antes dela (se mudou, o cliente compactou por conta própria)
    ancora: u64,
    anterior: u64,
    memoria: String,
}

/// O que a sessão lembra além das mensagens.
#[derive(Default)]
pub struct Conversa {
    janela: u32,
    /// a marca de cada mensagem da sessão; 0 = o cliente não conhece (rodada interna, memória)
    marcas: Vec<u64>,
    /// mensagem que o cliente manda → as que ficam no lugar dela
    trocas: HashMap<u64, Vec<Mensagem>>,
    corte: Option<Corte>,
}

/// A identidade de uma mensagem no histórico que o cliente reenvia. Sem os espaços: os clientes os mudam.
pub fn marca(m: &Mensagem) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.papel.hash(&mut h);
    if m.papel == "tool" && !m.chamada_id.is_empty() {
        m.chamada_id.hash(&mut h);
    } else if !m.chamadas.is_empty() {
        m.chamadas.iter().for_each(|c| c.chamada_id.hash(&mut h));
    } else {
        for p in &m.partes {
            match p {
                ParteSessao::Texto(t) => t.chars().filter(|c| !c.is_whitespace()).for_each(|c| c.hash(&mut h)),
                ParteSessao::Imagem(i) | ParteSessao::Quadro { midia: i, .. } => i.hash.hash(&mut h),
            }
        }
    }
    h.finish().max(1)
}

fn com_memoria(memoria: &str, mensagens: &mut Vec<Mensagem>, marcas: &mut Vec<u64>) {
    let texto = format!(
        "<memoria_da_conversa>\nO começo desta conversa foi compactado. Isto é o que você anotou dele; continue de onde parou, sem recomeçar nem repetir o que já foi feito.\n\n{memoria}\n</memoria_da_conversa>"
    );
    match mensagens.first_mut() {
        // dois turnos seguidos do usuário quebram alguns templates
        Some(m) if m.papel == "user" => m.partes.insert(0, ParteSessao::Texto(format!("{texto}\n\n"))),
        _ => {
            mensagens.insert(0, Mensagem::texto("user", texto));
            marcas.insert(0, 0);
        }
    }
}

/// A sessão recebe a conversa como o cliente a mandou, com o corte e as trocas já aplicados.
pub fn recomecar(s: &mut Sessao, nova: &NovaConversa, mensagens: Vec<Mensagem>) {
    let mut c = s.conversa.take().unwrap_or_default();
    s.system = nova.system.clone();
    s.ferramentas = nova.ferramentas.clone();
    c.janela = nova.janela;
    let inicio = c
        .corte
        .as_ref()
        .and_then(|k| (1..nova.marcas.len()).rev().find(|&i| nova.marcas[i] == k.ancora && nova.marcas[i - 1] == k.anterior));
    if inicio.is_none() {
        c.corte = None;
    }
    let atuais: HashSet<u64> = nova.marcas.iter().copied().collect();
    c.trocas.retain(|k, _| atuais.contains(k));
    s.mensagens.clear();
    c.marcas.clear();
    for (m, &k) in mensagens.into_iter().zip(&nova.marcas).skip(inicio.unwrap_or(0)) {
        match c.trocas.get(&k) {
            Some(g) => {
                s.mensagens.extend(g.iter().cloned());
                c.marcas.push(k);
                c.marcas.extend(std::iter::repeat_n(0, g.len() - 1));
            }
            None => {
                s.mensagens.push(m);
                c.marcas.push(k);
            }
        }
    }
    if let Some(k) = &c.corte {
        com_memoria(&k.memoria, &mut s.mensagens, &mut c.marcas);
    }
    s.conversa = Some(c);
}

/// A resposta saiu: se houve rodadas internas ou raciocínio, eles voltam quando o cliente reenviar esta resposta.
pub fn guardar_resposta(s: &mut Sessao, fim: &ex::Fim) {
    let Some(c) = s.conversa.as_mut() else { return };
    let grupo = &s.mensagens[c.marcas.len().min(s.mensagens.len())..];
    if grupo.is_empty() {
        return;
    }
    let mut vista = Mensagem::texto("assistant", fim.texto.clone());
    vista.chamadas = fim.chamadas.clone();
    let k = marca(&vista);
    if grupo.len() > 1 || !grupo[0].pensamento.is_empty() {
        c.trocas.insert(k, grupo.to_vec());
    }
    c.marcas.push(k);
    c.marcas.resize(s.mensagens.len(), 0);
}

/// A janela da conversa e quanto ainda cabe de resposta depois de `n` tokens de prompt.
pub fn cabe_de_resposta(s: &Sessao, contexto_max: u32, n: usize) -> Option<u32> {
    let c = s.conversa.as_ref()?;
    let janela = if contexto_max > 0 { c.janela.min(contexto_max) } else { c.janela };
    Some(janela.saturating_sub(n as u32))
}

fn letras(m: &Mensagem) -> usize {
    // uma imagem pesa como o seu orçamento de tokens
    let partes: usize = m
        .partes
        .iter()
        .map(|p| match p {
            ParteSessao::Texto(t) => t.len(),
            ParteSessao::Imagem(i) | ParteSessao::Quadro { midia: i, .. } => i.orcamento_tokens as usize * 3,
        })
        .sum();
    partes + m.pensamento.len() + m.chamadas.iter().map(|c| c.nome.len() + c.argumentos_json.len() + 40).sum::<usize>() + 20
}

/// Onde a conversa pode ser partida: numa mensagem do cliente que não seja resultado de ferramenta, e nunca antes da
/// primeira dele.
fn pode_cortar(mensagens: &[Mensagem], marcas: &[u64], i: usize) -> bool {
    marcas.get(i).is_some_and(|&k| k != 0) && mensagens[i].papel != "tool" && marcas[..i].iter().any(|&k| k != 0)
}

/// Quantas mensagens do começo entram na memória e quantas saem da conversa. `por_letra`: tokens por byte de texto;
/// `cabe`: tokens que a leitura para a memória pode ter; `recentes`: tokens do fim que ficam como estão.
fn planejar(mensagens: &[Mensagem], marcas: &[u64], por_letra: f64, fixo: f64, cabe: f64, recentes: f64) -> Option<(usize, usize)> {
    let pesos: Vec<f64> = mensagens.iter().map(|m| letras(m) as f64 * por_letra).collect();
    let total: f64 = pesos.iter().sum();
    let cortes: Vec<usize> = (1..mensagens.len()).filter(|&i| pode_cortar(mensagens, marcas, i)).collect();
    let ultimo = *cortes.last()?;
    let ate = |i: usize| pesos[..i].iter().sum::<f64>();
    let corte = cortes.iter().copied().find(|&i| total - ate(i) <= recentes).unwrap_or(ultimo);
    if fixo + total <= cabe {
        return Some((mensagens.len(), corte));
    }
    // a conversa inteira não cabe numa leitura (chegou pronta, ou deu um salto): a memória vai por pedaços
    let lidas = cortes.iter().copied().rev().find(|&i| fixo + ate(i) <= cabe).unwrap_or(cortes[0]);
    Some((lidas, corte.min(lidas)))
}

fn aparar(t: &str, max: usize) -> String {
    let (mut a, mut b) = (max * 6 / 10, t.len() - max * 4 / 10);
    while !t.is_char_boundary(a) {
        a -= 1;
    }
    while !t.is_char_boundary(b) {
        b += 1;
    }
    format!(
        "{}\n\n[… {} caracteres do meio ficaram de fora: não cabem no contexto do modelo. Leia só o trecho de que precisar …]\n\n{}",
        &t[..a],
        b - a,
        &t[b..]
    )
}

/// Um texto sozinho que não cabe (um arquivo enorme) fica com o começo e o fim. Devolve se aparou algum.
fn aparar_gigantes(s: &mut Sessao, max: usize) -> bool {
    let Some(c) = s.conversa.as_mut() else { return false };
    let mut mexeu = false;
    for (i, m) in s.mensagens.iter_mut().enumerate() {
        let mut aqui = false;
        for p in &mut m.partes {
            if let ParteSessao::Texto(t) = p
                && t.len() > max
            {
                *t = aparar(t, max / 2);
                aqui = true;
            }
        }
        // o cliente vai mandar o texto inteiro de novo
        if aqui && let Some(&k) = c.marcas.get(i).filter(|&&k| k != 0) {
            c.trocas.insert(k, vec![m.clone()]);
        }
        mexeu |= aqui;
    }
    mexeu
}

/// Sem a memória escrita pelo modelo, fica o que o usuário pediu e o fim do que foi feito.
fn memoria_de_emergencia(mensagens: &[Mensagem]) -> String {
    let fim = |t: &str, n: usize| t.chars().skip(t.chars().count().saturating_sub(n)).collect::<String>();
    let pedidos: Vec<String> = mensagens.iter().filter(|m| m.papel == "user").map(|m| fim(&m.texto_plano(), 1500)).collect();
    let feitos: Vec<String> =
        mensagens.iter().filter(|m| m.papel == "assistant").map(|m| m.texto_plano()).filter(|t| !t.trim().is_empty()).collect();
    let ultimos = |v: &[String], n: usize| v[v.len().saturating_sub(n)..].join("\n---\n");
    format!("## Objetivo\n{}\n\n## Onde parou\n{}", ultimos(&pedidos, 3), fim(&ultimos(&feitos, 4), 3000))
}

/// Grava a memória da conversa (um arquivo por conversa: a nova já traz o que valia da anterior).
pub fn gravar_memoria(pasta: &Path, sessao: &str, modelo: &str, memoria: &str) -> std::io::Result<std::path::PathBuf> {
    std::fs::create_dir_all(pasta)?;
    let nome: String = sessao.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let arquivo = pasta.join(format!("{nome}.md"));
    std::fs::write(&arquivo, format!("# Memória da conversa {sessao}\n\nModelo: {modelo}\n\n{memoria}\n"))?;
    let mut todas: Vec<_> = std::fs::read_dir(pasta)?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    todas.sort();
    for (_, velha) in todas.iter().take(todas.len().saturating_sub(MAX_MEMORIAS)) {
        let _ = std::fs::remove_file(velha);
    }
    Ok(arquivo)
}

/// Passou de 90% da janela? Escreve a memória e compacta, quantas vezes for preciso para caber.
pub fn compactar(
    ctx: &Contexto,
    s: &mut Sessao,
    p: &PedidoGeracao,
    reg: &Registro,
    pasta: &Path,
    entre_tokens: &dyn Fn(&Contexto),
    liberar: &dyn Fn(),
) -> Result<(), Falha> {
    let Some(cheia) = cabe_de_resposta(s, ctx.contexto_max, 0) else { return Ok(()) };
    let mut janela = janela_da_placa(ctx, s, cheia);
    let mut limite = janela as usize / 10 * 9;
    let pensar = p.parametros.pensar.unwrap_or(false);
    let das_ferramentas: usize = s.oferecidas().iter().map(|f| f.descricao.len() + f.parametros_json.len()).sum();
    let letras_de = |s: &Sessao| s.mensagens.iter().map(letras).sum::<usize>();
    // um token tem ao menos um byte: abaixo disso não passa do limite, e a conta exata não é paga
    if letras_de(s) + s.system.len() + das_ferramentas < limite {
        return Ok(());
    }
    let contar = |s: &Sessao| {
        montar_prompt(ctx, &s.system_efetivo(), &s.mensagens, &s.oferecidas(), pensar, true)
            .map(|x| x.ids.len())
            .map_err(|e| Falha::nova(ex::CodigoErro::PedidoInvalido, format!("{e:#}")))
    };
    let fixos = |s: &mut Sessao| {
        let guardadas = std::mem::replace(&mut s.mensagens, vec![Mensagem::texto("user", "x")]);
        let r = contar(s);
        s.mensagens = guardadas;
        r
    };
    let mut n = contar(s)?;
    if n > limite && janela < cheia {
        // antes de compactar por falta de placa, saem as conversas paradas
        liberar();
        // com pouco mais que as instruções e as ferramentas, a conversa compactaria a cada passo
        let minima = (2 * JANELA_MINIMA).max(fixos(s)? as u32 / 2 * 5);
        janela = janela_da_placa(ctx, s, cheia).max(minima).min(cheia);
        limite = janela as usize / 10 * 9;
    }
    let aperto = janela < cheia;
    if let Some(c) = s.conversa.as_mut() {
        c.janela = janela;
    }
    if n <= limite {
        return Ok(());
    }
    // o que já está na placa pode ser relido inteiro para a memória, mesmo com a janela menor
    let na_placa = if s.estado.is_some() { (s.chaves.len() as u32).next_power_of_two().min(cheia) } else { 0 };
    let max_memoria = (janela / 100 * 8).min(6000);
    // um texto sozinho não passa de 40% da janela (bytes por token medidos nesta conversa: números rendem bem menos)
    let por_token = (letras_de(s) as f64 / n.max(1) as f64).max(1.0);
    if aparar_gigantes(s, (f64::from(janela) * 0.4 * por_token) as usize) {
        n = contar(s)?;
    }
    for _ in 0..12 {
        if n <= limite {
            break;
        }
        let total = letras_de(s);
        let fixo = fixos(s)?;
        let por_letra = n.saturating_sub(fixo) as f64 / total.max(1) as f64;
        let c = s.conversa.as_ref().expect("é uma conversa");
        let cabe = f64::from(janela.max(na_placa).saturating_sub(max_memoria + 700));
        let Some((lidas, corte)) = planejar(&s.mensagens, &c.marcas, por_letra, fixo as f64, cabe, f64::from(janela / 5)) else { break };
        p.saida.delta(ex::Delta {
            pedido_id: p.id.clone(),
            sessao_id: s.id.clone(),
            texto: format!(
                "[motor] {}: atualizando o plano e a memória da conversa, e compactando…\n",
                if aperto { "A placa está quase sem memória" } else { "Contexto em 90%" }
            ),
            pensamento: true,
            indice: 0,
        });
        let t0 = Instant::now();
        let memoria = escrever_memoria(ctx, s, p, reg, lidas, max_memoria, entre_tokens, liberar)?;
        let arquivo = gravar_memoria(pasta, &s.id, &ctx.nome, &memoria);
        let c = s.conversa.as_mut().expect("é uma conversa");
        let anterior = c.marcas[..corte].iter().rev().copied().find(|&k| k != 0).unwrap_or(0);
        c.corte = Some(Corte { ancora: c.marcas[corte], anterior, memoria: memoria.clone() });
        s.mensagens.drain(..corte);
        c.marcas.drain(..corte);
        com_memoria(&memoria, &mut s.mensagens, &mut c.marcas);
        let antes = std::mem::replace(&mut n, contar(s)?);
        reg.publicar(json!({
            "tipo": "sessao", "acao": "compactada", "sessao": s.id, "pedido_id": p.id, "modelo": ctx.nome, "janela": janela, "motivo": if aperto { "placa" } else { "contexto" },
            "tokens_antes": antes, "tokens_depois": n, "mensagens_fora": corte, "ms": t0.elapsed().as_secs_f64() * 1000.0,
            "arquivo": arquivo.as_ref().map(|a| a.display().to_string()).unwrap_or_default(),
            "erro": arquivo.err().map(|e| format!("a memória não foi gravada: {e}")).unwrap_or_default(),
        }));
        if n >= antes {
            break;
        }
    }
    if aperto {
        // o cache não encolhe sozinho: solto, a conversa compactada recomeça num do tamanho dela
        s.descartar_kv();
        if n > limite
            && let Some(c) = s.conversa.as_mut()
        {
            c.janela = cheia;
        }
    }
    Ok(())
}

/// A maior janela até `max` cujo cache cabe em `bytes`. O cache cresce dobrando: conta o tamanho que ele teria.
pub fn janela_que_cabe(max: u32, bytes: u64, do_cache: impl Fn(u32) -> Option<u64>) -> u32 {
    let mut p = max.next_power_of_two();
    while p > JANELA_MINIMA && do_cache(p).is_some_and(|b| b > bytes) {
        p /= 2;
    }
    p.min(max)
}

/// A janela com a memória que a placa tem agora, deixando a folga livre. Fora da placa, a janela é a do modelo.
fn janela_da_placa(ctx: &Contexto, s: &Sessao, cheia: u32) -> u32 {
    let Some(placa) = crate::nivel::placas().into_iter().find(|p| ctx.dispositivo == format!("gpu:{}", p.indice)) else { return cheia };
    let meu = s.estado.as_ref().map_or(0, |e| e.bytes() as u64);
    let formato = ctx.modelo.novo_estado().formato_cache();
    janela_que_cabe(cheia, (meu + placa.vram_livre).saturating_sub(crate::nivel::folga_conversa()), |n| {
        motor::bytes_do_cache(&ctx.pasta, formato, u64::from(n)).ok()
    })
}

/// O modelo escreve a memória das primeiras `lidas` mensagens. O KV delas já está pronto: só a pergunta é nova.
#[allow(clippy::too_many_arguments)]
fn escrever_memoria(
    ctx: &Contexto,
    s: &mut Sessao,
    p: &PedidoGeracao,
    reg: &Registro,
    lidas: usize,
    max_tokens: u32,
    entre_tokens: &dyn Fn(&Contexto),
    liberar: &dyn Fn(),
) -> Result<String, Falha> {
    let do_zero = s.estado.is_none();
    let guardadas = s.mensagens.clone();
    s.mensagens.truncate(lidas);
    match s.mensagens.last_mut() {
        Some(m) if m.papel == "user" => m.partes.push(ParteSessao::Texto(format!("\n\n{PEDIDO_DE_MEMORIA}"))),
        _ => s.mensagens.push(Mensagem::texto("user", PEDIDO_DE_MEMORIA)),
    }
    // a memória não sai para o cliente
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let interno = PedidoGeracao {
        id: format!("{}-memoria", p.id),
        origem: p.origem.clone(),
        // o mesmo `pensar` do pedido: ele muda o começo do prompt, e o KV se perderia
        parametros: ex::Parametros {
            max_tokens: Some(max_tokens),
            temperatura: Some(0.0),
            pensar: p.parametros.pensar,
            ..Default::default()
        },
        depuracao: Depuracao::default(),
        saida: Saida::Gerar(tx),
        cancelado: p.cancelado.clone(),
        chegada: Instant::now(),
        efemero: true,
        ferramentas_internas: None,
        conversa: None,
    };
    let conferir = |c: &Contexto| {
        if p.saida.fechada() {
            p.cancelado.store(true, Ordering::Relaxed);
        }
        entre_tokens(c);
    };
    let r = crate::geracao::com_placa_cheia(|| {
        crate::geracao::gerar(ctx, s, &interno, reg, crate::config::NivelDetalhe::Nenhum, &conferir, liberar)
    });
    s.mensagens = guardadas;
    let r = match r {
        Ok(r) => r,
        // nem do zero coube: segue com o que dá para juntar sem o modelo
        Err(_) if do_zero => return Ok(memoria_de_emergencia(&s.mensagens[..lidas])),
        // quem chamou solta a memória da placa e tenta de novo, com a conversa inteira no lugar
        Err(_) => panic!("out of memory ao escrever a memória da conversa"),
    };
    match r {
        Ok(r) if r.fim.motivo == "cancelado" => Err(Falha::nova(ex::CodigoErro::Cancelado, "pedido cancelado")),
        Err(f) if f.codigo == ex::CodigoErro::Cancelado => Err(f),
        Ok(r) if r.fim.texto.trim().len() >= 40 => Ok(r.fim.texto),
        _ => Ok(memoria_de_emergencia(&s.mensagens[..lidas])),
    }
}

/// Uma conversa aberta: a sessão dela e as marcas do último pedido.
pub struct Aberta {
    pub sessao: String,
    pub instancia: String,
    pub marcas: HashSet<u64>,
}

/// A conversa (da mesma instância) que tem mais mensagens em comum com o pedido; empate = a usada por último.
pub fn achar(abertas: &[Aberta], instancia: &str, marcas: &[u64]) -> Option<usize> {
    abertas
        .iter()
        .enumerate()
        .filter(|(_, a)| a.instancia == instancia)
        .map(|(i, a)| (marcas.iter().filter(|k| a.marcas.contains(k)).count(), i))
        .filter(|(n, _)| *n > 0)
        .max()
        .map(|(_, i)| i)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn sessao() -> Sessao {
        Sessao::nova("c".into(), "m@cpu".into(), "m".into(), String::new())
    }

    fn chama(id: &str) -> Mensagem {
        let mut m = Mensagem::texto("assistant", "");
        m.chamadas =
            vec![ex::ChamadaFerramenta { chamada_id: id.into(), nome: "ler".into(), argumentos_json: "{}".into(), ..Default::default() }];
        m
    }

    fn resultado(id: &str, t: &str) -> Mensagem {
        Mensagem { chamada_id: id.into(), ..Mensagem::texto("tool", t) }
    }

    fn nova(ms: &[Mensagem]) -> NovaConversa {
        NovaConversa { system: "s".into(), ferramentas: Vec::new(), janela: 1000, marcas: ms.iter().map(marca).collect(), resumo: false }
    }

    fn textos(s: &Sessao) -> Vec<String> {
        s.mensagens
            .iter()
            .map(|m| format!("{}:{}{}", m.papel, m.texto_plano(), m.chamadas.iter().map(|c| c.chamada_id.as_str()).collect::<String>()))
            .collect()
    }

    #[test]
    fn a_busca_interna_volta_para_o_historico() {
        let mut s = sessao();
        let mut ms = vec![Mensagem::texto("user", "pesquise")];
        recomecar(&mut s, &nova(&ms), ms.clone());
        // o motor buscou na web sozinho e depois respondeu com uma chamada do cliente
        s.mensagens.extend([chama("int-1"), resultado("int-1", "achado"), chama("p-1")]);
        guardar_resposta(&mut s, &ex::Fim { chamadas: chama("p-1").chamadas, ..Default::default() });
        ms.extend([chama("p-1"), resultado("p-1", "arquivo")]);
        recomecar(&mut s, &nova(&ms), ms.clone());
        assert_eq!(textos(&s), ["user:pesquise", "assistant:int-1", "tool:achado", "assistant:p-1", "tool:arquivo"]);
        assert_eq!(s.conversa.as_ref().unwrap().marcas.iter().filter(|&&k| k == 0).count(), 2);
    }

    #[test]
    fn o_corte_vale_nos_pedidos_seguintes_e_cai_se_o_cliente_compactar() {
        let mut s = sessao();
        let mut ms = vec![Mensagem::texto("user", "faça"), chama("a"), resultado("a", "1"), chama("b"), resultado("b", "2")];
        recomecar(&mut s, &nova(&ms), ms.clone());
        s.conversa.as_mut().unwrap().corte = Some(Corte { ancora: marca(&ms[3]), anterior: marca(&ms[2]), memoria: "NOTAS".into() });
        ms.extend([chama("c"), resultado("c", "3")]);
        recomecar(&mut s, &nova(&ms), ms.clone());
        let t = textos(&s);
        assert_eq!(t.len(), 5);
        assert!(t[0].starts_with("user:") && t[0].contains("NOTAS"));
        assert_eq!(t[1..], ["assistant:b", "tool:2", "assistant:c", "tool:3"]);
        // o cliente trocou o começo pelo resumo dele: vale o que ele mandou
        let resumido = vec![Mensagem::texto("user", "resumo do cliente"), ms[3].clone(), ms[4].clone()];
        recomecar(&mut s, &nova(&resumido), resumido.clone());
        assert_eq!(textos(&s), ["user:resumo do cliente", "assistant:b", "tool:2"]);
    }

    #[test]
    fn a_memoria_entra_no_turno_do_usuario() {
        let (mut ms, mut ks) = (vec![Mensagem::texto("user", "oi")], vec![7]);
        com_memoria("N", &mut ms, &mut ks);
        assert_eq!((ms.len(), ks.len()), (1, 1));
        assert!(ms[0].texto_plano().ends_with("</memoria_da_conversa>\n\noi"));
    }

    #[test]
    fn o_plano_nunca_separa_a_chamada_do_resultado() {
        let grande = "x".repeat(1000);
        let mut ms = vec![Mensagem::texto("user", "faça")];
        for i in 0..10 {
            ms.extend([chama(&i.to_string()), resultado(&i.to_string(), &grande)]);
        }
        let ks: Vec<u64> = ms.iter().map(marca).collect();
        // tudo cabe na leitura: a memória cobre tudo e ficam as recentes
        let (lidas, corte) = planejar(&ms, &ks, 1.0, 0.0, 1e9, 2500.0).unwrap();
        assert_eq!((lidas, corte), (ms.len(), 17));
        assert_eq!(ms[corte].papel, "assistant");
        // não cabe: a memória vai por pedaços
        let (lidas, corte) = planejar(&ms, &ks, 1.0, 0.0, 5000.0, 2500.0).unwrap();
        assert!(lidas == corte && corte > 1 && corte < 17 && ms[corte].papel == "assistant");
        // uma mensagem só: não há o que cortar
        assert!(planejar(&ms[..1], &ks[..1], 1.0, 0.0, 10.0, 10.0).is_none());
    }

    #[test]
    fn texto_gigante_fica_com_o_comeco_e_o_fim() {
        let mut s = sessao();
        let ms = vec![Mensagem::texto("user", "leia"), chama("a"), resultado("a", &format!("INI{}FIM", "ç".repeat(5000)))];
        recomecar(&mut s, &nova(&ms), ms.clone());
        assert!(aparar_gigantes(&mut s, 2000));
        let t = s.mensagens[2].texto_plano();
        assert!(t.len() < 1300 && t.starts_with("INI") && t.ends_with("FIM"));
        // no pedido seguinte ele já entra aparado (o KV bate)
        recomecar(&mut s, &nova(&ms), ms.clone());
        assert_eq!(s.mensagens[2].texto_plano(), t);
    }

    #[test]
    fn acha_a_conversa_com_mais_em_comum() {
        let a = |s: &str, k: &[u64]| Aberta { sessao: s.into(), instancia: "m@gpu:0".into(), marcas: k.iter().copied().collect() };
        let v = [a("1", &[1, 2, 3]), a("2", &[1, 9])];
        assert_eq!(achar(&v, "m@gpu:0", &[1, 2, 3, 4]), Some(0));
        assert_eq!(achar(&v, "m@gpu:0", &[1, 9, 5]), Some(1));
        assert_eq!(achar(&v, "m@gpu:0", &[8]), None);
        assert_eq!(achar(&v, "outro@cpu", &[1, 2, 3]), None);
    }

    #[test]
    fn a_janela_encolhe_para_o_cache_que_cabe() {
        let mb = |n: u32| Some(u64::from(n) / 64); // 512k = 8192
        assert_eq!(janela_que_cabe(524_288, 9000, mb), 524_288);
        assert_eq!(janela_que_cabe(524_288, 8000, mb), 262_144);
        // 200k ocupam o cache de 256k
        assert_eq!(janela_que_cabe(200_000, 4096, mb), 200_000);
        assert_eq!(janela_que_cabe(200_000, 4000, mb), 131_072);
        assert_eq!(janela_que_cabe(524_288, 0, mb), JANELA_MINIMA);
        assert_eq!(janela_que_cabe(4096, 0, mb), 4096);
    }

    #[test]
    fn a_marca_ignora_espacos_e_usa_o_id_da_chamada() {
        assert_eq!(marca(&Mensagem::texto("user", "a  b\n")), marca(&Mensagem::texto("user", " a b")));
        assert_ne!(marca(&Mensagem::texto("user", "a")), marca(&Mensagem::texto("assistant", "a")));
        assert_eq!(marca(&resultado("a", "1")), marca(&resultado("a", "2")));
    }
}
