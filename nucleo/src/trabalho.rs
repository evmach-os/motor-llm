//! Processos filhos que morrem com o motor: um *job* do Windows que encerra o filho quando o motor o solta, inclusive se o
//! motor cair. Só alcança o processo que entrou nele, nunca um de outro programa.

/// Os filhos vivos: a memória que eles usam é do motor (`sistema::uso_do_motor`).
static FILHOS: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

pub fn filhos() -> Vec<u32> {
    FILHOS.lock().unwrap().clone()
}

/// Tira o filho da lista quando o `Trabalho` é solto.
struct Filho(u32);

impl Filho {
    fn novo(pid: u32) -> Self {
        FILHOS.lock().unwrap().push(pid);
        Self(pid)
    }
}

impl Drop for Filho {
    fn drop(&mut self) {
        let mut l = FILHOS.lock().unwrap();
        if let Some(i) = l.iter().position(|p| *p == self.0) {
            l.swap_remove(i);
        }
    }
}

pub struct Trabalho {
    #[cfg(windows)]
    alca: windows::Win32::Foundation::HANDLE,
    _filho: Filho,
}

// SAFETY: a alça de um job pode ser usada e fechada de qualquer thread.
#[cfg(windows)]
unsafe impl Send for Trabalho {}

impl Trabalho {
    #[cfg(windows)]
    pub fn com(filho: &std::process::Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: a alça do job é nossa; `info` tem o tipo e o tamanho declarados; o processo está vivo em `filho`.
        unsafe {
            let t = Trabalho { alca: CreateJobObjectW(None, None).ok()?, _filho: Filho::novo(filho.id()) };
            SetInformationJobObject(t.alca, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32).ok()?;
            AssignProcessToJobObject(t.alca, HANDLE(filho.as_raw_handle())).ok()?;
            Some(t)
        }
    }

    #[cfg(not(windows))]
    pub fn com(filho: &std::process::Child) -> Option<Self> {
        Some(Trabalho { _filho: Filho::novo(filho.id()) })
    }
}

#[cfg(windows)]
impl Drop for Trabalho {
    fn drop(&mut self) {
        // SAFETY: criada em `com`, fechada uma vez.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.alca) };
    }
}
