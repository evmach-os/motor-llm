//! O que o motor de voz local baixa: o programa (audio.cpp), as bibliotecas da NVIDIA e os pesos do VoxCPM2. O mesmo programa
//! gera a música e os efeitos (`som`): ele é baixado uma vez e só sai quando nem a voz nem o som o usam. Tudo de uma
//! versão fixa, com o SHA-256 escrito aqui; um arquivo só ganha o nome final depois de conferido.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;

pub struct Arquivo {
    pub nome: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Licenca {
    pub de: &'static str,
    pub nome: &'static str,
    pub url: &'static str,
}

pub const EXECUTAVEL: &str = "audiocpp_server.exe";

pub const AUDIO_CPP: Arquivo = Arquivo {
    nome: "audio-cpp.zip",
    url: "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.9/audio-v0.9.9-bin-windows-x64-cuda13.3.zip",
    bytes: 289_479_192,
    sha256: "fa125a53e4218e71927d7aaa2e879e0c619fa911a4f56adf2c680632992cd3f0",
};

pub const CUDA: Arquivo = Arquivo {
    nome: "cuda.zip",
    url: "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.9/audio-v0.9.9-cudart-windows-x64-cuda13.3.zip",
    bytes: 575_457_454,
    sha256: "a93baa4b3807e32eac5aa7024fbaff2a7a4091d1b65cfac15b84e91382375c89",
};

pub const Q8: Arquivo = Arquivo {
    nome: "voxcpm2-q8_0.gguf",
    url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/3992b70f14da9eea86d85097c0105619177096c2/VoxCPM2-GGUF/voxcpm2-q8_0.gguf",
    bytes: 2_955_007_488,
    sha256: "8df1faf274e1bdeedef1fd9ddd6aba6632536f66f2e080991d2352af35ceef72",
};

pub const Q4: Arquivo = Arquivo {
    nome: "voxcpm2-q4_k.gguf",
    url: "https://huggingface.co/Enoxis/VoxCPM2-Q4_K-GGUF-jetson/resolve/77458b139de4cab140641a1b4a0b4140a77c8d22/voxcpm2-q4_k.gguf",
    bytes: 1_697_246_240,
    sha256: "bfdd85b0f630be0b022f013a39419bf6f92cfb3a357cf83b1d4cf287f6eae0f4",
};

pub const LICENCAS: [Licenca; 3] = [
    Licenca { de: "VoxCPM2 (OpenBMB)", nome: "Apache-2.0", url: "https://huggingface.co/openbmb/VoxCPM2" },
    Licenca { de: "audio.cpp (ShugoAI)", nome: "Apache-2.0", url: "https://github.com/0xShug0/audio.cpp" },
    Licenca { de: "bibliotecas CUDA (NVIDIA)", nome: "NVIDIA CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" },
];

/// O que sai dos dois zips. As especificações, as ferramentas e os outros programas do pacote ficam de fora.
pub const PROGRAMA: &[(&str, u64, &str)] = &[
    ("LICENSE", 10_468, "3cc2aeaa1aba58eb57d8d539e79a9527dd128f7664ffa1a680be4d63e6813791"),
    ("audiocpp_server.exe", 48_823_808, "24ca003e86470507546e947c59b327a245883759dc58bc87aab4786bcd15f9d7"),
    ("cublas64_13.dll", 51_870_320, "f1d500d0cd892f5b8c6b6cdbffd82d0c55d5f5427215668e7ceb55aeeccc1b63"),
    ("cublasLt64_13.dll", 460_301_424, "b592cd016d7673e9cb97716a22b27c4010ee635377a3ba28f37070a9bdb76a68"),
    ("cudart64_13.dll", 551_024, "b00ca6f53699120da815bf3e06e2e4285fae2f201235b883dcbb50eec51e2a2a"),
    ("cufft64_12.dll", 256_092_784, "35e531c8b4796b1a073948447dba618069fc839ded3da625416dfc7de496c1a1"),
    ("ggml-base.dll", 696_832, "5f84abea901c0f048aa1c5f481bfee91ad4a10c15bbb9dcbbdd98dbc4a54c3f5"),
    ("ggml-cpu-alderlake.dll", 981_504, "8ca6d38c5e22342766880841c1c1b2aedfdef868b70099090f1f53c6f9fa91d5"),
    ("ggml-cpu-cannonlake.dll", 1_084_928, "ffeee76acea7294ca8fe3e7f913de4252f6318aaccc39b02ccf8f0bfd70f979a"),
    ("ggml-cpu-cascadelake.dll", 1_083_904, "715219f2356f4d96ca25c417706086521914589638386b4898bea99d0ec4cc73"),
    ("ggml-cpu-haswell.dll", 983_040, "78407d255233eb4ffe1241315f3f99a14c15b1f713b2beb8b80d317ff221c118"),
    ("ggml-cpu-icelake.dll", 1_083_904, "11e1f5945c94778d8d049e98a9c1b9d5c10d38fe6682d06f933ada97349624b5"),
    ("ggml-cpu-sandybridge.dll", 924_672, "88af362949d14162f88118e56a140955ebd01c1bf25cc09269bc441b21bf042c"),
    ("ggml-cpu-skylakex.dll", 1_084_928, "1148a15389b4a29fb4c594a92f893599765b857131774b4dea9a9c619ad8e691"),
    ("ggml-cpu-sse42.dll", 844_288, "e69f383ab70b449b50fe14926afec07c6c26520b041227066fb5b4c39f9f6cf1"),
    ("ggml-cpu-x64.dll", 845_824, "4a406cd925cf00fb6180da04c7a5608e52deae4ac1fac524ca213a3cd3eb07ac"),
    ("ggml-cuda.dll", 260_331_520, "c05f3e858926251cbf88f3b42b2e54eda900c094b394ed656e84b15f4629fc47"),
    ("ggml.dll", 66_560, "5609ad21e90eaa98afc777b3f4e07930de8bec92e5e64730cd9242422c074e17"),
    ("msvcp140.dll", 557_728, "0f885b509a685d2bbfa652fed26b5fb31d88fbdab0a978c641d1c7b8aa460aa9"),
    ("msvcp140_1.dll", 35_952, "bfad5aef4c63a669e3c140655cdfdf395b6c979b400a447bd5dcb65ed8826c3d"),
    ("msvcp140_2.dll", 280_200, "3ea06f0ee098b4823cb79599df3780e7f23cce52c19aac31d2a0d47efe33a5e9"),
    ("msvcp140_atomic_wait.dll", 50_304, "640b2aefced484d0368eea5bdd06addd0658a3a70a49256e560d6923b404a479"),
    ("msvcp140_codecvt_ids.dll", 31_872, "f2069a52880ec885ee7f0511186100eb7fada0411a2b4948fafea7735b878a18"),
    ("vcruntime140.dll", 124_544, "d5e4d9a3e835fa679450145d6a7d94e36573a509317111904d9b3712c30d9066"),
    ("vcruntime140_1.dll", 49_792, "1f2d41c4aa5db0bc33ebf7b66d72943a817d7ce6cbe880502a9403823633093f"),
    ("vcruntime140_threads.dll", 38_528, "219915cf20822f34d5e7c1fdd4e21ae7f3396881096c51036225fb8f84b47afa"),
];

pub fn hash_de(caminho: &Path, sinal: &AtomicBool) -> Result<String, String> {
    let mut f = std::fs::File::open(caminho).map_err(|e| format!("{}: {e}", caminho.display()))?;
    let (mut h, mut buf) = (Sha256::new(), vec![0u8; 4 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if sinal.load(Ordering::Relaxed) {
            return Err("cancelado".into());
        }
        if n == 0 {
            return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect());
        }
        h.update(&buf[..n]);
    }
}

pub fn do_tamanho(p: &Path, bytes: u64) -> bool {
    p.metadata().is_ok_and(|m| m.is_file() && m.len() == bytes)
}

/// Quanto o programa ocupa aberto.
pub fn bytes_do_programa() -> u64 {
    PROGRAMA.iter().map(|p| p.1).sum()
}

pub fn programa_inteiro(pasta: &Path) -> bool {
    PROGRAMA.iter().all(|(n, b, _)| do_tamanho(&pasta.join(n), *b))
}

/// Tira do zip só os arquivos conhecidos que estão nele, cada um conferido. Os nomes são os nossos.
pub fn abrir_zip(zip: &Path, pasta: &Path) -> Result<(), String> {
    let ruim = |e: &dyn std::fmt::Display| format!("o pacote de voz não abre: {e}");
    std::fs::create_dir_all(pasta).map_err(|e| ruim(&e))?;
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| ruim(&e))?).map_err(|e| ruim(&e))?;
    for (nome, bytes, sha) in PROGRAMA {
        let Ok(f) = z.by_name(nome) else { continue };
        let tmp = pasta.join(format!("{nome}.novo"));
        let mut saida = std::fs::File::create(&tmp).map_err(|e| ruim(&e))?;
        std::io::copy(&mut f.take(bytes + 1), &mut saida).map_err(|e| ruim(&e))?;
        drop(saida);
        if hash_de(&tmp, &AtomicBool::new(false))? != *sha {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{nome} não confere com o original"));
        }
        std::fs::rename(&tmp, pasta.join(nome)).map_err(|e| ruim(&e))?;
    }
    Ok(())
}

