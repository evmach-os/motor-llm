//! Conjuntos prontos: texto, transcrição e voz escolhidos de uma vez, para rodar JUNTO do jogo. O que precisa caber é a SOMA
//! dos três, na memória livre de agora (a conta está em `nivel::Conta`).

use crate::config::{Config, ConfigModelo, Padrao, ReservaMemoria, Residencia};
use crate::nivel::{Cabe, Conta, Nivel, Uso};
use crate::{Compartilhado, Info, Nucleo};
use crate::{catalogo, fala, na_memoria, online, recomendados, sistema};
use serde::{Deserialize, Serialize};

pub struct Conjunto {
    pub id: &'static str,
    pub nome: &'static str,
    /// a máquina para a qual foi pensado
    pub para: &'static str,
    texto: &'static str,
    transcricao: &'static str,
    voz: Nivel,
}

pub const CONJUNTOS: [Conjunto; 3] = [
    Conjunto {
        id: "minimo",
        nome: "Mínimo",
        para: "placa de 8 GB com um jogo bem leve e 16 GB de RAM (uns 10 GB livres)",
        texto: "gemma-4-E2B-it",
        transcricao: "whisper-small",
        voz: Nivel::Baixo,
    },
    Conjunto {
        id: "medio",
        nome: "Médio",
        para: "placa de 12 GB e 32 GB de RAM",
        texto: "gemma-4-E2B-it",
        transcricao: "whisper-small",
        voz: Nivel::Medio,
    },
    Conjunto {
        id: "alto",
        nome: "Alto",
        para: "placa de 16 GB ou mais e 32 GB de RAM ou mais",
        texto: "gemma-4-E4B-it",
        transcricao: "whisper-large-v3-turbo",
        // o melhor que há: o nível alto ainda não tem modelo de voz
        voz: Nivel::Medio,
    },
];

/// O que a pessoa troca por um modelo online, que não ocupa memória. Em cada um: vazio = o online já escolhido, senão o do
/// conjunto; `local` = o do conjunto; ou o nome de um modelo online.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Escolha {
    pub texto: String,
    pub voz: String,
}

impl Escolha {
    fn conferir(&self) -> Result<(), String> {
        for (o_que, m) in [("texto", &self.texto), ("voz", &self.voz)] {
            if !m.is_empty() && m != "local" && !online::parece_online(m) {
                return Err(format!("{o_que}: use \"local\" ou um modelo online, não \"{m}\""));
            }
        }
        Ok(())
    }

    fn de(pedido: &str, atual: &str) -> Option<String> {
        let m = if pedido.is_empty() { atual } else { pedido };
        online::parece_online(m).then(|| m.to_string())
    }
}

#[derive(Debug, Serialize)]
pub struct Parte {
    pub funcao: &'static str,
    pub modelo: String,
    /// o que fica gravado como principal: o modelo, ou o nível da voz
    pub principal: String,
    pub vram: u64,
    pub ram: u64,
    pub medido: bool,
    /// falta baixar
    pub falta: bool,
    pub online: bool,
}

#[derive(Debug, Serialize)]
pub struct Soma {
    pub id: &'static str,
    pub nome: &'static str,
    pub para: &'static str,
    pub partes: Vec<Parte>,
    pub vram: u64,
    pub ram: u64,
    pub conta: Conta,
    pub cabe: bool,
    /// o que a pessoa precisa saber antes de escolher
    pub nota: String,
    /// a tabela por camada do Gemma fica no disco: é o que faz caber
    pub tabela_no_disco: bool,
    pub ativo: bool,
}

/// A tabela do texto fica na RAM se a soma couber assim; senão, no disco. Devolve também se coube.
fn montar(na_ram: Uso, no_disco: Option<Uso>, outros: Uso, conta: &Conta) -> (bool, Uso, bool) {
    let cabe = |u: Uso| conta.cabe(&(u + outros), false) == Cabe::Agora;
    match no_disco {
        Some(d) if !cabe(na_ram) => (true, d, cabe(d)),
        _ => (false, na_ram, cabe(na_ram)),
    }
}

impl Conjunto {
    fn config_do_texto(&self, cfg: &Config) -> ConfigModelo {
        let atual = cfg.modelos.get(self.texto).cloned().unwrap_or_default();
        // para responder logo, junto do jogo: na placa, se há uma
        let residencia = if atual.dispositivo == "cpu" { Residencia::Ram } else { Residencia::Vram };
        ConfigModelo { residencia, ..atual }
    }

