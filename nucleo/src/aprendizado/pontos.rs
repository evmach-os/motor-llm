//! Pontos de restauração: uma cópia da tarefa (experiências, registro e ajustes) para voltar atrás. A pessoa cria os
//! dela; o motor cria um sozinho antes de zerar, importar, reprocessar, do primeiro ajuste manual e de VOLTAR a outro
//! ponto (voltar também dá para desfazer).
//!
//! Ficam fora da pasta da tarefa (`dados\aprendizado\_pontos\<modelo>\<tarefa>\`): zerar não os leva junto. Cada um é
//! um `<id>.mllm` — o mesmo arquivo de exportar — com um `<id>.json` que o descreve.

use super::*;

pub(super) const MANUAL: &str = "manual";
pub(super) const ANTES_DE_ZERAR: &str = "antes de zerar";
pub(super) const ANTES_DE_IMPORTAR: &str = "antes de importar";
pub(super) const ANTES_DE_REPROCESSAR: &str = "antes de reprocessar";
pub(super) const ANTES_DE_AJUSTAR: &str = "antes do primeiro ajuste manual";
pub(super) const ANTES_DE_VOLTAR: &str = "antes de voltar a outro ponto";

/// Os automáticos se acumulam sozinhos: ficam só os mais novos. Os da pessoa, nunca saem sem ela pedir.
const MAX_AUTOMATICOS: usize = 10;
const MAX_MANUAIS: usize = 50;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ponto {
    pub id: String,
    pub instante_ms: i64,
    /// "manual" ou por que o motor o criou
    pub motivo: String,
    #[serde(default)]
    pub nome: String,
    pub experiencias: u64,
    #[serde(default)]
    pub ajustes: u32,
    #[serde(default)]
    pub bytes: u64,
}

impl Ponto {
    pub fn automatico(&self) -> bool {
        self.motivo != MANUAL
    }
}

fn id_valido(id: &str) -> bool {
    !id.is_empty() && id.len() < 60 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Da mais nova para a mais antiga.
fn listar(pasta: &Path) -> Vec<Ponto> {
    let mut v: Vec<Ponto> = fs::read_dir(pasta)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice::<Ponto>(&fs::read(e.path()).ok()?).ok())
        .filter(|p| id_valido(&p.id) && pasta.join(format!("{}.mllm", p.id)).exists())
        .collect();
    v.sort_by(|a, b| b.instante_ms.cmp(&a.instante_ms).then(b.id.cmp(&a.id)));
    v
}

fn apagar(pasta: &Path, id: &str) -> io::Result<()> {
    // o json primeiro: sem ele o ponto já não aparece, mesmo que o resto falhe
    for ext in ["json", "mllm"] {
        match fs::remove_file(pasta.join(format!("{id}.{ext}"))) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

impl Aprendizado {
    fn pasta_dos_pontos(&self, t: &Tarefa) -> PathBuf {
        let relativa = t.pasta.strip_prefix(&self.raiz).unwrap_or(&t.pasta);
        self.raiz.join("_pontos").join(relativa)
    }

    fn gravar_ponto(&self, t: &Tarefa, motivo: &str, nome: &str) -> Result<Ponto, String> {
        let pasta = self.pasta_dos_pontos(t);
        let conteudo = t.empacotar()?;
        fs::create_dir_all(&pasta).map_err(|e| erro_disco("criar a pasta dos pontos", &pasta, &e))?;
        let agora = agora_ms();
        let p = Ponto {
            id: format!("p{}-{}", base36(agora.max(0) as u64), base36(CONTADOR.fetch_add(1, Ordering::Relaxed))),
            instante_ms: agora,
            motivo: motivo.into(),
            nome: nome.trim().chars().take(80).collect(),
            experiencias: t.exps.len() as u64,
            ajustes: t.ajustes.opcoes.len() as u32 + u32::from(t.ajustes.exploracao_max.is_some()),
            bytes: conteudo.len() as u64,
        };
        let descricao = serde_json::to_vec_pretty(&p).unwrap_or_default();
        gravar_atomico(&pasta.join(format!("{}.mllm", p.id)), &conteudo, true)
            .and_then(|()| gravar_atomico(&pasta.join(format!("{}.json", p.id)), &descricao, true))
            .map_err(|e| erro_disco("gravar o ponto de restauração", &pasta, &e))?;
        for velho in listar(&pasta).iter().filter(|x| x.automatico()).skip(MAX_AUTOMATICOS) {
            let _ = apagar(&pasta, &velho.id);
        }
        Ok(p)
    }

    /// O ponto que o motor cria sozinho. Tarefa sem nada gravado não tem o que guardar. Se o ponto não grava, a
    /// operação que viria depois não acontece: melhor não zerar do que zerar sem volta.
    pub(super) fn ponto_automatico(&self, t: &mut Tarefa, motivo: &str) -> Result<(), String> {
        if !t.no_disco || (t.exps.is_empty() && t.registro.is_empty() && t.ajustes.vazio()) {
            return Ok(());
        }
        self.gravar_ponto(t, motivo, "").map(|_| ()).map_err(|e| format!("nada foi mudado: {e}"))
    }

    pub fn criar_ponto(&self, modelo: &str, tarefa: &str, nome: &str) -> Result<Ponto, String> {
        self.com_tarefa(modelo, tarefa, |t| {
            if !t.no_disco {
                return Err("a tarefa ainda não tem nada gravado para guardar".into());
            }
            if listar(&self.pasta_dos_pontos(t)).iter().filter(|p| !p.automatico()).count() >= MAX_MANUAIS {
                return Err(format!("já há {MAX_MANUAIS} pontos criados por você nesta tarefa: apague algum antes"));
            }
            self.gravar_ponto(t, MANUAL, nome)
        })
    }

    pub fn pontos(&self, modelo: &str, tarefa: &str) -> Vec<Ponto> {
        // não precisa carregar a tarefa: os pontos valem até com ela zerada
        let arc = self.tarefa_arc(modelo, tarefa);
        let pasta = self.pasta_dos_pontos(&trava(&arc));
        listar(&pasta)
    }

    /// Volta a tarefa ao que era no ponto. O estado de agora vira um ponto antes (dá para desfazer).
    pub fn voltar_ao_ponto(&self, modelo: &str, tarefa: &str, id: &str) -> Result<(), String> {
        if !id_valido(id) {
            return Err("ponto de restauração inválido".into());
        }
        let arc = self.tarefa_arc(modelo, tarefa);
        let pasta = self.pasta_dos_pontos(&trava(&arc));
        let conteudo = fs::read(pasta.join(format!("{id}.mllm"))).map_err(|e| erro_disco("ler o ponto de restauração", &pasta, &e))?;
        self.importar_com(modelo, tarefa, &conteudo, ANTES_DE_VOLTAR)
    }

    pub fn apagar_ponto(&self, modelo: &str, tarefa: &str, id: &str) -> Result<(), String> {
        if !id_valido(id) {
            return Err("ponto de restauração inválido".into());
        }
        let arc = self.tarefa_arc(modelo, tarefa);
        let pasta = self.pasta_dos_pontos(&trava(&arc));
        apagar(&pasta, id).map_err(|e| erro_disco("apagar o ponto de restauração", &pasta, &e))
    }
}
