//! Modelos vindos do Hugging Face: baixar (conferido antes), testar depois do download e remover.

use crate::config::{ConfigModelo, Residencia};
use crate::huggingface::{self, Maquina, Veredito};
use crate::{Nucleo, baixar, catalogo, segredo};
use protocolo::externo as ex;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A pergunta do teste: qualquer modelo que funciona responde "Brasília" — uma resposta sem isso indica pesos
/// lidos errado (o modelo carrega e gera, mas gera lixo).
const PERGUNTA_TESTE: &str = "Responda em uma frase curta: qual é a capital do Brasil?";

/// Quanto o teste espera, no máximo (um modelo grande na CPU demora para carregar).
const LIMITE_TESTE: Duration = Duration::from_secs(20 * 60);

/// Um teste de cada vez: dois modelos carregando juntos disputam a placa e o disco (medido: o Qwen3.5 9B e
/// o Gemma 4 E4B juntos na mesma placa de 12 GB — carga de 163 s e 5 tok/s).
pub(crate) static UM_TESTE_POR_VEZ: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Folga além dos pesos para o teste caber agora (KV curto e área de trabalho).
const FOLGA_TESTE: u64 = 1_000_000_000;

fn sem_acento(s: &str) -> String {
    s.to_lowercase().replace(['í', 'ì', 'î'], "i").replace(['á', 'â', 'ã', 'à'], "a")
}

/// Nome de pasta de modelo seguro (vem da tela): sem separador, sem `..`, sem começar com ponto.
pub fn nome_valido(nome: &str) -> bool {
    !nome.is_empty() && !nome.starts_with('.') && !nome.contains(['/', '\\', ':']) && !nome.contains("..")
}

impl Nucleo {
    /// O token pessoal do Hugging Face (`dados\huggingface.token`, criptografado para o usuário do Windows).
    pub fn token_hf(&self) -> Option<String> {
        segredo::ler_token(&self.comp.dados.raiz)
    }

    /// Confere o repositório no Hugging Face e começa a baixar. Recusa o que não roda, dizendo por quê.
    pub fn baixar_do_hf(self: &Arc<Self>, repo: &str) -> Result<huggingface::Achado, String> {
        let token = self.token_hf();
        let pasta_modelos = self.pasta_modelos();
        let a = huggingface::detalhar(repo, token.as_deref(), &Maquina::desta(), &pasta_modelos)?;
        if a.veredito != Veredito::Roda {
            return Err(format!("{}: {}", a.repositorio, a.motivo));
        }
        if a.baixado {
            return Err(format!("{} já está baixado (modelo {})", a.repositorio, a.pasta));
        }
        let me = self.clone();
        let pedido = baixar::Pedido {
            repositorio: a.repositorio.clone(),
            pasta: pasta_modelos.join(&a.pasta),
            versao: a.sha.clone(),
            token,
            bytes_download: a.bytes_download,
        };
        baixar::iniciar(self.comp.clone(), self.downloads.clone(), pedido, move |nome| me.testar_modelo(nome))?;
        Ok(a)
    }

    /// Baixa pelo nome da pasta: um dos conhecidos, ou continua um download interrompido.
    pub fn baixar_pelo_nome(self: &Arc<Self>, nome: &str) -> Result<(), String> {
        if !nome_valido(nome) {
            return Err(format!("nome de modelo inválido: {nome}"));
        }
        let pasta_modelos = self.pasta_modelos();
        let repo = catalogo::repositorio_para_baixar(&pasta_modelos, nome).ok_or_else(|| format!("o motor não sabe de onde baixar {nome}"))?;
        let origem = catalogo::ler_origem(&pasta_modelos.join(nome));
        let versao = origem.as_ref().and_then(|o| o["versao"].as_str().map(String::from)).unwrap_or_else(|| "main".into());
        let bytes_download = origem
            .as_ref()
            .and_then(|o| o["bytes_download"].as_u64())
            .or_else(|| catalogo::CONHECIDOS.iter().find(|c| c.repositorio == repo).map(|c| c.bytes_aprox))
            .unwrap_or(0);
        let me = self.clone();
        let pedido = baixar::Pedido { repositorio: repo, pasta: pasta_modelos.join(nome), versao, token: self.token_hf(), bytes_download };
        baixar::iniciar(self.comp.clone(), self.downloads.clone(), pedido, move |n| me.testar_modelo(n))
    }

