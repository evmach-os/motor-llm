//! A fila única dos downloads, de todas as funções: um por vez, na ordem dos pedidos, guardada em `dados\downloads.json`. Ao
//! reabrir, os que não estavam pausados continuam de onde pararam. Quem baixa de verdade é cada função (`baixaveis.rs`).

use crate::Nucleo;
use crate::baixaveis::Andamento;
use crate::saida::Falha;
use protocolo::externo as ex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub funcao: String,
    pub id: String,
    /// parado pela pessoa, ou por uma falha (aí `erro` diz qual): só volta quando alguém pede
    pub pausado: bool,
    pub erro: String,
    /// quanto já tinha vindo ao parar, para a tela
    pub feitos: u64,
    /// começou nesta execução do motor
    #[serde(skip)]
    pub comecou: bool,
}

impl Item {
    fn e(&self, funcao: &str, id: &str) -> bool {
        self.funcao == funcao && self.id == id
    }
}

pub struct FilaDownloads {
    arquivo: PathBuf,
    itens: Mutex<Vec<Item>>,
    /// há uma thread cuidando da fila
    andando: AtomicBool,
}

impl FilaDownloads {
    pub fn abrir(dados: &Path) -> Self {
        let arquivo = dados.join("downloads.json");
        let itens = std::fs::read(&arquivo).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { arquivo, itens: Mutex::new(itens), andando: AtomicBool::new(false) }
    }

    pub fn lista(&self) -> Vec<Item> {
        self.itens.lock().unwrap().clone()
    }

    pub fn achar(&self, funcao: &str, id: &str) -> Option<Item> {
        self.itens.lock().unwrap().iter().find(|i| i.e(funcao, id)).cloned()
    }

    /// Muda a fila e a guarda. Sem disco, ela vale até o motor fechar.
    fn mudar<T>(&self, f: impl FnOnce(&mut Vec<Item>) -> T) -> T {
        let mut g = self.itens.lock().unwrap();
        let antes = g.clone();
        let r = f(&mut g);
        if *g != antes {
            let tmp = self.arquivo.with_extension("json.tmp");
            let _ = std::fs::write(&tmp, serde_json::to_vec_pretty(&*g).unwrap_or_default())
                .and_then(|()| std::fs::rename(&tmp, &self.arquivo));
        }
        r
    }

    /// Entra no fim, ou volta a valer no lugar em que estava.
    pub fn entrar(&self, funcao: &str, id: &str) {
        self.mudar(|l| match l.iter_mut().find(|i| i.e(funcao, id)) {
            Some(i) => (i.pausado, i.erro) = (false, String::new()),
            None => l.push(Item { funcao: funcao.into(), id: id.into(), ..Default::default() }),
        });
    }

    pub fn sair(&self, funcao: &str, id: &str) -> Option<Item> {
        self.mudar(|l| l.iter().position(|i| i.e(funcao, id)).map(|p| l.remove(p)))
    }

    /// Para e fica na fila. `erro` vazio = foi a pessoa que pediu.
    fn pausar(&self, funcao: &str, id: &str, erro: &str, feitos: u64) -> bool {
        self.mudar(|l| match l.iter_mut().find(|i| i.e(funcao, id)) {
            Some(i) => {
                (i.pausado, i.comecou, i.erro) = (true, false, erro.into());
                i.feitos = i.feitos.max(feitos);
                true
            }
            None => false,
        })
    }

    fn marcar_comecou(&self, funcao: &str, id: &str) -> bool {
        self.mudar(|l| l.iter_mut().find(|i| i.e(funcao, id) && !i.pausado).map(|i| i.comecou = true).is_some())
    }

    /// O primeiro que não está pausado; sem nenhum, a thread da fila termina (decidido com a fila travada, para um pedido novo não
    /// ficar sem ninguém).
    fn proximo(&self) -> Option<Item> {
        let g = self.itens.lock().unwrap();
        let i = g.iter().find(|i| !i.pausado).cloned();
        if i.is_none() {
            self.andando.store(false, Ordering::SeqCst);
        }
        i
    }

    /// `true` = quem chama abre a thread.
    fn precisa_de_thread(&self) -> bool {
        let g = self.itens.lock().unwrap();
        g.iter().any(|i| !i.pausado) && !self.andando.swap(true, Ordering::SeqCst)
    }

    /// Este espera a vez?
    pub fn espera(&self, funcao: &str, id: &str) -> bool {
        self.achar(funcao, id).is_some_and(|i| !i.pausado && !i.comecou)
    }

    /// O andamento de um que está parado na fila, para a tela mostrar depois de reabrir o motor.
    pub fn parado(&self, funcao: &str, id: &str) -> Option<Andamento> {
        let i = self.achar(funcao, id).filter(|i| i.pausado)?;
        let erro = if i.erro.is_empty() { "cancelado: pausado, continua de onde parou".into() } else { i.erro };
        Some(Andamento { feitos: i.feitos, erro, ..Default::default() })
    }
}

impl Nucleo {
    /// Põe a fila para andar, se há o que baixar e ninguém cuidando dela.
    pub(crate) fn tocar_a_fila(self: &Arc<Self>) {
        if !self.fila_downloads.precisa_de_thread() {
            return;
        }
        let fraco = Arc::downgrade(self);
        let r = std::thread::Builder::new().name("fila de downloads".into()).spawn(move || {
            loop {
                let Some(n) = fraco.upgrade() else { return };
                let Some(i) = n.fila_downloads.proximo() else { return };
                if n.passo_da_fila(&i) {
                    drop(n);
                    std::thread::sleep(Duration::from_millis(300));
                }
            }
        });
        if r.is_err() {
            self.fila_downloads.andando.store(false, Ordering::SeqCst);
        }
    }

