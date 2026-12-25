//! Leva a animação ao Blender da pessoa: acha o programa, abre com a animação ou grava um arquivo NOVO com o personagem
//! animado. Quem trabalha lá dentro é o `recursos/blender/movimento.py`; o arquivo do personagem nunca é gravado.

use super::Movimento;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const SCRIPT: &str = include_str!("../../../recursos/blender/movimento.py");
/// Abrir um personagem grande e gravar o FBX dele.
const PRAZO: Duration = Duration::from_secs(10 * 60);
const MINIMA: (u32, u32) = (4, 2);
const PERSONAGENS: [&str; 5] = ["blend", "glb", "gltf", "vrm", "fbx"];
const SAIDAS: [&str; 3] = ["blend", "glb", "fbx"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Blender {
    pub caminho: PathBuf,
    /// pela pasta onde está; `None` = não dá para saber sem abrir
    pub versao: Option<(u32, u32)>,
    /// foi a pessoa que apontou?
    pub escolhido: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Escolha {
    caminho: PathBuf,
}

/// O que fazer com uma animação pronta.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Levar {
    /// .blend, .glb, .gltf, .vrm ou .fbx; vazio = um arquivo vazio, só com o esqueleto da animação
    pub personagem: String,
    /// qual esqueleto, quando há mais de um; vazio = o script escolhe
    pub armadura: String,
    /// vazio = abrir no Blender; senão, o arquivo novo
    pub saida: String,
}

fn escolha(pasta: &Path) -> PathBuf {
    pasta.join("blender.json")
}

fn achados(pasta: &Path) -> Vec<Blender> {
    let dela: Escolha = std::fs::read(escolha(pasta)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut v: Vec<Blender> = Vec::new();
    let com_escolha = dela.caminho.is_file().then_some((dela.caminho, true));
    for (p, escolhido) in com_escolha.into_iter().chain(instalados().into_iter().map(|p| (p, false))) {
        if !v.iter().any(|b| b.caminho.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
            v.push(Blender { versao: versao_da_pasta(&p), caminho: p, escolhido });
        }
    }
    v.sort_by_key(|b| (!b.escolhido, std::cmp::Reverse(b.versao)));
    v
}

/// O programa que se usa, já conferida a versão. `pasta`: a do movimento, onde fica a escolha da pessoa.
pub fn pronto(pasta: &Path) -> Result<PathBuf, String> {
    let b = achados(pasta).into_iter().next().ok_or("o Blender não foi achado neste computador: instale-o ou aponte o blender.exe na tela Animação")?;
    match b.versao.filter(|v| *v < MINIMA) {
        Some(v) => Err(format!("este é o Blender {}.{}: é preciso o {}.{} ou mais novo", v.0, v.1, MINIMA.0, MINIMA.1)),
        None => Ok(b.caminho),
    }
}

impl Movimento {
    /// Os que há neste computador; o primeiro é o que se usa: o apontado pela pessoa, ou o mais novo.
    pub fn blenders(&self) -> Vec<Blender> {
        achados(&self.pasta)
    }

    pub fn escolher_blender(&self, caminho: &str) -> Result<(), String> {
        let p = PathBuf::from(caminho.trim());
        let certo = p.is_absolute() && p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("blender.exe"));
        if !certo {
            return Err("escolha o blender.exe, na pasta onde o Blender está instalado".into());
        }
        std::fs::create_dir_all(&self.pasta)
            .and_then(|()| std::fs::write(escolha(&self.pasta), serde_json::to_vec(&Escolha { caminho: p }).unwrap_or_default()))
            .map_err(|e| format!("não deu para guardar a escolha: {e}"))
    }

    /// Abre o Blender e volta na hora, ou grava o arquivo novo e volta com o que o script contou (ossos sem par, avisos).
    pub fn levar_ao_blender(&self, id: &str, l: &Levar) -> Result<Value, String> {
        let t = self.tarefa(id).ok_or("esta tarefa não existe")?;
        let glb = self.arquivo(id, "movimento.glb").ok_or("a animação ainda não está pronta")?;
        let blender = pronto(&self.pasta)?;
        let script = self.pasta.join("movimento.py");
        std::fs::write(&script, SCRIPT).map_err(|e| format!("não deu para gravar {}: {e}", script.display()))?;
        let personagem = match l.personagem.trim() {
            "" => None,
            p => Some(conferir_personagem(p)?),
        };
        let mut cmd = Command::new(&blender);
        let mut args: Vec<std::ffi::OsString> = vec!["--".into(), "--glb".into(), glb.into(), "--nome".into(), t.pedido.nome.clone().into()];
        match &personagem {
            Some(p) => args.extend(["--personagem".into(), p.into()]),
            None => args.push("--so-esqueleto".into()),
        }
        if !l.armadura.trim().is_empty() {
            args.extend(["--armadura".into(), l.armadura.trim().into()]);
        }
        if l.saida.trim().is_empty() {
            cmd.arg("--python").arg(&script).args(args);
            cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            cmd.spawn().map_err(|e| format!("o Blender não abriu: {e}"))?;
            return Ok(serde_json::json!({ "ok": true, "aberto": true }));
        }
        let saida = conferir_saida(l.saida.trim())?;
        let resultado = self.pasta_da_tarefa(id).join("blender.json");
        let _ = std::fs::remove_file(&resultado);
        args.extend(["--saida".into(), saida.into(), "--resultado".into(), resultado.clone().into()]);
        // sem janela, e sem rodar os scripts que o arquivo do personagem trouxer
        cmd.arg("--background").arg("--disable-autoexec").arg("--python").arg(&script).args(args);
        let r = esperar(cmd, PRAZO, &mut || true);
        let v = std::fs::read(&resultado).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        let _ = std::fs::remove_file(&resultado);
        r?;
        let v = v.ok_or("o Blender fechou sem gravar o arquivo")?;
        match v["ok"].as_bool() {
            Some(true) => Ok(v),
            _ => Err(v["erro"].as_str().unwrap_or("o Blender não conseguiu gravar o arquivo").to_string()),
        }
    }
}

/// Roda o Blender sem janela até ele sair. `seguir` é chamada o tempo todo; `false` = fechar já.
pub(crate) fn esperar(mut cmd: Command, prazo: Duration, seguir: &mut dyn FnMut() -> bool) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut filho = cmd.spawn().map_err(|e| format!("o Blender não abriu: {e}"))?;
    let _trabalho = crate::trabalho::Trabalho::com(&filho);
    let ate = Instant::now() + prazo;
    // o código de saída não importa aqui: o motivo está no arquivo de resultado
    while filho.try_wait().map_err(|e| e.to_string())?.is_none() {
        let passou = Instant::now() > ate;
        if passou || !seguir() {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(if passou { format!("o Blender passou de {} minutos e foi fechado", prazo.as_secs() / 60) } else { "cancelada".into() });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn extensao(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn conferir_personagem(p: &str) -> Result<PathBuf, String> {
    let c = PathBuf::from(p);
    if !PERSONAGENS.contains(&extensao(&c).as_str()) {
        return Err("o personagem precisa ser .blend, .glb, .gltf, .vrm ou .fbx".into());
    }
    if c.is_absolute() && c.is_file() { Ok(c) } else { Err(format!("o arquivo do personagem não existe: {p}")) }
}

pub(super) fn conferir_saida(p: &str) -> Result<PathBuf, String> {
    let c = PathBuf::from(p);
    if !SAIDAS.contains(&extensao(&c).as_str()) {
        return Err("o arquivo novo precisa ser .blend, .glb ou .fbx".into());
    }
    if !c.is_absolute() || !c.parent().is_some_and(Path::is_dir) {
        return Err("a pasta do arquivo novo não existe".into());
    }
    if c.exists() {
        return Err("já existe um arquivo com este nome: escolha outro (nada é sobrescrito)".into());
    }
    Ok(c)
}

// ─── achar ───────────────────────────────────────────────────────────────────────────────────────

/// "Blender 4.5" ou "blender-4.5.2-windows-x64" → 4.5
pub(super) fn versao_da_pasta(exe: &Path) -> Option<(u32, u32)> {
    let nome = exe.parent()?.file_name()?.to_string_lossy().to_lowercase();
    let mut n = nome.split_once("blender")?.1.trim_start_matches([' ', '-']).split(['.', '-', ' ']).map(|x| x.parse().ok());
    Some((n.next()??, n.next()??))
}

fn instalados() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        let Some(raiz) = std::env::var_os(var).map(PathBuf::from) else { continue };
        for e in std::fs::read_dir(raiz.join("Blender Foundation")).into_iter().flatten().flatten() {
            v.push(e.path().join("blender.exe"));
        }
        v.push(raiz.join("Steam").join("steamapps").join("common").join("Blender").join("blender.exe"));
    }
    v.extend(do_registro());
    v.extend(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).filter(|p| p.is_absolute()).map(|p| p.join("blender.exe")));
    v.retain(|p| p.is_file());
    v
}

/// O programa que abre os .blend. O registro pode apontar para o `blender-launcher.exe`, que fica ao lado do `blender.exe`.
#[cfg(windows)]
fn do_registro() -> Option<PathBuf> {
    let classe = ler_registro(".blend")?;
    let comando = ler_registro(&format!("{classe}\\shell\\open\\command"))?;
    let exe = comando.trim().strip_prefix('"').and_then(|c| c.split('"').next()).or_else(|| comando.split(" \"").next())?;
    Some(Path::new(exe).with_file_name("blender.exe"))
}

#[cfg(not(windows))]
fn do_registro() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn ler_registro(chave: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HSTRING, PCWSTR};
    let mut b = [0u16; 1024];
    let mut bytes = size_of_val(&b) as u32;
    // SAFETY: `b` tem os `bytes` declarados; a função termina o texto com zero.
    let r = unsafe {
        RegGetValueW(HKEY_CLASSES_ROOT, &HSTRING::from(chave), PCWSTR::null(), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&raw mut bytes))
    };
    let fim = b.iter().position(|c| *c == 0)?;
    (r.is_ok() && fim > 0).then(|| String::from_utf16_lossy(&b[..fim]))
}

