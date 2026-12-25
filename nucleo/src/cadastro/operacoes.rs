//! Adicionar, editar e remover, com o motor inteiro à mão. A leitura é refeita ao salvar: da tela só vale o que a pessoa pode mudar.

use super::leitura::{self, Leitura, Pedido};
use super::{Adicionado, como_id};
use crate::config::{ConfigModelo, FUNCOES, Padrao};
use crate::{Nucleo, catalogo};
use serde::Deserialize;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// O que a pessoa pode mudar. `None` = fica como o motor leu.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub nome: Option<String>,
    pub habilidades: Option<Vec<String>>,
    pub licenca: Option<String>,
    pub uso_comercial: Option<String>,
    pub contexto: Option<u32>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct NovoModelo {
    #[serde(flatten)]
    pub pedido: Pedido,
    pub ajustes: Ajustes,
    /// só texto: onde roda, onde fica e os formatos
    pub config: Option<ConfigModelo>,
    /// começa a baixar o que falta logo depois
    pub baixar: bool,
    /// a versão da licença que a pessoa leu e aceitou
    pub licenca_aceita: String,
}

impl Ajustes {
    fn aplicar(&self, a: &mut Adicionado) -> Result<(), String> {
        let curto = |s: &str, o_que: &str| {
            let s = s.trim();
            if s.chars().count() > 120 || s.chars().any(char::is_control) {
                Err(format!("{o_que}: use até 120 letras, numa linha"))
            } else {
                Ok(s.to_string())
            }
        };
        if let Some(n) = &self.nome {
            a.nome = curto(n, "nome")?;
        }
        if a.nome.is_empty() {
            return Err("dê um nome ao modelo".into());
        }
        if let Some(h) = &self.habilidades {
            a.trocar_habilidades(h)?;
        }
        if let Some(l) = &self.licenca {
            a.licenca = curto(l, "licença")?;
        }
        if let Some(u) = &self.uso_comercial {
            if !["livre", "com_limite", "proibido", "desconhecido"].contains(&u.as_str()) {
                return Err(format!("uso comercial desconhecido: \"{u}\""));
            }
            a.uso_comercial = u.clone();
        }
        if let Some(c) = self.contexto.filter(|_| a.funcao == "texto") {
            if c < 512 || (a.contexto_max > 0 && c > a.contexto_max) {
                return Err(match a.contexto_max {
                    0 => "contexto: pelo menos 512 tokens".into(),
                    m => format!("contexto: de 512 a {m} tokens, o máximo deste modelo"),
                });
            }
            a.contexto = c;
        }
        Ok(())
    }
}

impl Nucleo {
    /// Lê o que é o modelo, sem baixar os pesos e sem guardar nada.
    pub fn ler_para_adicionar(&self, p: &Pedido) -> Result<Leitura, String> {
        let pasta = self.pasta_modelos();
        let mut l = match p.origem {
            super::Origem::Huggingface => leitura::ler_do_hf(p, self.token_hf().as_deref(), &pasta)?,
            super::Origem::Local => leitura::ler_do_disco(p, &self.comp.dados.raiz, &pasta)?,
        };
        if let Some(m) = &mut l.modelo {
            m.id = self.id_livre(m)?;
        }
        Ok(l)
    }

    /// O id vira pasta e nome no contrato: um que ninguém usa.
    fn id_livre(&self, m: &Adicionado) -> Result<String, String> {
        // um de texto do Hugging Face já tem o nome da pasta dele
        if m.funcao == "texto" && !m.local() {
            let conhecido = self.baixavel("texto", &m.id).is_ok();
            return if conhecido { Err(format!("o {} já está na lista de modelos de texto", m.id)) } else { Ok(m.id.clone()) };
        }
        let base = como_id(&m.nome);
        let usados: Vec<String> = self.baixaveis("").map_err(|f| f.mensagem)?.modelos.into_iter().map(|b| b.id.to_lowercase()).collect();
        // a pasta de texto e os nomes que as funções reservam para si
        let ocupado = |n: &str| {
            usados.contains(&n.to_lowercase())
                || self.pasta_modelos().join(n).exists()
                || ["programa", "trellis2-comum", "local"].contains(&n)
        };
        (1..1000)
            .map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") })
            .find(|n| !ocupado(n))
            .ok_or_else(|| "não achei um nome livre para o modelo".into())
    }

    pub fn adicionar_modelo(self: &Arc<Self>, n: &NovoModelo) -> Result<Adicionado, String> {
        let l = self.ler_para_adicionar(&n.pedido)?;
        let mut a = l.modelo.ok_or("há mais de um modelo aí: escolha qual")?;
        n.ajustes.aplicar(&mut a)?;
        a.adicionado_ms = crate::registro::agora_ms() as u64;
        if a.local() && a.funcao == "transcricao" {
            // um arquivo corrompido derrubaria o motor: guarda o SHA-256 de agora e testa noutro processo
            let p = a.partes.first_mut().ok_or("faltou o arquivo")?;
            p.sha256 = crate::voz::pacote::hash_de(Path::new(&p.caminho), &AtomicBool::new(false))?;
            super::whisper::conferir(Path::new(&p.caminho), &|| false)?;
        }
        self.cadastro.incluir(a.clone())?;
        // o que segue pode falhar: aí o modelo não fica na lista pela metade
        let r = (|| {
            if a.local() && a.familia == "TRELLIS.2" {
                self.comp.tresd.ligar_apontado(&a)?;
            }
            if let Some(c) = n.config.clone().filter(|_| a.funcao == "texto") {
                let mut cfg = self.config();
                cfg.modelos.insert(a.id.clone(), c);
                self.alterar_config(cfg)?;
            }
            Ok::<_, String>(())
        })();
        if let Err(e) = r {
            let _ = self.cadastro.excluir(&a.funcao, &a.id);
            return Err(e);
        }
        self.mudou_o_cadastro(&a);
        self.comp
            .registro
            .publicar(json!({ "tipo": "modelo", "acao": "adicionado", "funcao": a.funcao, "modelo": a.id, "origem": a.origem.nome() }));
        if n.baixar {
            self.baixar_modelo_de(&a.funcao, &a.id, &n.licenca_aceita, "painel")
                .map_err(|f| format!("o modelo entrou na lista, mas o download não começou: {}", f.mensagem))?;
        } else if a.local() && a.funcao == "texto" {
            self.testar_modelo(&a.id);
        }
        Ok(a)
    }

