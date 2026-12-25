//! O token pessoal do Hugging Face, guardado em `dados\huggingface.token` criptografado pelo Windows (DPAPI)
//! para o usuário atual: copiar a pasta para outra máquina (ou ler o arquivo com outro usuário) não revela o
//! token. Nunca vai para o `config.json`, nem volta para a tela — ela só sabe se há token e de quem é.

use std::path::{Path, PathBuf};

pub fn caminho_token(dados: &Path) -> PathBuf {
    dados.join("huggingface.token")
}

/// (conta do Hugging Face, token).
pub fn ler(dados: &Path) -> Option<(String, String)> {
    let cifrado = std::fs::read(caminho_token(dados)).ok()?;
    let claro = String::from_utf8(abrir(&cifrado)?).ok()?;
    let (conta, token) = claro.split_once('\n')?;
    let token = token.trim();
    (!token.is_empty()).then(|| (conta.to_string(), token.to_string()))
}

pub fn ler_token(dados: &Path) -> Option<String> {
    ler(dados).map(|(_, t)| t)
}

/// Guarda o token junto com o nome da conta (a tela mostra de quem é sem consultar o site).
pub fn gravar_token(dados: &Path, conta: &str, token: &str) -> Result<(), String> {
    let claro = format!("{}\n{}", conta.replace('\n', " "), token.trim());
    let cifrado = fechar(claro.as_bytes()).ok_or("o Windows não conseguiu criptografar o token")?;
    std::fs::write(caminho_token(dados), cifrado).map_err(|e| format!("não deu para gravar o token: {e}"))
}

pub fn apagar_token(dados: &Path) -> Result<(), String> {
    apagar(&caminho_token(dados))
}

/// Um segredo qualquer (as chaves dos provedores online) num arquivo criptografado pelo Windows (DPAPI) para o
/// usuário atual. `None` = não existe ou não abre (outro usuário, outra máquina).
pub fn ler_segredo(caminho: &Path) -> Option<String> {
    let cifrado = std::fs::read(caminho).ok()?;
    let claro = String::from_utf8(abrir(&cifrado)?).ok()?;
    let claro = claro.trim().to_string();
    (!claro.is_empty()).then_some(claro)
}

pub fn gravar_segredo(caminho: &Path, claro: &str) -> Result<(), String> {
    if let Some(pasta) = caminho.parent() {
        std::fs::create_dir_all(pasta).map_err(|e| format!("não deu para criar {}: {e}", pasta.display()))?;
    }
    let cifrado = fechar(claro.trim().as_bytes()).ok_or("o Windows não conseguiu criptografar a chave")?;
    std::fs::write(caminho, cifrado).map_err(|e| format!("não deu para gravar a chave: {e}"))
}

pub fn apagar(caminho: &Path) -> Result<(), String> {
    match std::fs::remove_file(caminho) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("não deu para apagar {}: {e}", caminho.display())),
    }
}

#[cfg(windows)]
fn dpapi(dados: &[u8], cifrar: bool) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    let entrada = CRYPT_INTEGER_BLOB { cbData: dados.len() as u32, pbData: dados.as_ptr() as *mut u8 };
    let mut saida = CRYPT_INTEGER_BLOB::default();
    // SAFETY: a entrada aponta para `dados`, vivo durante a chamada (a API só lê); a saída é alocada pelo
    // sistema com LocalAlloc, copiada e liberada com LocalFree logo abaixo.
    unsafe {
        let r = if cifrar {
            CryptProtectData(&entrada, windows::core::w!("motor-llm"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida)
        } else {
            CryptUnprotectData(&entrada, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida)
        };
        r.ok()?;
        let v = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(saida.pbData as *mut core::ffi::c_void)));
        Some(v)
    }
}

#[cfg(windows)]
fn fechar(claro: &[u8]) -> Option<Vec<u8>> {
    dpapi(claro, true)
}

#[cfg(windows)]
fn abrir(cifrado: &[u8]) -> Option<Vec<u8>> {
    dpapi(cifrado, false)
}

#[cfg(not(windows))]
fn fechar(claro: &[u8]) -> Option<Vec<u8>> {
    Some(claro.to_vec())
}

#[cfg(not(windows))]
fn abrir(cifrado: &[u8]) -> Option<Vec<u8>> {
    Some(cifrado.to_vec())
}

#[cfg(test)]
mod testes {
    #[test]
    fn token_vai_e_volta_e_nao_fica_em_claro() {
        let pasta = std::env::temp_dir().join(format!("motor-llm-teste-token-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        assert_eq!(super::ler_token(&pasta), None);
        super::gravar_token(&pasta, "fulano", " hf_exemplo123 ").unwrap();
        assert_eq!(super::ler_token(&pasta).as_deref(), Some("hf_exemplo123"));
        assert_eq!(super::ler(&pasta), Some(("fulano".to_string(), "hf_exemplo123".to_string())));
        let bruto = std::fs::read(super::caminho_token(&pasta)).unwrap();
        #[cfg(windows)]
        assert!(!bruto.windows(13).any(|j| j == b"hf_exemplo123"), "o token ficou em claro no arquivo");
        super::apagar_token(&pasta).unwrap();
        assert_eq!(super::ler_token(&pasta), None);
        super::apagar_token(&pasta).unwrap(); // apagar de novo não é erro
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
