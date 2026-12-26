//! O que a máquina tem: memória, núcleos, placas; e a prioridade do processo.

use serde::Serialize;

#[derive(Clone, Debug, Serialize, Default)]
pub struct Memoria {
    pub total: u64,
    pub livre: u64,
    /// quanto ainda dá para reservar (RAM + arquivo de paginação)
    pub commit_livre: u64,
}

/// RAM total e livre.
#[cfg(windows)]
pub fn memoria() -> Memoria {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: estrutura do tamanho certo, preenchida pelo sistema.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { Memoria { total: m.ullTotalPhys, livre: m.ullAvailPhys, commit_livre: m.ullAvailPageFile } } else { Memoria::default() }
}

#[cfg(not(windows))]
pub fn memoria() -> Memoria {
    Memoria::default()
}

/// O primeiro destes executáveis que está aberto (`jogo.exe`, sem diferenciar maiúsculas).
#[cfg(windows)]
pub fn processo_aberto(nomes: &[String]) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    if nomes.is_empty() {
        return None;
    }
    let mut p = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: a foto é fechada no fim e a estrutura tem o tamanho declarado.
    unsafe {
        let foto = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut achado = None;
        let mut ha = Process32FirstW(foto, &mut p).is_ok();
        while ha && achado.is_none() {
            let fim = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            let nome = String::from_utf16_lossy(&p.szExeFile[..fim]);
            achado = nomes.iter().find(|n| n.eq_ignore_ascii_case(&nome)).cloned();
            ha = Process32NextW(foto, &mut p).is_ok();
        }
        let _ = CloseHandle(foto);
        achado
    }
}

#[cfg(not(windows))]
pub fn processo_aberto(_nomes: &[String]) -> Option<String> {
    None
}

/// Memória privada do próprio processo (para medir quanto um modelo ocupou ao carregar).
#[cfg(windows)]
pub fn memoria_processo() -> u64 {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
    // SAFETY: estrutura do tamanho declarado em `cb`; o pseudo-handle do processo é sempre válido.
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb) };
    if ok.is_ok() { c.PrivateUsage as u64 } else { 0 }
}

#[cfg(not(windows))]
pub fn memoria_processo() -> u64 {
    0
}

/// A RAM física que um processo ocupa agora.
#[cfg(windows)]
fn ram_do_processo(pid: u32) -> u64 {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut c = PROCESS_MEMORY_COUNTERS { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: a alça é aberta e fechada aqui; a estrutura tem o tamanho declarado em `cb`.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let ok = GetProcessMemoryInfo(p, &mut c, c.cb).is_ok();
        let _ = CloseHandle(p);
        if ok { c.WorkingSetSize as u64 } else { 0 }
    }
}

#[cfg(not(windows))]
fn ram_do_processo(_: u32) -> u64 {
    0
}

/// O que o motor e os programas dele ocupam agora. Uma placa que não deu para medir fica de fora de `vram`.
#[derive(Clone, Debug, Default)]
pub struct UsoDoMotor {
    pub ram: u64,
    pub vram: std::collections::BTreeMap<u32, u64>,
}

/// Medido no máximo a cada meio segundo: a conta da memória pergunta várias vezes seguidas.
pub fn uso_do_motor() -> UsoDoMotor {
    use std::time::{Duration, Instant};
    static ULTIMO: std::sync::Mutex<Option<(Instant, UsoDoMotor)>> = std::sync::Mutex::new(None);
    let mut u = ULTIMO.lock().unwrap();
    if let Some((t, x)) = u.as_ref()
        && t.elapsed() < Duration::from_millis(500)
    {
        return x.clone();
    }
    let mut pids = crate::trabalho::filhos();
    pids.push(std::process::id());
    let x = UsoDoMotor { ram: pids.iter().map(|p| ram_do_processo(*p)).sum(), vram: vram_dos_processos(&pids) };
    *u = Some((Instant::now(), x.clone()));
    x
}

