//! O cabelo de uma peça 3D em tiras com transparência e ossos, para jogo; e abrir uma peça no Blender. Quem trabalha é o
//! `recursos/blender/cabelo.py`, no Blender da pessoa, sem janela (docs/CABELO.md).

use super::*;
use crate::movimento::blender;
use std::process::{Command, Stdio};

const SCRIPT: &str = include_str!("../../../recursos/blender/cabelo.py");
const PRAZO_CABELO: Duration = Duration::from_secs(15 * 60);
pub(super) const FBX: &str = "cabelo.fbx";
/// Abre a peça num arquivo vazio; o caminho vem depois do `--`.
const ABRIR: &str = "import bpy,sys\nfor o in list(bpy.data.objects): bpy.data.objects.remove(o, do_unlink=True)\nbpy.ops.import_scene.gltf(filepath=sys.argv[-1])\n";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detalhe {
    #[default]
    Detalhado,
    Leve,
}

impl Detalhe {
    fn nome(self) -> &'static str {
        match self {
            Detalhe::Detalhado => "detalhado",
            Detalhe::Leve => "leve",
        }
    }
}

/// O que saiu, contado pelo script.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Tiras {
    pub tiras: u32,
    /// grupos de mechas que balançam; 0 = cabelo curto, preso só à cabeça
    pub correntes: u32,
    pub ossos: u32,
    pub textura: u32,
    /// 0 a 1: quanto da peça original tem tira por perto
    pub cobertura: f32,
    pub antes_triangulos: u64,
}

fn interno(m: impl std::fmt::Display) -> Falha {
    Falha::interna(m.to_string())
}

impl Tresd {
    /// O Blender que a pessoa apontou na tela Animação, ou o mais novo instalado.
    fn blender(&self) -> Result<PathBuf, Falha> {
        let dados = self.pasta.parent().unwrap_or(&self.pasta);
        blender::pronto(&dados.join("movimento")).map_err(|m| Falha::nova(ex::CodigoErro::ModeloIndisponivel, m).com_motivo("sem_blender"))
    }

    /// Faz a versão em tiras de uma peça pronta que seja só um cabelo. A original fica como está.
    pub fn tiras_de_cabelo(self: &Arc<Self>, id: &str, detalhe: Detalhe, origem: &str) -> Result<Tarefa3d, Falha> {
        let t = self.tarefa(id).ok_or_else(|| invalido("esta tarefa 3D não existe"))?;
        if !t.pode_virar_tiras() {
            return Err(invalido("só dá para fazer tiras de uma peça pronta que ainda não seja uma versão leve nem de tiras: parta da original"));
        }
        self.blender()?;
        let caminho = self.arquivo(id, "modelo.glb").ok_or_else(|| invalido("o modelo desta tarefa não está mais na pasta"))?;
        let glb = std::fs::read(&caminho).map_err(|e| interno(format!("não deu para ler {}: {e}", caminho.display())))?;
        // de onde a peça veio segue junto: a licença dela continua valendo
        let modelo = if t.pedido.provedor == LOCAL { t.pedido.modelo } else { format!("{}:{}", t.pedido.provedor, t.pedido.modelo) };
        let q = Pedido3d { tipo: Tipo::Cabelo, provedor: LOCAL.into(), modelo, prompt: t.pedido.prompt, detalhe, ..Default::default() };
        self.criar_com(q, &Arquivos { malha: Some(glb), ..Default::default() }, origem)
    }

    /// Abre a peça pronta no Blender e volta na hora. O que a pessoa salvar lá não mexe na tarefa.
    pub fn abrir_no_blender(&self, id: &str) -> Result<(), Falha> {
        let glb = self.arquivo(id, "modelo.glb").ok_or_else(|| invalido("esta peça ainda não está pronta"))?;
        let mut cmd = Command::new(self.blender()?);
        cmd.arg("--python-expr").arg(ABRIR).arg("--").arg(glb);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        cmd.spawn().map(|_| ()).map_err(|e| interno(format!("o Blender não abriu: {e}")))
    }

    pub(super) fn rodar_cabelo(&self, t: &Tarefa3d, parar: &dyn Fn() -> bool) -> Result<(), Falha> {
        let pasta = self.pasta_da_tarefa(&t.id);
        let entrada = std::fs::read(pasta.join("entrada.glb")).map_err(|e| interno(format!("o modelo da tarefa não abre: {e}")))?;
        let antes_triangulos = glb::conferir(&entrada).map(|r| r.triangulos).unwrap_or_default();
        self.andar(&t.id, "abrindo o Blender", Some(0.01));
        let [script, resultado, andamento] = ["cabelo.py", "cabelo.json", "andamento.txt"].map(|n| pasta.join(n));
        std::fs::write(&script, SCRIPT).map_err(|e| interno(format!("não deu para gravar {}: {e}", script.display())))?;
        let mut cmd = Command::new(self.blender()?);
        cmd.args(["--background", "--factory-startup", "--disable-autoexec", "--python"]).arg(&script).arg("--");
        cmd.arg("--glb").arg(pasta.join("entrada.glb")).arg("--pasta").arg(&pasta).args(["--detalhe", t.pedido.detalhe.nome()]);
        cmd.arg("--resultado").arg(&resultado).arg("--andamento").arg(&andamento);
        let r = blender::esperar(cmd, PRAZO_CABELO, &mut || {
            if let Some((p, etapa)) = std::fs::read_to_string(&andamento).ok().as_deref().and_then(|s| s.split_once(' '))
                && let Ok(p) = p.parse::<f32>()
            {
                self.andar(&t.id, etapa, Some(p * 0.97));
            }
            !parar()
        });
        let v = std::fs::read(&resultado).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        for f in [&script, &resultado, &andamento] {
            let _ = std::fs::remove_file(f);
        }
        if parar() {
            return Err(Falha::nova(ex::CodigoErro::Cancelado, "cancelada: o Blender foi fechado"));
        }
        r.map_err(interno)?;
        let v = v.ok_or_else(|| interno("o Blender fechou sem fazer as tiras"))?;
        if v["ok"].as_bool() != Some(true) {
            return Err(Falha::nova(ex::CodigoErro::MidiaInvalida, v["erro"].as_str().unwrap_or("o Blender não conseguiu fazer as tiras")));
        }
        let tiras = Tiras { antes_triangulos, ..serde_json::from_value(v).map_err(|e| interno(format!("o resultado do Blender não abre: {e}")))? };
        self.mudar(&t.id, |t| t.tiras = Some(tiras));
        Ok(())
    }
}