// ─── a janela de escolher arquivo ────────────────────────────────────────────────────────────────

/// A janela do Windows para abrir (`video`, `personagem`, `blender`, `modelo-arquivo`, `modelo-pasta`) ou para dar nome ao arquivo novo (`saida`). `None` = a
/// pessoa desistiu.
pub fn escolher_arquivo(tipo: &str, sugestao: &str) -> Result<Option<PathBuf>, String> {
    let (titulo, filtros, salvar): (_, &[(&str, &str)], _) = match tipo {
        "video" => ("Escolher o vídeo", &[("Vídeos", "*.mp4;*.mov;*.m4v;*.webm;*.mkv")], false),
        "personagem" => ("Escolher o personagem", &[("Personagens", "*.blend;*.glb;*.gltf;*.vrm;*.fbx")], false),
        "blender" => ("Onde está o blender.exe", &[("Blender", "blender.exe")], false),
        "modelo-arquivo" => ("Escolher o arquivo do modelo", &[("Modelos", "*.gguf;*.safetensors;*.bin")], false),
        // sem filtros = uma pasta
        "modelo-pasta" => ("Escolher a pasta do modelo", &[], false),
        "saida" => ("Gravar um arquivo novo", &[("Blender", "*.blend"), ("glTF", "*.glb"), ("FBX", "*.fbx")], true),
        _ => return Err("não há o que escolher".into()),
    };
    let sugestao: String = sugestao.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '-' } else { c }).take(80).collect();
    // a janela quer uma linha de execução só dela
    std::thread::spawn(move || janela(titulo, filtros, salvar, &sugestao)).join().unwrap_or_else(|_| Err("a janela de escolha falhou".into()))
}