/// `pid_1234_luid_0x00000000_0x0000D3A6_phys_0` → (1234, 0xD3A6 com a parte alta).
fn ler_instancia_da_placa(nome: &str) -> Option<(u32, u64)> {
    let mut p = nome.strip_prefix("pid_")?.split('_');
    let pid = p.next()?.parse().ok()?;
    if p.next()? != "luid" {
        return None;
    }
    let hexa = |s: &str| u64::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).ok();
    let (alta, baixa) = (hexa(p.next()?)?, hexa(p.next()?)?);
    Some((pid, alta << 32 | baixa))
}

/// A memória dedicada de cada placa usada por estes processos, pelos contadores do Windows: o NVML não a informa por processo
/// com o driver de vídeo comum.
#[cfg(windows)]
fn vram_dos_processos(pids: &[u32]) -> std::collections::BTreeMap<u32, u64> {
    let luids = luids_das_placas();
    let Some(usos) = (!luids.is_empty()).then(contadores_da_placa).flatten() else { return Default::default() };
    luids
        .into_iter()
        .map(|(indice, luid)| (indice, usos.iter().filter(|(pid, l, _)| *l == luid && pids.contains(pid)).map(|x| x.2).sum()))
        .collect()
}

#[cfg(not(windows))]
fn vram_dos_processos(_: &[u32]) -> std::collections::BTreeMap<u32, u64> {
    Default::default()
}

/// O número do Windows (LUID) de cada placa do motor, casado pelo nome e, entre iguais, pela ordem.
#[cfg(windows)]
fn luids_das_placas() -> Vec<(u32, u64)> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
    static ACHADOS: std::sync::OnceLock<Vec<(u32, u64)>> = std::sync::OnceLock::new();
    ACHADOS
        .get_or_init(|| {
            let mut do_windows: Vec<(String, u64)> = Vec::new();
            // SAFETY: chamadas COM sem ponteiros nossos; cada interface é solta ao sair do escopo.
            unsafe {
                let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return Vec::new() };
                for i in 0.. {
                    let Ok(d) = f.EnumAdapters1(i).and_then(|a| a.GetDesc1()) else { break };
                    let fim = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
                    let luid = (d.AdapterLuid.HighPart as u32 as u64) << 32 | u64::from(d.AdapterLuid.LowPart);
                    do_windows.push((String::from_utf16_lossy(&d.Description[..fim]).trim().to_string(), luid));
                }
            }
            placas()
                .into_iter()
                .filter_map(|p| {
                    let i = do_windows.iter().position(|(n, _)| *n == p.nome)?;
                    Some((p.indice, do_windows.remove(i).1))
                })
                .collect()
        })
        .clone()
}

/// (processo, placa, bytes) de todos os programas; `None` = o Windows não respondeu.
#[cfg(windows)]
fn contadores_da_placa() -> Option<Vec<(u32, u64, u64)>> {
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW,
    };
    use windows::core::{PCWSTR, w};
    struct Consulta(PDH_HQUERY);
    impl Drop for Consulta {
        fn drop(&mut self) {
            // SAFETY: aberta abaixo, fechada uma vez.
            unsafe { PdhCloseQuery(self.0) };
        }
    }
    // SAFETY: a memória da lista tem o tamanho que o próprio Windows pediu e fica viva até o fim da leitura; os nomes apontam
    // para dentro dela.
    unsafe {
        let mut q = PDH_HQUERY::default();
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut q) != 0 {
            return None;
        }
        let q = Consulta(q);
        let mut c = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(q.0, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut c) != 0 || PdhCollectQueryData(q.0) != 0 {
            return None;
        }
        let (mut bytes, mut itens) = (0u32, 0u32);
        match PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut bytes, &mut itens, None) {
            0 => return Some(Vec::new()),
            PDH_MORE_DATA => {}
            _ => return None,
        }
        // u64 para o alinhamento da estrutura
        let mut memoria = vec![0u64; (bytes as usize).div_ceil(8)];
        let lista = memoria.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut bytes, &mut itens, Some(lista)) != 0 {
            return None;
        }
        let ler = |i: &PDH_FMT_COUNTERVALUE_ITEM_W| {
            let (pid, luid) = ler_instancia_da_placa(&i.szName.to_string().ok()?)?;
            (i.FmtValue.CStatus == 0).then(|| (pid, luid, i.FmtValue.Anonymous.largeValue.max(0) as u64))
        };
        Some(std::slice::from_raw_parts(lista, itens as usize).iter().filter_map(ler).collect())
    }
}

