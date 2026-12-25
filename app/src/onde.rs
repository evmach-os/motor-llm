//! Primeira abertura, sem pasta de dados em lugar nenhum: pergunta onde guardar tudo, antes de gravar qualquer coisa.

use std::path::{Path, PathBuf};

/// A pasta escolhida, já criada. `None` = a pessoa saiu sem escolher, e nada foi criado.
#[cfg(not(windows))]
pub fn perguntar() -> Option<PathBuf> {
    Some(nucleo::pastas::sem_perguntar())
}

#[cfg(windows)]
pub fn perguntar() -> Option<PathBuf> {
    use nucleo::pastas;
    let mut opcoes: Vec<(PathBuf, String)> = Vec::new();
    // se ela existe e não veio em `conhecida`, é de outro usuário deste Windows
    if let Some(p) = pastas::compartilhada().filter(|p| !p.exists()) {
        let t = format!("Na pasta de programas do Windows (recomendado)\n{}{}\nContinua valendo se você mover ou atualizar o programa.", p.display(), livre(&p));
        opcoes.push((p, t));
    }
    if let Some(p) = pastas::ao_lado().filter(|p| p.parent().is_some_and(pastas::aceita_escrita)) {
        let t = format!("Junto com o programa\n{}{}\nPara levar tudo copiando uma pasta só.", p.display(), livre(&p));
        opcoes.push((p, t));
    }
    if opcoes.is_empty() {
        avisar("O Windows não deixa gravar nem no ProgramData nem na pasta do programa. Mova o programa para outra pasta e abra de novo.");
        return None;
    }
    loop {
        let textos: Vec<&str> = opcoes.iter().map(|o| o.1.as_str()).collect();
        let (p, _) = opcoes.get(escolher(&textos)?)?;
        match pastas::criar(p) {
            Ok(()) => return Some(p.clone()),
            Err(e) => avisar(&format!("{e}\n\nEscolha a outra opção.")),
        }
    }
}

/// O espaço livre no disco: os modelos são grandes.
#[cfg(windows)]
fn livre(p: &Path) -> String {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::core::HSTRING;
    let Some(raiz) = p.ancestors().last() else { return String::new() };
    let mut n = 0u64;
    // SAFETY: `n` é uma variável viva daqui.
    let r = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(raiz.as_os_str()), Some(&raw mut n), None, None) };
    if r.is_ok() { format!("  ({} GB livres)", n / 1_000_000_000) } else { String::new() }
}

const TITULO: &str = "EvMach Motor LLM";
const PERGUNTA: &str = "Onde guardar os dados e os modelos?";
const DETALHE: &str = "Configurações, conversas e os modelos baixados ficam nesta pasta. Um modelo pode ocupar mais de 10 GB: veja o espaço livre. \
    A pasta dos modelos pode ser trocada depois, em Configurações.";

/// O número da opção clicada. A janela é a do Windows, com um botão grande por opção.
#[cfg(windows)]
fn escolher(opcoes: &[&str]) -> Option<usize> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Controls::{
        TASKDIALOG_BUTTON, TASKDIALOGCONFIG, TASKDIALOGCONFIG_0, TD_INFORMATION_ICON, TDCBF_CANCEL_BUTTON, TDF_ALLOW_DIALOG_CANCELLATION, TDF_USE_COMMAND_LINKS,
    };
    use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, s, w};
    type Janela = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    const PRIMEIRA: i32 = 100;

    let textos: Vec<HSTRING> = opcoes.iter().map(|t| HSTRING::from(*t)).collect();
    let botoes: Vec<TASKDIALOG_BUTTON> =
        textos.iter().zip(PRIMEIRA..).map(|(t, n)| TASKDIALOG_BUTTON { nButtonID: n, pszButtonText: PCWSTR(t.as_ptr()) }).collect();
    let (titulo, pergunta, detalhe) = (HSTRING::from(TITULO), HSTRING::from(PERGUNTA), HSTRING::from(DETALHE));
    let c = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION,
        dwCommonButtons: TDCBF_CANCEL_BUTTON,
        pszWindowTitle: PCWSTR(titulo.as_ptr()),
        Anonymous1: TASKDIALOGCONFIG_0 { pszMainIcon: TD_INFORMATION_ICON },
        pszMainInstruction: PCWSTR(pergunta.as_ptr()),
        pszContent: PCWSTR(detalhe.as_ptr()),
        cButtons: botoes.len() as u32,
        pButtons: botoes.as_ptr(),
        nDefaultButton: PRIMEIRA,
        cxWidth: 330,
        ..Default::default()
    };
    let mut clicado = 0;
    // SAFETY: a função só existe na versão 6 dos controles, a do manifesto (app/programa.manifest), e tem esta assinatura. Os
    // textos e os botões vivem até o fim desta função.
    let abriu = unsafe {
        LoadLibraryW(w!("comctl32.dll"))
            .ok()
            .and_then(|m| GetProcAddress(m, s!("TaskDialogIndirect")))
            .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Janela>(f))
            .is_some_and(|f| f(&raw const c, &raw mut clicado, std::ptr::null_mut(), std::ptr::null_mut()).is_ok())
    };
    if abriu {
        return usize::try_from(clicado - PRIMEIRA).ok().filter(|n| *n < opcoes.len());
    }
    // sem ela, a caixa comum: uma opção de cada vez
    opcoes.iter().position(|t| caixa(&format!("{PERGUNTA}\n\n{DETALHE}\n\n{t}\n\nUsar esta?"), true))
}

#[cfg(windows)]
fn avisar(texto: &str) {
    caixa(texto, false);
}

/// A caixa de mensagem comum; verdadeiro = "Sim".
#[cfg(windows)]
fn caixa(texto: &str, perguntar: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW};
    use windows::core::HSTRING;
    let estilo = if perguntar { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
    // SAFETY: os dois textos vivem durante a chamada.
    unsafe { MessageBoxW(None, &HSTRING::from(texto), &HSTRING::from(TITULO), estilo) == IDYES }
}