    fn padrao_da_voz(&self, cfg: &Config, q: &Escolha) -> Padrao {
        let atual = cfg.padroes.voz.clone();
        let modelo = Escolha::de(&q.voz, &atual.modelo).unwrap_or_else(|| format!("@{}", self.voz.nome()));
        Padrao { modelo, ..atual }
    }
}

impl Compartilhado {
    /// O que a transcrição e a voz locais ainda vão ocupar: o texto deixa isso livre.
    pub(crate) fn guardado_para_os_outros(&self) -> Uso {
        let p = self.config().padroes;
        [self.fala.por_carregar(&p.transcricao), self.voz.por_carregar(&p.voz)].into_iter().flatten().fold(Uso::default(), |s, u| s + u)
    }
}

impl Nucleo {
    /// O modelo de texto padrão de agora, se está na memória e nenhuma sessão o usa: ao escolher um conjunto, ele sai.
    fn texto_que_sai(&self) -> Option<(String, Info)> {
        let nome = self.comp.modelo_padrao();
        let i = self.achar(&nome, &self.config().modelo(&nome).dispositivo)?;
        let em_sessao = self.comp.instancia_das_sessoes.lock().unwrap().values().any(|c| *c == i.chave);
        Some((nome, i.info())).filter(|(_, info)| !em_sessao && na_memoria(info))
    }

    pub fn conjuntos(&self, q: &Escolha) -> Result<Vec<Soma>, String> {
        q.conferir()?;
        let cfg = self.config();
        let sai = self.texto_que_sai();
        let disco = catalogo::listar(&self.pasta_modelos());
        Ok(CONJUNTOS.iter().map(|c| self.somar(c, &cfg, q, sai.as_ref(), &disco)).collect())
    }

    fn somar(&self, c: &Conjunto, cfg: &Config, q: &Escolha, sai: Option<&(String, Info)>, disco: &[catalogo::NoDisco]) -> Soma {
        let texto_cfg = c.config_do_texto(cfg);
        let texto_online = Escolha::de(&q.texto, &cfg.modelo_padrao);
        let d = disco.iter().find(|d| d.nome == c.texto).cloned().unwrap_or_else(|| catalogo::ausente(c.texto));
        // o que já é nosso: a transcrição e a voz carregadas, o texto que vai sair e o próprio texto do conjunto
        let meu = |i: &Info| Uso { vram: i.bytes_vram, ram: i.bytes_ram, medido: true };
        let deste = self.achar(c.texto, &texto_cfg.dispositivo).map(|i| i.info()).filter(|i| texto_online.is_none() && na_memoria(i));
        let do_motor = self.comp.fala.carregado()
            + self.comp.voz.carregado()
            + deste.as_ref().map(meu).unwrap_or_default()
            + sai.filter(|(n, _)| texto_online.is_some() || n != c.texto).map(|(_, i)| meu(i)).unwrap_or_default();
        let conta = Conta::agora(&texto_cfg.dispositivo, &do_motor, &Uso::default());

        let transcricao = fala::uso_de(c.transcricao).unwrap_or_default();
        let voz = c.padrao_da_voz(cfg, q);
        let voz_online = online::parece_online(&voz.modelo);
        let (nome_voz, uso_voz, voz_baixada) = match self.comp.voz.do_nivel(c.voz) {
            _ if voz_online => (voz.modelo.clone(), Uso { medido: true, ..Uso::default() }, true),
            Some(x) => x,
            None => (String::new(), Uso::default(), true),
        };
        let uso = |no_disco| recomendados::uso(&d, &texto_cfg, no_disco);
        let nada = Uso { medido: true, ..Uso::default() };
        let (tabela_no_disco, texto, cabe) = match texto_online {
            // o texto online não ocupa memória nenhuma aqui
            Some(_) => montar(nada, None, transcricao + uso_voz, &conta),
            None => montar(uso(false), Some(uso(true)), transcricao + uso_voz, &conta),
        };
        let parte = |funcao, modelo: String, u: Uso, falta, online| Parte {
            funcao,
            principal: if funcao == "voz" { voz.modelo.clone() } else { modelo.clone() },
            modelo,
            vram: u.vram,
            ram: u.ram,
            medido: u.medido,
            falta,
            online,
        };
        let soma = texto + transcricao + uso_voz;
        let nota = if c.id == "minimo" && !voz_online {
            nota_do_minimo(&soma, self.config().memoria.em_bytes().margem.vram)
        } else {
            String::new()
        };
        Soma {
            id: c.id,
            nome: c.nome,
            para: c.para,
            partes: vec![
                parte(
                    "texto",
                    texto_online.clone().unwrap_or_else(|| c.texto.into()),
                    texto,
                    texto_online.is_none() && !d.baixado,
                    texto_online.is_some(),
                ),
                parte("transcricao", c.transcricao.into(), transcricao, !self.comp.fala.tem(c.transcricao), false),
                parte("voz", nome_voz, uso_voz, !voz_baixada, voz_online),
            ],
            vram: soma.vram,
            ram: soma.ram,
            conta,
            cabe,
            nota,
            tabela_no_disco,
            ativo: match &texto_online {
                Some(m) => cfg.modelo_padrao == *m,
                None => cfg.modelo_padrao == c.texto && cfg.modelos.get(c.texto) == Some(&texto_cfg),
            } && cfg.padroes.transcricao.modelo == c.transcricao
                && cfg.padroes.voz == voz,
        }
    }