// ─── baixar (a voz e o som) ──────────────────────────────────────────────────────────────────────

/// Os zips do programa que ainda não foram abertos.
pub fn pacotes_que_faltam(programa: &Path) -> Vec<&'static Arquivo> {
    [&AUDIO_CPP, &CUDA].into_iter().filter(|a| !pacote_aberto(a, programa)).collect()
}

/// Tudo o que sai deste zip já está na pasta?
pub fn pacote_aberto(a: &Arquivo, programa: &Path) -> bool {
    let cuda = a.nome == CUDA.nome;
    PROGRAMA.iter().filter(|(n, ..)| n.starts_with("cu") == cuda).all(|(n, b, _)| do_tamanho(&programa.join(n), *b))
}

/// O nome que `baixar_arquivo` dá ao que ainda está chegando.
pub fn parcial(novo: &Path) -> PathBuf {
    let mut n = novo.as_os_str().to_owned();
    n.push(".parcial");
    n.into()
}

/// Quanto deste arquivo já está no disco, inteiro ou pela metade.
pub fn ja_veio(novo: &Path) -> u64 {
    [novo.to_path_buf(), parcial(novo)].iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum()
}

/// Baixa (ou continua) para `novo` e confere. `andar` recebe os bytes deste arquivo e a etapa. Não confere = apagado.
pub fn baixar_conferido(a: &Arquivo, novo: &Path, sinal: &AtomicBool, andar: &mut dyn FnMut(u64, &str)) -> Result<(), String> {
    // já inteiro: parou na conferência
    if !do_tamanho(novo, a.bytes) {
        crate::baixar::baixar_arquivo(a.url, None, novo, a.bytes, sinal, |f| andar(f, "baixando"))?;
    }
    andar(a.bytes, "conferindo");
    if !a.sha256.is_empty() && hash_de(novo, sinal)? != a.sha256 {
        let _ = std::fs::remove_file(novo);
        return Err(format!("{} não confere com o original: baixe de novo", a.nome));
    }
    Ok(())
}

