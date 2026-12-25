//! Os arquivos do catálogo de vídeo, de uma versão fixa no Hugging Face com o tamanho e o SHA-256. Os do LTX-2.3 e o programa
//! são os mesmos das imagens (`imagens/arquivos.rs`), na mesma pasta.

use crate::imagens::arquivos::Arquivo;

pub const WAN22_TI2V_5B: Arquivo = Arquivo {
    nome: "Wan2.2-TI2V-5B-Q8_0.gguf",
    url: "https://huggingface.co/QuantStack/Wan2.2-TI2V-5B-GGUF/resolve/57437632ddd08bdcbd1508c866aa22e126ed51d2/Wan2.2-TI2V-5B-Q8_0.gguf",
    bytes: 5400179040,
    sha256: "57bece983817ab2f957546683bb670f13be7d99022d45674840cd999a050ea8f",
};
pub const FASTWAN22_TI2V_5B: Arquivo = Arquivo {
    nome: "FastWan2.2-TI2V-5B-Q6_K.gguf",
    url: "https://huggingface.co/PatiPix/FastWan2.2-TI2V-5B-GGUF/resolve/8dd948e84ba5342cf3bf1cc0fcb3ce654100a611/FastWan2.2-TI2V-5B-Q6_K.gguf",
    bytes: 4141808800,
    sha256: "219b7707993aab360e4b187e2a652a67831bab396f4c6e053a0dfaf40cce172f",
};
pub const VAE_WAN22: Arquivo = Arquivo {
    nome: "wan2.2_vae.safetensors",
    url: "https://huggingface.co/Comfy-Org/Wan_2.2_ComfyUI_Repackaged/resolve/5df3a4a3ed0628002308022198249dbbbd045d09/split_files/vae/wan2.2_vae.safetensors",
    bytes: 1409400960,
    sha256: "e40321bd36b9709991dae2530eb4ac303dd168276980d3e9bc4b6e2b75fed156",
};
pub const WAN21_VACE_1B: Arquivo = Arquivo {
    nome: "wan2.1-vace-1.3b-q8_0.gguf",
    url: "https://huggingface.co/calcuis/wan-1.3b-gguf/resolve/0652f175f44055eb60cca26dd7cd89c14abe22ce/wan2.1-vace-1.3b-q8_0.gguf",
    bytes: 2369289920,
    sha256: "28eac76977716fc0ae5a63ea7082bf809ef7ce94c56a0df3c0ca5f228b328281",
};
pub const WAN21_VACE_14B: Arquivo = Arquivo {
    nome: "Wan2.1_14B_VACE-Q4_K_M.gguf",
    url: "https://huggingface.co/QuantStack/Wan2.1_14B_VACE-GGUF/resolve/18432c8dcafd3170bc92ba933510b3bad440f3fe/Wan2.1_14B_VACE-Q4_K_M.gguf",
    bytes: 11639453600,
    sha256: "d03b2280e996172e55d91e8c41cc8a0c28fd89afc6ddbdb0572caa97fd8cc5a6",
};
pub const VAE_WAN21: Arquivo = Arquivo {
    nome: "wan_2.1_vae.safetensors",
    url: "https://huggingface.co/Comfy-Org/Wan_2.1_ComfyUI_repackaged/resolve/ddc3310a3aea914622253a6ef0f14b114ef62f3d/split_files/vae/wan_2.1_vae.safetensors",
    bytes: 253815318,
    sha256: "2fc39d31359a4b0a64f55876d8ff7fa8d780956ae2cb13463b0223e15148976b",
};
/// O leitor de texto de todos os Wan.
pub const UMT5_XXL: Arquivo = Arquivo {
    nome: "umt5-xxl-encoder-Q8_0.gguf",
    url: "https://huggingface.co/city96/umt5-xxl-encoder-gguf/resolve/b535255bee98c2b0a59ea7c0ae2dcd0c6657b3b7/umt5-xxl-encoder-Q8_0.gguf",
    bytes: 6043068256,
    sha256: "2521d4de0bf9e1cc6549866463ceae85e4ec3239bc6063f7488810be39033bbc",
};

/// Um arquivo de dentro do pacote do RIFE: só ele é baixado, pelo lugar que ocupa no zip.
pub struct Pedaco {
    pub nome: &'static str,
    /// onde começa no pacote, e quanto ocupa lá
    pub de: u64,
    pub comprimido: u64,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// O rife-ncnn-vulkan do TNTwise, 20250112 (MIT). O pacote tem 827 MB e 44 modelos; daqui saem 13 MB.
pub const PACOTE_RIFE: &str = "https://github.com/TNTwise/rife-ncnn-vulkan/releases/download/20250112/windows.zip";
pub const PROGRAMA_RIFE: &str = "rife-ncnn-vulkan.exe";
/// O programa decide como ler o modelo pelo nome da pasta: ela não pode mudar.
pub const PASTA_RIFE: &str = "rife-v4.26";
pub const DO_RIFE: &[Pedaco] = &[
    Pedaco { nome: PROGRAMA_RIFE, de: 131128070, comprimido: 2276570, bytes: 7242752, sha256: "ddee627a5342e6ac4456625921b8d5ff52c2b459102c1c220106623ae358725a" },
    Pedaco { nome: "vcomp140.dll", de: 826801058, comprimido: 96325, bytes: 192104, sha256: "036b9b3f7ece8dfd48aeccd77113721c5305043aaa9c64d1e72812252727aa7c" },
    Pedaco { nome: "LICENSE", de: 73, comprimido: 641, bytes: 1093, sha256: "de18cbedb0c3b0d1eeb9ccac3988cdf69c21fa89039cd97dd8846cb68f661f81" },
    Pedaco { nome: "rife-v4.26/flownet.bin", de: 736924056, comprimido: 10578781, bytes: 11360684, sha256: "94d58e30b75d7c7609cfa6f3bdad524deddd14f5f75e85c36d2f827ef5c64731" },
    Pedaco { nome: "rife-v4.26/flownet.param", de: 747502932, comprimido: 5249, bytes: 68277, sha256: "a08a2bbe1cff44baad19a3ba9cef2a7b5db47b02300386de2422e5fc9f8459f2" },
];