    /// Testa o modelo em segundo plano: carrega onde ele cabe e gera uma frase curta. O resultado fica no
    /// `origem.json` (a tela mostra no cartão) e vai para o registro (`tipo: teste_modelo`).
    pub fn testar_modelo(self: &Arc<Self>, nome: &str) {
        {
            let mut t = self.testes.lock().unwrap();
            if t.contains_key(nome) {
                return;
            }
            t.insert(nome.to_string(), "na_fila".into());
        }
        self.comp.registro.publicar(json!({ "tipo": "teste_modelo", "modelo": nome, "etapa": "na_fila" }));
        let me = self.clone();
        let proprio = nome.to_string();
        let r = std::thread::Builder::new().name(format!("testar {nome}")).spawn(move || {
            let nome = proprio;
            let _vez = UM_TESTE_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
            me.etapa_teste(&nome, "carregando");
            let teste = match me.testar_agora(&nome) {
                Ok(v) => v,
                Err((dispositivo, erro)) => {
                    json!({ "ok": false, "erro": erro, "dispositivo": dispositivo, "quando_ms": crate::registro::agora_ms() as u64 })
                }
            };
            let pasta = crate::cadastro::pasta_de_texto(&me.pasta_modelos(), &nome);
            // a pasta que a pessoa apontou não recebe nada: o resultado fica no cadastro
            let guardado = match me.cadastro.achar("texto", &nome).filter(|a| a.local()) {
                Some(a) => me.cadastro.trocar(crate::cadastro::Adicionado { teste: Some(teste.clone()), ..a }),
                None => catalogo::atualizar_origem(&pasta, |o| {
                    o.insert("teste".into(), teste.clone());
                })
                .map_err(|e| e.to_string()),
            };
            if let Err(e) = guardado {
                me.avisos.lock().unwrap().push(format!("{nome}: não deu para guardar o resultado do teste ({e})"));
            }
            catalogo::esquecer_pasta(&pasta);
            me.testes.lock().unwrap().remove(&nome);
            me.comp.registro.publicar(json!({ "tipo": "teste_modelo", "modelo": nome, "etapa": "fim", "teste": teste }));
        });
        if r.is_err() {
            self.testes.lock().unwrap().remove(nome);
        }
    }

    pub(crate) fn etapa_teste(&self, nome: &str, etapa: &str) {
        if let Some(e) = self.testes.lock().unwrap().get_mut(nome) {
            *e = etapa.to_string();
        }
        self.comp.registro.publicar(json!({ "tipo": "teste_modelo", "modelo": nome, "etapa": etapa }));
    }