/// Bytes da RAM do processo que o Windows não pode mandar para o arquivo de paginação (D4); 0 = nada travado.
pub static MEMORIA_TRAVADA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// D4 — "pesos travados na RAM": o mínimo do working set do processo vira DURO no tamanho da memória que ele usa
/// (pesos, e as tabelas de embedding que o decode lê da RAM a cada token mesmo com o modelo na placa), com teto
/// de 60% da RAM física. Assim um pico de memória de outro programa não pagina os pesos e a próxima fala não
/// engasga lendo do disco. Chamado a cada mudança de residência; sem modelo (< 512 MB) ou com `travar` falso, solta.
#[cfg(windows)]
pub fn fixar_memoria(travar: bool) -> Result<u64, String> {
    use std::sync::atomic::Ordering;
    use windows::Win32::System::Memory::{QUOTA_LIMITS_HARDWS_MAX_DISABLE, QUOTA_LIMITS_HARDWS_MIN_DISABLE, QUOTA_LIMITS_HARDWS_MIN_ENABLE, SetProcessWorkingSetSizeEx};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let total = memoria().total;
    let usada = memoria_processo();
    let (min, flags) = if !travar || usada < 512 << 20 || total == 0 {
        (1 << 20, QUOTA_LIMITS_HARDWS_MIN_DISABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE)
    } else {
        ((usada + (256 << 20)).min(total * 6 / 10), QUOTA_LIMITS_HARDWS_MIN_ENABLE | QUOTA_LIMITS_HARDWS_MAX_DISABLE)
    };
    let max = total.max(min + (64 << 20));
    // SAFETY: pseudo-handle do próprio processo; mínimo ≤ máximo.
    unsafe { SetProcessWorkingSetSizeEx(GetCurrentProcess(), min as usize, max as usize, flags) }.map_err(|e| format!("travar a memória: {e}"))?;
    let travada = if flags.0 & QUOTA_LIMITS_HARDWS_MIN_ENABLE.0 != 0 { min } else { 0 };
    MEMORIA_TRAVADA.store(travada, Ordering::Relaxed);
    Ok(travada)
}

#[cfg(not(windows))]
pub fn fixar_memoria(_travar: bool) -> Result<u64, String> {
    Ok(0)
}

/// Núcleos físicos (as contas pesadas não ganham com hyper-threading).
pub fn nucleos_fisicos() -> usize {
    let logicos = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformation, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION};
        let mut tam = 0u32;
        // SAFETY: primeira chamada só pede o tamanho; a segunda preenche um buffer desse tamanho.
        unsafe {
            let _ = GetLogicalProcessorInformation(None, &mut tam);
            let n = tam as usize / std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION>();
            if n > 0 {
                let mut buf = vec![SYSTEM_LOGICAL_PROCESSOR_INFORMATION::default(); n];
                if GetLogicalProcessorInformation(Some(buf.as_mut_ptr()), &mut tam).is_ok() {
                    let fisicos = buf.iter().filter(|i| i.Relationship == RelationProcessorCore).count();
                    if fisicos > 0 {
                        return fisicos;
                    }
                }
            }
        }
    }
    logicos
}

/// Uma placa de vídeo que o backend de GPU enxerga.
#[derive(Clone, Debug, Serialize)]
pub struct Placa {
    pub indice: u32,
    pub nome: String,
    pub vram_total: u64,
    pub vram_livre: u64,
    pub arquitetura: String,
}

/// As placas utilizáveis (vazio quando o build não tem GPU).
pub fn placas() -> Vec<Placa> {
    motor::placas()
        .into_iter()
        .map(|p| Placa { indice: p.indice, nome: p.nome, vram_total: p.vram_total, vram_livre: p.vram_livre, arquitetura: p.arquitetura })
        .collect()
}