#[cfg(windows)]
fn janela(titulo: &str, filtros: &[(&str, &str)], salvar: bool, sugestao: &str) -> Result<Option<PathBuf>, String> {
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::{HSTRING, PCWSTR};
    let nomes: Vec<_> = filtros.iter().map(|(n, p)| (HSTRING::from(*n), HSTRING::from(*p))).collect();
    let tipos: Vec<_> = nomes.iter().map(|(n, p)| COMDLG_FILTERSPEC { pszName: PCWSTR(n.as_ptr()), pszSpec: PCWSTR(p.as_ptr()) }).collect();
    let mostrar = || -> windows::core::Result<Option<PathBuf>> {
        // SAFETY: COM aberto nesta linha; os textos vivem até o fim da função; o caminho devolvido é nosso e é solto aqui.
        unsafe {
            let d: IFileDialog = CoCreateInstance(if salvar { &FileSaveDialog } else { &FileOpenDialog }, None, CLSCTX_INPROC_SERVER)?;
            d.SetTitle(&HSTRING::from(titulo))?;
            if tipos.is_empty() {
                d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_PICKFOLDERS)?;
            } else {
                d.SetFileTypes(&tipos)?;
            }
            if salvar {
                // quem recusa o arquivo que já existe é `conferir_saida`: perguntar "substituir?" aqui prometeria o contrário
                d.SetOptions((d.GetOptions()? | FOS_FORCEFILESYSTEM) & !FOS_OVERWRITEPROMPT)?;
                d.SetDefaultExtension(&HSTRING::from("blend"))?;
                d.SetFileName(&HSTRING::from(sugestao))?;
            } else if !tipos.is_empty() {
                d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM)?;
            }
            match d.Show(Some(GetForegroundWindow())) {
                Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
                r => r?,
            }
            let nome = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let texto = nome.to_string();
            CoTaskMemFree(Some(nome.0.cast()));
            Ok(texto.ok().map(PathBuf::from))
        }
    };
    // SAFETY: par com o CoUninitialize logo abaixo, na mesma linha de execução.
    let abriu = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let r = mostrar().map_err(|e| format!("a janela de escolha não abriu: {}", e.message()));
    if abriu.is_ok() {
        unsafe { CoUninitialize() };
    }
    r
}

#[cfg(not(windows))]
fn janela(_: &str, _: &[(&str, &str)], _: bool, _: &str) -> Result<Option<PathBuf>, String> {
    Err("escolher por janela só funciona no Windows: escreva o caminho".into())
}
