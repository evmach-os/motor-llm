//! A extensão do VS Code (`clientes/vscode`): vai dentro do motor, que a empacota (.vsix) e instala.

use serde_json::{Value, json};
use std::io::{Cursor, Write};
use std::path::PathBuf;

const PACOTE: &str = include_str!("../../clientes/vscode/package.json");
const ARQUIVOS: [(&str, &str); 4] = [
    ("extensao.js", include_str!("../../clientes/vscode/extensao.js")),
    ("conversao.js", include_str!("../../clientes/vscode/conversao.js")),
    ("README.md", include_str!("../../clientes/vscode/README.md")),
    ("LICENSE.txt", include_str!("../../LICENSE")),
];
const ID: &str = "evmach.motor-llm";

/// A versão da extensão que vem neste motor: a do próprio motor.
pub fn versao() -> &'static str {
    crate::VERSAO_MOTOR
}

/// O pacote que o VS Code instala: um zip com o manifesto dele e a pasta `extension`.
pub fn vsix() -> Result<Vec<u8>, String> {
    let mut p: Value = serde_json::from_str(PACOTE).map_err(|e| e.to_string())?;
    p["version"] = versao().into();
    let campo = |c: &str| p[c].as_str().unwrap_or_default().replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let manifesto = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="pt-BR" Id="{}" Version="{}" Publisher="{}"/>
    <DisplayName>{}</DisplayName>
    <Description xml:space="preserve">{}</Description>
    <Categories>AI,Chat</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="{}"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="ui,workspace"/>
    </Properties>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
  </Assets>
</PackageManifest>"#,
        campo("name"),
        campo("version"),
        campo("publisher"),
        campo("displayName"),
        campo("description"),
        p["engines"]["vscode"].as_str().unwrap_or_default(),
    );
    let tipos = r#"<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".txt" ContentType="text/plain"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>"#;
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    let mut por = |nome: &str, texto: &str| -> Result<(), String> {
        z.start_file(nome, o).map_err(|e| e.to_string())?;
        z.write_all(texto.as_bytes()).map_err(|e| e.to_string())
    };
    por("[Content_Types].xml", tipos)?;
    por("extension.vsixmanifest", &manifesto)?;
    por("extension/package.json", &serde_json::to_string_pretty(&p).map_err(|e| e.to_string())?)?;
    for (nome, texto) in ARQUIVOS {
        por(&format!("extension/{nome}"), texto)?;
    }
    Ok(z.finish().map_err(|e| e.to_string())?.into_inner())
}

/// O comando `code` desta máquina.
fn comando() -> Option<PathBuf> {
    if cfg!(windows) {
        ["LOCALAPPDATA", "ProgramFiles"]
            .iter()
            .filter_map(std::env::var_os)
            .flat_map(|p| {
                ["Programs/Microsoft VS Code", "Microsoft VS Code"].map(|d| PathBuf::from(&p).join(d).join("bin").join("code.cmd"))
            })
            .find(|p| p.is_file())
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?).map(|p| p.join("code")).find(|p| p.is_file())
    }
}

fn rodar(args: &[&str]) -> Result<String, String> {
    let code = comando().ok_or("não achei o VS Code nesta máquina: baixe a extensão e use “Instalar do VSIX…” no VS Code")?;
    let mut c = std::process::Command::new(code);
    c.args(args).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // sem janela de console
    }
    let s = c.output().map_err(|e| format!("o VS Code não respondeu: {e}"))?;
    if s.status.success() {
        Ok(String::from_utf8_lossy(&s.stdout).into_owned())
    } else {
        Err(format!("o VS Code recusou: {}", String::from_utf8_lossy(&s.stderr).trim()))
    }
}

/// Há VS Code aqui? Qual versão da extensão está nele?
pub fn situacao() -> Value {
    let instalada = rodar(&["--list-extensions", "--show-versions"])
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix(ID)?.strip_prefix('@').map(String::from)));
    json!({ "vscode": comando().is_some(), "instalada": instalada, "versao": versao() })
}

/// Instala (ou atualiza) a extensão no VS Code desta máquina.
pub fn instalar(pasta: &std::path::Path) -> Result<(), String> {
    let arquivo = pasta.join(format!("motor-llm-{}.vsix", versao()));
    std::fs::write(&arquivo, vsix()?).map_err(|e| format!("não deu para gravar {}: {e}", arquivo.display()))?;
    let r = rodar(&["--install-extension", &arquivo.to_string_lossy(), "--force"]);
    let _ = std::fs::remove_file(&arquivo);
    r.map(|_| ())
}

#[cfg(test)]
mod testes {
    #[test]
    fn o_pacote_abre_e_tem_o_que_o_vs_code_procura() {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(super::vsix().unwrap())).unwrap();
        for n in
            ["[Content_Types].xml", "extension.vsixmanifest", "extension/package.json", "extension/extensao.js", "extension/conversao.js"]
        {
            assert!(z.by_name(n).is_ok(), "{n}");
        }
        let p: serde_json::Value = serde_json::from_reader(z.by_name("extension/package.json").unwrap()).unwrap();
        assert_eq!(p["version"], super::versao());
    }
}