    pub fn editar_adicionado(self: &Arc<Self>, funcao: &str, id: &str, ajustes: &Ajustes) -> Result<Adicionado, String> {
        let mut a = self.cadastro.achar(funcao, id).ok_or("só dá para editar os modelos que você adicionou")?;
        ajustes.aplicar(&mut a)?;
        self.cadastro.trocar(a.clone())?;
        self.mudou_o_cadastro(&a);
        Ok(a)
    }

    /// Remove de qualquer função. O que veio baixado sai do disco; o que a pessoa apontou só sai da lista.
    pub fn remover_de(self: &Arc<Self>, funcao: &str, id: &str) -> Result<(), String> {
        let meu = self.cadastro.achar(funcao, id);
        if self.andamento_de(funcao, id).is_some_and(|(_, a)| a.andando) {
            return Err("cancele o download antes de remover".into());
        }
        if self.testes.lock().unwrap().contains_key(&crate::ajustes::chave(funcao, id)) {
            return Err("o modelo está sendo testado: espere terminar ou pare o teste".into());
        }
        match funcao {
            // na lista, mas ainda sem nada no disco
            "texto"
                if !meu.as_ref().is_some_and(|m| m.local())
                    && self.baixavel("texto", id).is_ok()
                    && !self.pasta_modelos().join(id).is_dir() =>
            {
                self.downloads.esquecer(id);
            }
            "texto" => self.remover_modelo(id)?,
            "transcricao" => self.comp.fala.remover(id).map_err(|f| f.mensagem)?,
            "voz" => self.comp.voz.local(id)?.remover()?,
            "imagem" if id == crate::tresd::modelos::RECORTADOR => {
                // o programa dele pode estar aberto por uma imagem ou um vídeo
                if self.comp.imagens.gerando() || self.comp.video.gerando() {
                    return Err("há uma imagem ou um vídeo sendo gerado: espere terminar ou cancele".into());
                }
                self.comp.tresd.remover_modelo(id)?;
            }
            "imagem" => self.comp.imagens.remover_modelo(id)?,
            "3d" => self.comp.tresd.remover_modelo(id)?,
            "musica" | "efeito" => self.comp.som.remover_modelo(id)?,
            "movimento" => self.comp.movimento.remover_modelo(id)?,
            "video" => self.comp.video.remover_modelo(id)?,
            _ => return Err(format!("função desconhecida: \"{funcao}\" (use {})", FUNCOES.join(", "))),
        }
        self.fila_downloads.sair(funcao, id);
        self.feitos.esquecer(funcao, id);
        self.esquecer_ajuste(funcao, id)?;
        if let Some(a) = meu {
            // antes de o nome deixar de existir
            self.tirar_dos_padroes(funcao, id)?;
            self.cadastro.excluir(funcao, id)?;
            self.mudou_o_cadastro(&a);
            self.comp.registro.publicar(json!({ "tipo": "modelo", "acao": "removido", "funcao": funcao, "modelo": id }));
        }
        Ok(())
    }

    /// Um padrão que apontava para o modelo removido volta a ser "nenhum": vale o primeiro baixado que serve.
    fn tirar_dos_padroes(&self, funcao: &str, id: &str) -> Result<(), String> {
        let mut cfg = self.config();
        let Some(p) = cfg.padrao(funcao).filter(|p| p.modelo == id || p.reserva == id) else { return Ok(()) };
        let limpo = |m: String| if m == id { String::new() } else { m };
        let mut novo = Padrao { modelo: limpo(p.modelo), reserva: limpo(p.reserva) };
        // sem o principal, a reserva assume o lugar
        if novo.modelo.is_empty() {
            novo.modelo = std::mem::take(&mut novo.reserva);
        }
        cfg.trocar_padrao(funcao, novo)?;
        self.alterar_config(cfg)
    }

    fn mudou_o_cadastro(&self, a: &Adicionado) {
        if a.funcao == "voz" {
            self.atualizar_vozes_adicionadas();
        }
        if a.funcao == "texto" {
            catalogo::esquecer_pasta(&super::pasta_de_texto(&self.pasta_modelos(), &a.id));
            if a.local() {
                catalogo::esquecer_pasta(Path::new(&a.caminho));
            }
            self.atualizar_niveis();
        }
    }

    pub(crate) fn atualizar_vozes_adicionadas(&self) {
        let l: Vec<Adicionado> = self.cadastro.lista().into_iter().filter(|a| a.funcao == "voz").collect();
        self.comp.voz.trocar_adicionados(&l, &self.comp.dados.raiz);
        self.aplicar_ajustes();
    }
}
