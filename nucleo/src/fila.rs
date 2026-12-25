//! A fila das tarefas que rodam uma por vez (imagem, 3D local, som): a maior prioridade sai antes; na mesma, a que chegou antes.
//! Quem já está rodando não é interrompido.

use std::sync::Mutex;

#[derive(Default)]
pub struct Fila(Mutex<Vec<(i32, String)>>);

impl Fila {
    pub fn entrar(&self, id: &str, prioridade: i32) {
        let mut f = self.0.lock().unwrap();
        let i = f.iter().position(|(p, _)| *p < prioridade).unwrap_or(f.len());
        f.insert(i, (prioridade, id.to_string()));
    }

    /// É a vez desta tarefa (se a vaga estiver livre)?
    pub fn e_a_vez(&self, id: &str) -> bool {
        self.0.lock().unwrap().first().is_some_and(|(_, x)| x == id)
    }

    pub fn sair(&self, id: &str) {
        self.0.lock().unwrap().retain(|(_, x)| x != id);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_prioridade_passa_na_frente_e_a_ordem_de_chegada_desempata() {
        let f = Fila::default();
        for (id, p) in [("a", 0), ("b", 0), ("c", 5), ("d", -1), ("e", 5)] {
            f.entrar(id, p);
        }
        let mut ordem = Vec::new();
        for _ in 0..5 {
            let id = ["a", "b", "c", "d", "e"].into_iter().find(|x| f.e_a_vez(x)).unwrap();
            ordem.push(id);
            f.sair(id);
        }
        assert_eq!(ordem, ["c", "e", "a", "b", "d"]);
        assert!(!f.e_a_vez("a"));
    }
}