    /// Escolhe os três modelos do conjunto. As sessões abertas continuam com o modelo delas.
    pub fn aplicar_conjunto(&self, id: &str, q: &Escolha) -> Result<(), String> {
        q.conferir()?;
        let c = CONJUNTOS.iter().find(|c| c.id == id).ok_or_else(|| format!("conjunto desconhecido: \"{id}\""))?;
        let texto_online = Escolha::de(&q.texto, &self.config().modelo_padrao);
        if texto_online.is_none() && !catalogo::listar(&self.pasta_modelos()).iter().any(|d| d.nome == c.texto && d.baixado) {
            return Err(format!("baixe antes o {} (tela Modelos)", c.texto));
        }
        let sai = self.texto_que_sai();
        let _um_por_vez = self.trocando_config.lock().unwrap();
        let mut cfg = self.config();
        let modelo_padrao = texto_online.unwrap_or_else(|| c.texto.into());
        if modelo_padrao == c.texto {
            cfg.modelos.insert(c.texto.into(), c.config_do_texto(&cfg));
        }
        cfg.modelo_padrao = modelo_padrao;
        if cfg.reserva_local == cfg.modelo_padrao {
            cfg.reserva_local.clear();
        }
        let reserva = Some(cfg.padroes.transcricao.reserva.clone()).filter(|r| r != c.transcricao).unwrap_or_default();
        cfg.padroes.transcricao = Padrao { modelo: c.transcricao.into(), reserva };
        cfg.padroes.voz = c.padrao_da_voz(&cfg, q);
        if cfg.padroes.voz.modelo == cfg.padroes.voz.reserva {
            cfg.padroes.voz.reserva.clear();
        }
        self.alterar_config(cfg)?;
        if let Some((nome, _)) = sai.filter(|(n, _)| *n != self.config().modelo_padrao) {
            let _ = self.descarregar(&nome);
        }
        Ok(())
    }

    pub fn reservar_memoria(&self, r: ReservaMemoria) -> Result<(), String> {
        let _um_por_vez = self.trocando_config.lock().unwrap();
        self.alterar_config(Config { memoria: r, ..self.config() })
    }

    /// A memória livre caiu abaixo da margem com um modelo carregado. Só avisa: trocar de modelo é na próxima carga.
    pub fn aviso_de_memoria(&self) -> Option<String> {
        let carregados: Vec<String> =
            self.instancias.lock().unwrap().iter().filter(|i| !i.online && na_memoria(&i.info())).map(|i| i.dispositivo.clone()).collect();
        if carregados.is_empty() {
            return None;
        }
        let vram = sistema::placas().iter().filter(|p| carregados.contains(&format!("gpu:{}", p.indice))).map(|p| p.vram_livre).min();
        texto_do_aviso(sistema::memoria().livre, vram, &self.config().memoria.em_bytes().margem)
    }
}

/// Com a voz neste computador, quanto de VRAM sobra para o jogo na placa de 8 GB.
fn nota_do_minimo(soma: &Uso, margem: u64) -> String {
    let gb = |b: u64| format!("{:.1}", b as f64 / (1u64 << 30) as f64).replace('.', ",");
    format!(
        "Numa placa de 8 GB, usa {} GB e cabe com um jogo de até {} GB de VRAM. Se o jogo usa mais, escolha uma voz online.",
        gb(soma.vram),
        gb((8u64 << 30).saturating_sub(soma.vram + margem))
    )
}