/// `gpu:0` se há placa e backend; senão `cpu`.
pub fn dispositivo_preferido() -> String {
    if placas().is_empty() { "cpu".into() } else { "gpu:0".into() }
}

/// `cpu` ou `gpu:N` com N entre as placas desta máquina.
pub fn dispositivo_valido(d: &str) -> bool {
    match d.strip_prefix("gpu:") {
        None => d == "cpu",
        Some(n) => n.parse::<u32>().is_ok_and(|n| placas().iter().any(|p| p.indice == n)),
    }
}

/// Prioridade alta (ou normal) do processo. O Windows dá mais fatias de CPU ao motor enquanto ele gera.
pub fn prioridade_alta(ligar: bool) {
    #[cfg(windows)]
    {
        use windows::Win32::System::Threading::{GetCurrentProcess, HIGH_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, SetPriorityClass};
        // SAFETY: o pseudo-handle do próprio processo é sempre válido.
        unsafe {
            let _ = SetPriorityClass(GetCurrentProcess(), if ligar { HIGH_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
        }
    }
    #[cfg(not(windows))]
    let _ = ligar;
}

pub fn humano(b: u64) -> String {
    match b {
        b if b >= 1 << 30 => format!("{:.2} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{:.1} KB", b as f64 / 1024.0),
    }
}

// ─── clock da memória da placa (tarefas agendadas do Windows) ────────────────────────────────────

/// Pasta e nomes das tarefas (as mesmas do `rodar.ps1 -Acao placa-instalar`).
const TAREFA_TRAVAR: &str = r"\EvMach-Prototipos\placa-travar-memoria";
const TAREFA_SOLTAR: &str = r"\EvMach-Prototipos\placa-soltar-memoria";

#[cfg(windows)]
fn sem_janela(c: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

/// As tarefas que travam/soltam o clock da memória estão instaladas?
pub fn tarefas_placa_instaladas() -> bool {
    #[cfg(windows)]
    {
        sem_janela(std::process::Command::new("schtasks").args(["/query", "/tn", TAREFA_TRAVAR])).output().is_ok_and(|s| s.status.success())
    }
    #[cfg(not(windows))]
    false
}

/// Trava (ou solta) o clock da memória da placa disparando a tarefa agendada (sem pedir administrador: a
/// tarefa já tem o privilégio). No decode do Gemma: ~+40% de tokens por segundo na RTX 3080 Ti.
pub fn travar_clock_placa(ligar: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if !tarefas_placa_instaladas() {
            return Err("as tarefas do clock da placa não estão instaladas (Desempenho › Instalar)".into());
        }
        let t = if ligar { TAREFA_TRAVAR } else { TAREFA_SOLTAR };
        let s = sem_janela(std::process::Command::new("schtasks").args(["/run", "/tn", t])).output().map_err(|e| e.to_string())?;
        if s.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&s.stderr).trim().to_string()) }
    }
    #[cfg(not(windows))]
    {
        let _ = ligar;
        Err("só no Windows".into())
    }
}