/// Os zips têm um lugar só: a voz e o som não os baixam ao mesmo tempo.
fn vez_do_programa(sinal: &AtomicBool) -> Result<MutexGuard<'static, ()>, String> {
    static VEZ: Mutex<()> = Mutex::new(());
    loop {
        match VEZ.try_lock() {
            Ok(g) => return Ok(g),
            Err(TryLockError::Poisoned(p)) => return Ok(p.into_inner()),
            Err(TryLockError::WouldBlock) if sinal.load(Ordering::Relaxed) => return Err("cancelado".into()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// Baixa um dos zips do programa e o abre; se o outro lado (voz ou som) já o trouxe, não faz nada.
pub fn baixar_pacote(
    a: &Arquivo,
    modelos: &Path,
    programa: &Path,
    sinal: &AtomicBool,
    andar: &mut dyn FnMut(u64, &str),
) -> Result<(), String> {
    let _vez = vez_do_programa(sinal)?;
    if pacote_aberto(a, programa) {
        return Ok(());
    }
    let novo = modelos.join(format!("{}.novo", a.nome));
    baixar_conferido(a, &novo, sinal, andar)?;
    andar(a.bytes, "abrindo o pacote");
    abrir_zip(&novo, programa)?;
    std::fs::remove_file(&novo).map_err(|e| format!("disco: {e}"))
}

// ─── quem ainda usa o programa ───────────────────────────────────────────────────────────────────

/// Há pesos da voz (inteiros ou chegando) na pasta dela?
pub fn voz_instalada(modelos: &Path) -> bool {
    // fora o programa e os zips dele, tudo na pasta são pesos
    let do_programa = |n: &str| n == "programa" || n.starts_with(AUDIO_CPP.nome) || n.starts_with(CUDA.nome);
    nomes(modelos).iter().any(|n| !do_programa(n))
}

pub fn tem_arquivos(pasta: &Path) -> bool {
    !nomes(pasta).is_empty()
}

fn nomes(pasta: &Path) -> Vec<String> {
    std::fs::read_dir(pasta).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}

/// Apagar o que já não existe não é erro.
pub fn sumir(r: std::io::Result<()>, p: &Path) -> Result<(), String> {
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("não deu para apagar {}: {e}", p.display())),
        _ => Ok(()),
    }
}

/// Apaga o programa e o que houver dos zips dele. Quem chama confere antes se o outro lado não o usa.
pub fn remover_programa(modelos: &Path) -> Result<(), String> {
    let programa = modelos.join("programa");
    sumir(std::fs::remove_dir_all(&programa), &programa)?;
    for a in [&AUDIO_CPP, &CUDA] {
        let novo = modelos.join(format!("{}.novo", a.nome));
        for p in [parcial(&novo), novo] {
            sumir(std::fs::remove_file(&p), &p)?;
        }
    }
    Ok(())
}

/// Os arquivos do programa que não são mais os originais.
pub fn alterados(pasta: &Path) -> Vec<&'static str> {
    std::thread::scope(|s| {
        let hs: Vec<_> =
            PROGRAMA.iter().map(|(n, _, h)| (n, h, s.spawn(move || hash_de(&pasta.join(n), &AtomicBool::new(false))))).collect();
        hs.into_iter().filter_map(|(n, h, t)| (t.join().ok().and_then(Result::ok).as_deref() != Some(*h)).then_some(*n)).collect()
    })
}

#[cfg(windows)]
pub fn espaco_livre(p: &Path) -> Option<u64> {
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let mut livre = 0;
    // SAFETY: caminho terminado em zero e saída local.
    unsafe { GetDiskFreeSpaceExW(&windows::core::HSTRING::from(p), Some(&mut livre), None, None) }.ok().map(|()| livre)
}

#[cfg(not(windows))]
pub fn espaco_livre(_: &Path) -> Option<u64> {
    None
}
