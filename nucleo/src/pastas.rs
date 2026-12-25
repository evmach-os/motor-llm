//! Onde ficam os dados do app. A própria pasta é o que guarda a escolha, nesta ordem: `dados\` ao lado do executável;
//! `%ProgramData%\Evmach\MotorLLM`; a de antes (`%LOCALAPPDATA%\Evmach\Prototipos\MotorLLM`), só se já tem configuração. Sem
//! nenhuma, o app pergunta (app/src/onde.rs).

use std::path::{Path, PathBuf};

/// `dados\` ao lado do executável, exista ou não.
pub fn ao_lado() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.join("dados"))
}

/// A recomendada, junto das dos outros programas da empresa. `None` fora do Windows.
pub fn compartilhada() -> Option<PathBuf> {
    let base = std::env::var_os("ProgramData").filter(|v| cfg!(windows) && !v.is_empty())?;
    Some(PathBuf::from(base).join("Evmach").join("MotorLLM"))
}

fn de_antes() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Evmach").join("Prototipos").join("MotorLLM"))
}

/// A pasta já escolhida.
pub fn conhecida() -> Option<PathBuf> {
    [ao_lado(), compartilhada()]
        .into_iter()
        .flatten()
        .find(|p| aceita_escrita(p))
        .or_else(|| de_antes().filter(|p| p.join("config.json").is_file() && aceita_escrita(p)))
}

/// Sem ninguém para perguntar (`--sem-janela`): ao lado do executável, se der.
pub fn sem_perguntar() -> PathBuf {
    conhecida()
        .or_else(|| ao_lado().filter(|p| std::fs::create_dir_all(p).is_ok() && aceita_escrita(p)))
        .or_else(de_antes)
        .unwrap_or_else(|| std::env::temp_dir().join("MotorLLM"))
}

/// Dá para gravar nesta pasta, que já existe?
pub fn aceita_escrita(p: &Path) -> bool {
    let teste = p.join(format!(".escrita-{}", std::process::id()));
    let ok = std::fs::write(&teste, b"ok").is_ok();
    let _ = std::fs::remove_file(teste);
    ok
}

/// Cria a pasta escolhida. Fora da pasta do programa, só o usuário atual, os administradores e o sistema entram: o padrão do
/// ProgramData deixaria qualquer usuário do computador ler as conversas.
pub fn criar(p: &Path) -> Result<(), String> {
    let falha = |e: std::io::Error| format!("não deu para criar {}: {e}", p.display());
    if ao_lado().as_deref() == Some(p) {
        std::fs::create_dir_all(p).map_err(falha)?;
    } else {
        if let Some(mae) = p.parent() {
            std::fs::create_dir_all(mae).map_err(falha)?;
        }
        criar_privada(p).map_err(falha)?;
    }
    if aceita_escrita(p) { Ok(()) } else { Err(format!("o Windows não deixa gravar em {}", p.display())) }
}

#[cfg(not(windows))]
fn criar_privada(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)
}

#[cfg(windows)]
fn criar_privada(p: &Path) -> std::io::Result<()> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::Storage::FileSystem::CreateDirectoryW;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{HSTRING, PWSTR};

    // u64: o TOKEN_USER começa com um ponteiro e precisa do alinhamento dele
    let mut b = [0u64; 32];
    // SAFETY: cada ponteiro aponta para uma variável viva daqui; o que o Windows aloca (o texto do SID e o descritor) é
    // solto com LocalFree depois do último uso, e o token, fechado.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token)?;
        let mut usado = 0;
        let lido = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), size_of_val(&b) as u32, &raw mut usado);
        let _ = CloseHandle(token);
        lido?;
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid, &raw mut sid)?;
        let regras = sid.to_string().map(|eu| format!("D:P(A;OICI;FA;;;{eu})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"));
        LocalFree(Some(HLOCAL(sid.0.cast())));
        let regras = regras.map_err(std::io::Error::other)?;
        let mut d = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(regras), SDDL_REVISION_1, &raw mut d, None)?;
        let atributos = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: d.0, bInheritHandle: false.into() };
        let r = CreateDirectoryW(&HSTRING::from(p.as_os_str()), Some(&raw const atributos));
        LocalFree(Some(HLOCAL(d.0)));
        r?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_pasta_privada_aceita_escrita_e_nao_e_criada_duas_vezes() {
        let base = std::env::temp_dir().join(format!("motor-pastas-{}", std::process::id()));
        let p = base.join("Evmach").join("MotorLLM");
        assert!(!aceita_escrita(&p), "ainda não existe");
        criar(&p).unwrap();
        assert!(aceita_escrita(&p));
        assert_eq!(std::fs::read_dir(&p).unwrap().count(), 0, "o teste de escrita não deixa nada");
        #[cfg(windows)]
        assert!(criar(&p).is_err(), "a que já existe não é a que esta pessoa criou agora");
        std::fs::remove_dir_all(base).unwrap();
    }
}