fn texto_do_aviso(ram: u64, vram: Option<u64>, margem: &Uso) -> Option<String> {
    let falta = [(Some(ram), margem.ram, "RAM"), (vram, margem.vram, "VRAM")];
    let l: Vec<String> = falta
        .into_iter()
        .filter_map(|(livre, margem, qual)| {
            livre
                .filter(|l| *l < margem)
                .map(|l| format!("{} de {qual} (a margem é {})", sistema::humano(l), sistema::humano(margem)).replace('.', ","))
        })
        .collect();
    (!l.is_empty()).then(|| {
        format!(
            "Pouca memória livre: {}. O modelo carregado continua até ser descarregado; na próxima carga, a escolha é refeita.",
            l.join(" e ")
        )
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::nivel::{Maquina, Reserva};
    use crate::voz;

    const GB: u64 = 1 << 30;

    fn gb(vram: f64, ram: f64) -> Uso {
        Uso { vram: (vram * GB as f64) as u64, ram: (ram * GB as f64) as u64, medido: true }
    }

    fn conta(vram_livre: f64, ram_livre: f64, jogo: &str) -> Conta {
        let livre = gb(vram_livre, ram_livre);
        let m = Maquina {
            vram_total: 8 * GB,
            vram_livre: livre.vram,
            ram_total: 16 * GB,
            ram_livre: livre.ram,
            commit_livre: livre.ram + 8 * GB,
        };
        let r: Reserva = ReservaMemoria::default().em_bytes();
        Conta::calcular(&m, &r, jogo.into(), &Uso::default(), &Uso::default())
    }

    #[test]
    fn a_tabela_fica_na_ram_so_com_folga() {
        let (ram, disco, outros) = (gb(2.5, 5.0), gb(2.5, 2.6), gb(0.0, 2.4));
        // 10 livres − 1,5 − 2,5 do jogo = 6: só com a tabela no disco (5,0)
        assert_eq!(montar(ram, Some(disco), outros, &conta(7.5, 10.0, "")), (true, disco, true));
        // 12,5 livres: cabe com ela na RAM (7,4)
        assert_eq!(montar(ram, Some(disco), outros, &conta(7.5, 12.5, "")), (false, ram, true));
        // com o jogo já aberto, o livre é o que sobrou: não desconta de novo
        assert_eq!(montar(ram, Some(disco), outros, &conta(3.4, 7.0, "jogo.exe")), (true, disco, true));
        // não cabe de jeito nenhum
        assert_eq!(montar(ram, Some(disco), outros, &conta(3.4, 5.0, "jogo.exe")), (true, disco, false));
        assert!(!montar(ram, None, outros, &conta(2.9, 14.0, "jogo.exe")).2, "a VRAM também conta");
    }

    #[test]
    fn o_conjunto_minimo_cabe_na_maquina_minima() {
        let c = &CONJUNTOS[0];
        let d = catalogo::ausente(c.texto);
        let gpu = ConfigModelo { dispositivo: "gpu:0".into(), ..ConfigModelo::default() };
        let uso = |no_disco| recomendados::uso(&d, &gpu, no_disco);
        assert!(uso(false).medido && uso(true).medido, "o texto do conjunto precisa ser medido");
        let outros = fala::uso_de(c.transcricao).unwrap() + voz::local::Q4.uso;
        let todos = uso(true) + outros;
        let nota = nota_do_minimo(&todos, GB / 2);
        println!("{todos:?} {nota}");
        // sem jogo na placa cabe, com a tabela no disco; com o jogo de 4 GB, não, e a nota diz até quanto dá
        assert!(todos.vram <= 5 * GB && todos.ram <= 8 * GB, "{todos:?}");
        assert!(nota.contains("jogo de até 2,"), "{nota}");
        assert_ne!(conta(7.5, 10.0, "").cabe(&todos, false), Cabe::Agora);
        assert!(montar(uso(false), Some(uso(true)), outros, &conta(5.5, 9.5, "jogo.exe")).2);
        // com o texto online, a soma é só da transcrição e da voz: aí o jogo de 4 GB cabe
        assert!(montar(Uso::default(), None, outros, &conta(7.5, 10.0, "")).2);
        for (c, voz) in CONJUNTOS.iter().zip([&voz::local::Q4, &voz::local::Q8, &voz::local::Q8]) {
            assert_eq!(voz.uso.nivel(), Some(c.voz));
        }
    }

    #[test]
    fn avisa_quando_a_memoria_cai() {
        let margem = gb(0.5, 1.5);
        assert_eq!(texto_do_aviso(2 * GB, Some(GB), &margem), None);
        assert_eq!(texto_do_aviso(2 * GB, None, &margem), None);
        let t = texto_do_aviso(GB, Some(GB / 4), &margem).unwrap();
        assert!(t.contains("1,00 GB de RAM") && t.contains("VRAM") && t.contains("próxima carga"), "{t}");
    }
}