    /// Cuida do primeiro da fila. `true` = nada mudou: olhe de novo daqui a pouco.
    fn passo_da_fila(self: &Arc<Self>, i: &Item) -> bool {
        let fila = &self.fila_downloads;
        let Some((pronto, a)) = self.andamento_de(&i.funcao, &i.id) else {
            // o modelo não existe mais (saiu do cadastro)
            fila.sair(&i.funcao, &i.id);
            return false;
        };
        if a.andando {
            return true; // baixando, ou ainda parando de um cancelamento
        }
        if pronto {
            fila.sair(&i.funcao, &i.id);
            return false;
        }
        if i.comecou {
            let erro = if a.erro.is_empty() { "o download parou antes de terminar: continue de onde parou".into() } else { a.erro };
            // "cancelado" = foi a pessoa: quem cancelou já tirou ou pausou o item
            fila.pausar(&i.funcao, &i.id, if erro.starts_with("cancelado") { "" } else { &erro }, a.feitos);
            return false;
        }
        // outro da mesma função ainda está parando: os modelos dela dividem arquivos
        let ocupada =
            |l: ex::ListaBaixaveis| l.modelos.iter().any(|b| b.id != i.id && matches!(b.estado.as_str(), "baixando" | "conferindo"));
        if self.baixaveis(&i.funcao).is_ok_and(ocupada) {
            return true;
        }
        // marca antes: assim ninguém vê o modelo como "ausente" entre a fila e o download
        if !fila.marcar_comecou(&i.funcao, &i.id) {
            return false; // pausaram agora
        }
        match self.comecar_download(&i.funcao, &i.id) {
            Err(e) => {
                self.comp
                    .registro
                    .publicar(json!({ "tipo": "download", "acao": "recusado", "funcao": i.funcao, "modelo": i.id, "erro": e.mensagem }));
                fila.pausar(&i.funcao, &i.id, &e.mensagem, 0);
                self.recusados.lock().unwrap().insert(format!("{}:{}", i.funcao, i.id), e);
            }
            // cancelaram ou pausaram enquanto começava
            Ok(()) if fila.achar(&i.funcao, &i.id).is_none_or(|x| x.pausado) => self.parar_download(&i.funcao, &i.id),
            Ok(()) => {}
        }
        false
    }

    /// Para, e fica na fila para continuar quando a pessoa quiser.
    pub fn pausar_baixar(&self, funcao: &str, id: &str) -> Result<(), Falha> {
        let feitos = self.andamento_de(funcao, id).map_or(0, |x| x.1.feitos);
        if !self.fila_downloads.pausar(funcao, id, "", feitos) {
            return Err(Falha::nova(ex::CodigoErro::ModeloInexistente, "este modelo não está baixando"));
        }
        self.parar_download(funcao, id);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_fila_segue_a_ordem_e_sobrevive_ao_fechar() {
        let dir = std::env::temp_dir().join(format!("motor-fila-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = FilaDownloads::abrir(&dir);
        for (funcao, id) in [("imagem", "a"), ("3d", "x"), ("imagem", "b"), ("imagem", "a")] {
            f.entrar(funcao, id);
        }
        assert_eq!(f.lista().len(), 3, "pedir de novo não repete");
        assert!(f.espera("imagem", "a") && f.marcar_comecou("imagem", "a") && !f.espera("imagem", "a"));
        // pausado cede a vez, e diz quanto veio
        assert!(f.pausar("imagem", "a", "", 70));
        assert_eq!(f.proximo().unwrap().id, "x");
        assert!(!f.marcar_comecou("imagem", "a"), "pausado não começa");
        f.marcar_comecou("3d", "x");
        let f = FilaDownloads::abrir(&dir);
        assert_eq!(
            f.lista().iter().map(|i| (i.id.as_str(), i.pausado, i.comecou)).collect::<Vec<_>>(),
            [("a", true, false), ("x", false, false), ("b", false, false)]
        );
        let p = f.parado("imagem", "a").unwrap();
        assert!(p.feitos == 70 && p.erro.starts_with("cancelado") && f.parado("3d", "x").is_none());
        // continuar volta ao lugar em que estava
        f.entrar("imagem", "a");
        assert_eq!(f.proximo().unwrap().id, "a");
        assert!(f.sair("imagem", "a").is_some() && f.sair("imagem", "a").is_none());
        // uma falha fica com o motivo
        f.pausar("3d", "x", "falta espaço no disco: 5 GB", 0);
        assert!(f.parado("3d", "x").unwrap().erro.starts_with("falta espaço"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uma_thread_so_e_ela_para_com_a_fila_vazia() {
        let f = FilaDownloads { arquivo: PathBuf::from("nao-existe/x.json"), itens: Mutex::default(), andando: AtomicBool::new(false) };
        assert!(!f.precisa_de_thread());
        f.entrar("som", "a");
        assert!(f.precisa_de_thread() && !f.precisa_de_thread());
        f.sair("som", "a");
        assert!(f.proximo().is_none());
        f.entrar("som", "b");
        assert!(f.precisa_de_thread());
    }
}