    /// O teste em si. `Err((dispositivo, motivo))`.
    fn testar_agora(&self, nome: &str) -> Result<Value, (String, String)> {
        let pasta = crate::cadastro::pasta_de_texto(&self.pasta_modelos(), nome);
        catalogo::esquecer_pasta(&pasta);
        let info = catalogo::ler_pasta(&pasta).ok_or((String::new(), "a pasta do modelo está incompleta ou não é um modelo suportado".into()))?;
        // onde testar: a configuração do modelo, se já tem; senão onde ele cabe — e isso vira a configuração dele
        let cfg = self.config();
        let (disp, res) = match cfg.modelos.get(nome) {
            Some(c) => (c.dispositivo.clone(), if c.residencia == Residencia::Disco { Residencia::Ram } else { c.residencia }),
            None => {
                let (mut onde, texto) = huggingface::onde_cabe(huggingface::memoria_q8(info.bytes_disco / 2), &Maquina::desta());
                if onde.is_empty() {
                    return Err((String::new(), texto));
                }
                // um dos recomendados para rodar junto com o jogo, medido como rápido o bastante na CPU: fica na CPU
                // (a placa fica inteira para o jogo)
                if crate::recomendados::dispositivo_recomendado(nome) == Some("cpu") {
                    onde = "cpu".into();
                }
                let res = if onde == "cpu" { Residencia::Ram } else { Residencia::Vram };
                let mut nova = cfg.clone();
                nova.modelos.insert(nome.to_string(), ConfigModelo { dispositivo: onde.clone(), residencia: res, pre_carregar: false, ..ConfigModelo::default() });
                self.alterar_config(nova).map_err(|e| (onde.clone(), e))?;
                (onde, res)
            }
        };
        let ja_estava = self
            .instancias
            .lock()
            .unwrap()
            .iter()
            .any(|i| i.modelo == nome && i.dispositivo == disp && i.info().situacao != ex::Situacao::NoDisco);
        // a placa pode estar ocupada por outros modelos agora: aí o teste roda na CPU (confere os pesos do
        // mesmo jeito, só mais devagar) e o resultado diz isso
        let precisa = huggingface::memoria_q8(info.bytes_disco / 2) + FOLGA_TESTE;
        let livre_placa = |d: &str| crate::nivel::placas().into_iter().find(|p| format!("gpu:{}", p.indice) == d).map(|p| p.vram_livre).unwrap_or(0);
        let (disp, res, nota) = if ja_estava || disp == "cpu" || livre_placa(&disp) >= precisa {
            (disp, res, String::new())
        } else if crate::nivel::memoria().livre >= precisa + FOLGA_TESTE {
            let nota = format!("a {} estava com {:.1} GB livres agora; testado na CPU", disp, livre_placa(&disp) as f64 / (1u64 << 30) as f64).replace('.', ",");
            ("cpu".to_string(), Residencia::Ram, nota)
        } else {
            return Err((disp, "sem memória livre agora para testar: descarregue outro modelo e clique em Testar".into()));
        };
        let r = self.carregar_e_perguntar(nome, &disp, res);
        if !ja_estava {
            let _ = self.descarregar(nome);
        }
        r.map(|mut v| {
            if !nota.is_empty() {
                v["nota"] = json!(nota);
            }
            v
        })
        .map_err(|e| (disp.clone(), e))
    }