/// Instala as duas tarefas (pede administrador UMA vez, pelo UAC). Trava no clock de memória que vem
/// depois do maior da lista (o teto do P2, que é o que o driver dá para CUDA).
pub fn instalar_tarefas_placa() -> Result<(), String> {
    #[cfg(windows)]
    {
        let script = r#"
$ErrorActionPreference = 'Stop'
$smi = (Get-Command nvidia-smi).Source
$sel = nvidia-smi --query-gpu=index,compute_cap --format=csv,noheader | ForEach-Object { $c = $_ -split ',\s*'; [pscustomobject]@{ I = $c[0]; Cc = [double]$c[1] } } | Where-Object { $_.Cc -ge 7.5 } | Select-Object -First 1
$clocks = nvidia-smi -i $sel.I -q -d SUPPORTED_CLOCKS | Select-String 'Memory\s*:\s*(\d+)' | ForEach-Object { [int]$_.Matches[0].Groups[1].Value } | Sort-Object -Descending -Unique
$mem = if (@($clocks).Count -gt 1) { @($clocks)[1] } else { @($clocks)[0] }
$u = [Security.Principal.WindowsIdentity]::GetCurrent().Name
$p = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest
$o = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 1)
Register-ScheduledTask -TaskPath '\EvMach-Prototipos\' -TaskName 'placa-travar-memoria' -Action (New-ScheduledTaskAction -Execute $smi -Argument "-i $($sel.I) -lmc $mem") -Principal $p -Settings $o -Force | Out-Null
Register-ScheduledTask -TaskPath '\EvMach-Prototipos\' -TaskName 'placa-soltar-memoria' -Action (New-ScheduledTaskAction -Execute $smi -Argument "-i $($sel.I) -rmc") -Principal $p -Settings $o -Force | Out-Null
"#;
        // o script vai codificado (UTF-16LE em base64): nada de aspas para escapar
        let utf16: Vec<u8> = script.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, utf16);
        let interno = format!("-NoProfile -ExecutionPolicy Bypass -EncodedCommand {b64}");
        let s = sem_janela(std::process::Command::new("powershell").args([
            "-NoProfile",
            "-Command",
            &format!("$p = Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList '{interno}'; exit $p.ExitCode"),
        ]))
        .output()
        .map_err(|e| e.to_string())?;
        if s.status.success() && tarefas_placa_instaladas() { Ok(()) } else { Err("a instalação foi cancelada ou falhou (precisa aceitar o pedido de administrador)".into()) }
    }
    #[cfg(not(windows))]
    Err("só no Windows".into())
}

// ─── iniciar com o Windows ───────────────────────────────────────────────────────────────────────

const CHAVE_RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const VALOR_RUN: &str = "MotorLLM";
/// O nome até a primeira versão pública: sem apagar, o programa abriria duas vezes.
const VALOR_RUN_ANTIGO: &str = "EvMachMotorLLM";

/// Liga/desliga a abertura com o Windows (já na bandeja). Só para este usuário (HKCU), sem administrador.
pub fn iniciar_com_windows(ligar: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let s = if ligar {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" --na-bandeja", exe.display());
            sem_janela(std::process::Command::new("reg").args(["add", CHAVE_RUN, "/v", VALOR_RUN, "/t", "REG_SZ", "/d", &cmd, "/f"])).output()
        } else {
            sem_janela(std::process::Command::new("reg").args(["delete", CHAVE_RUN, "/v", VALOR_RUN, "/f"])).output()
        }
        .map_err(|e| e.to_string())?;
        if s.status.success() || !ligar {
            let _ = sem_janela(std::process::Command::new("reg").args(["delete", CHAVE_RUN, "/v", VALOR_RUN_ANTIGO, "/f"])).output();
        }
        // apagar o que não existe também é "desligado"
        if s.status.success() || !ligar { Ok(()) } else { Err(String::from_utf8_lossy(&s.stderr).trim().to_string()) }
    }
    #[cfg(not(windows))]
    {
        let _ = ligar;
        Ok(())
    }
}

/// Quem ligou a abertura com o Windows no nome antigo passa para o novo, com o caminho deste executável.
pub fn atualizar_inicio_com_windows() {
    #[cfg(windows)]
    {
        let antigo = sem_janela(std::process::Command::new("reg").args(["query", CHAVE_RUN, "/v", VALOR_RUN_ANTIGO])).output();
        if antigo.is_ok_and(|s| s.status.success()) {
            let _ = iniciar_com_windows(true);
        }
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn le_o_nome_do_contador_da_placa() {
        assert_eq!(super::ler_instancia_da_placa("pid_1234_luid_0x00000000_0x0000D3A6_phys_0"), Some((1234, 0xD3A6)));
        assert_eq!(super::ler_instancia_da_placa("pid_9_luid_0x00000001_0x00000002_phys_0"), Some((9, 1 << 32 | 2)));
        assert_eq!(super::ler_instancia_da_placa("_Total"), None);
    }
}