    fn carregar_e_perguntar(&self, nome: &str, disp: &str, res: Residencia) -> Result<Value, String> {
        let comeco = Instant::now();
        let (inst, aviso) = self.carregar(nome, Some(disp), Some(res)).map_err(|f| f.mensagem)?;
        match aviso.blocking_recv() {
            Ok(Ok(())) => {}
            Ok(Err(f)) => return Err(format!("não carregou: {}", f.mensagem)),
            Err(_) => return Err("a carga foi interrompida".into()),
        }
        let carga_s = comeco.elapsed().as_secs_f64();
        self.etapa_teste(nome, "gerando");
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let pedido = ex::PedidoGerar {
            modelo: nome.to_string(),
            mensagens: vec![ex::Mensagem { papel: "user".into(), partes: vec![ex::Parte { tipo: Some(ex::parte::Tipo::Texto(PERGUNTA_TESTE.into())) }] }],
            parametros: Some(ex::Parametros { max_tokens: Some(48), temperatura: Some(0.0), pensar: Some(false), ..Default::default() }),
            // o teste mede o modelo, não as ferramentas internas: nenhuma, qualquer que seja o modo
            ferramentas_internas: Some(ex::FerramentasInternas::default()),
            ..Default::default()
        };
        let id = self.gerar_avulso_em(&inst, pedido, "teste", crate::saida::Saida::Gerar(tx)).map_err(|f| f.mensagem)?;
        let limite = comeco + LIMITE_TESTE;
        let fim = loop {
            match rx.try_recv() {
                Ok(Ok(ev)) => match ev.tipo {
                    Some(ex::evento_geracao::Tipo::Fim(f)) => break f,
                    Some(ex::evento_geracao::Tipo::Erro(e)) => return Err(e.mensagem),
                    _ => {}
                },
                Ok(Err(s)) => return Err(s.message().to_string()),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => {
                    if Instant::now() > limite {
                        self.cancelar(&id);
                        return Err(format!("o teste passou de {} minutos", LIMITE_TESTE.as_secs() / 60));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => return Err("a geração terminou sem resposta".into()),
            }
        };
        let texto = fim.texto.trim().to_string();
        let m = fim.metricas.unwrap_or_default();
        if texto.is_empty() {
            return Err("o modelo carregou, mas não gerou texto".into());
        }
        Ok(json!({
            "ok": true,
            "coerente": sem_acento(&texto).contains("brasilia"),
            "pergunta": PERGUNTA_TESTE,
            "resposta": texto,
            "dispositivo": m.dispositivo,
            "carga_s": carga_s,
            "ttft_ms": m.ttft_ms,
            "total_ms": m.total_ms,
            "decode_tok_s": m.decode_tok_s,
            "tokens_gerados": m.tokens_gerados,
            "quando_ms": crate::registro::agora_ms() as u64,
        }))
    }

    /// Apaga o modelo do disco (a pasta inteira, menos se foi a pessoa que a apontou) e a configuração dele. Só fora da memória, sem download nem
    /// teste em andamento, e nunca o modelo padrão.
    pub fn remover_modelo(&self, nome: &str) -> Result<(), String> {
        if !nome_valido(nome) {
            return Err(format!("nome de modelo inválido: {nome}"));
        }
        let apontado = self.cadastro.achar("texto", nome).is_some_and(|a| a.local());
        let pasta = crate::cadastro::pasta_de_texto(&self.pasta_modelos(), nome);
        // o apontado sai da lista mesmo se a pasta dele sumiu
        if !apontado && !pasta.is_dir() {
            return Err(format!("o modelo {nome} não está no disco"));
        }
        if self.downloads.baixando(nome) {
            return Err("cancele o download antes de remover".into());
        }
        if self.testes.lock().unwrap().contains_key(nome) {
            return Err("espere o teste do modelo terminar".into());
        }
        let cfg = self.config();
        if cfg.modelo_padrao == nome {
            return Err("é o modelo padrão: escolha outro em Configurações antes de remover".into());
        }
        if self.instancias.lock().unwrap().iter().any(|i| i.modelo == nome && i.info().situacao != ex::Situacao::NoDisco) {
            return Err("descarregue o modelo antes de remover".into());
        }
        // as conversas abertas com ele acabam
        let ids: Vec<String> = self
            .comp
            .instancia_das_sessoes
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, chave)| chave.rsplit_once('@').is_some_and(|(m, _)| m == nome))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.fechar_sessao(&id);
        }
        // os arquivos que a pessoa apontou são dela: só saem da lista
        if !apontado {
            crate::cadastro::apagar_pasta(&pasta)?;
        }
        catalogo::esquecer_pasta(&pasta);
        self.downloads.esquecer(nome);
        if cfg.modelos.contains_key(nome) {
            let mut nova = cfg;
            nova.modelos.remove(nome);
            self.alterar_config(nova)?;
        }
        self.comp.registro.publicar(json!({ "tipo": "modelo", "acao": "removido", "modelo": nome }));
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn nomes_de_pasta() {
        assert!(super::nome_valido("Qwen3.5-4B"));
        assert!(super::nome_valido("dono--Qwen3.5-4B"));
        for ruim in ["", ".", "..", "../x", "a/b", "a\\b", "C:", ".oculto"] {
            assert!(!super::nome_valido(ruim), "{ruim}");
        }
        assert!(super::sem_acento("A capital é Brasília.").contains("brasilia"));
    }
}
