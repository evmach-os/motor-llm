//! Os arquivos do catálogo de imagens, de uma versão fixa no Hugging Face com o tamanho e o SHA-256, e o programa que gera
//! (stable-diffusion.cpp). O que cada modelo usa está em `modelos.rs`.

pub struct Arquivo {
    /// o nome no disco; o mesmo arquivo pode servir a vários modelos
    pub nome: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const Z_IMAGE: Arquivo = Arquivo {
    nome: "z_image_turbo-Q6_K.gguf",
    url: "https://huggingface.co/leejet/Z-Image-Turbo-GGUF/resolve/c61c0e422dc8b541b7548cf33a4ef8302b0f8085/z_image_turbo-Q6_K.gguf",
    bytes: 5263239104,
    sha256: "319f627beac8059b7546f36a7b4d5097b7f4ee6a1fc37585d0f75ca1d12d01af",
};
pub const QWEN3_4B: Arquivo = Arquivo {
    nome: "Qwen3-4B-Q4_K_M.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b/Qwen3-4B-Q4_K_M.gguf",
    bytes: 2497280256,
    sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
};
pub const VAE_FLUX: Arquivo = Arquivo {
    nome: "ae.safetensors",
    url: "https://huggingface.co/Comfy-Org/z_image_turbo/resolve/6fc90a3b1b653e935a0d175e260736de25b84df5/split_files/vae/ae.safetensors",
    bytes: 335304388,
    sha256: "afc8e28272cd15db3919bacdb6918ce9c1ed22e96cb12c4d5ed0fba823529e38",
};
pub const QWEN_21: Arquivo = Arquivo {
    nome: "qwen_image_2.1-Q6_K.gguf",
    url: "https://huggingface.co/leejet/Qwen-Image-2.1-GGUF/resolve/0bca76da6edd8a18211e9717454615c1bbaaf6ed/qwen_image_2.1-Q6_K.gguf",
    bytes: 5996851232,
    sha256: "1c51d1a8e6cf2b215719dea0c4f0f4cbfff9214a1c7571e57913f57d6a9c3c12",
};
pub const QWEN_21_TURBO: Arquivo = Arquivo {
    nome: "qwen-image-2.1-turbo-Q6_K.gguf",
    url: "https://huggingface.co/unsloth/Qwen-Image-2.1-Turbo-GGUF/resolve/bd53e520a64472adaff780da0b2f2d7eb1605e30/qwen-image-2.1-turbo-Q6_K.gguf",
    bytes: 6271551296,
    sha256: "f4560fb47ad863ffed7e32737d3c42988c44bd0c459606777d7ffe2e895d0a70",
};
pub const QWEN3_VL_8B: Arquivo = Arquivo {
    nome: "Qwen3VL-8B-Instruct-Q4_K_M.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-VL-8B-Instruct-GGUF/resolve/f982a07559d4a2f6c8744d840bf6fccab30eea96/Qwen3VL-8B-Instruct-Q4_K_M.gguf",
    bytes: 5027784800,
    sha256: "67d1659bfe71b89d50b45a4ad1a9e5b997e5bb16ce5da66a6a6167abd569e9e2",
};
pub const VISAO_QWEN3_VL_8B: Arquivo = Arquivo {
    nome: "mmproj-Qwen3VL-8B-Instruct-Q8_0.gguf",
    url: "https://huggingface.co/Qwen/Qwen3-VL-8B-Instruct-GGUF/resolve/f982a07559d4a2f6c8744d840bf6fccab30eea96/mmproj-Qwen3VL-8B-Instruct-Q8_0.gguf",
    bytes: 752289728,
    sha256: "c6ba85508d82f42590e6eb77d5340369ab6fecf107a7561d809523d8aa5f3bfd",
};
pub const VAE_QWEN_21: Arquivo = Arquivo {
    nome: "qwen_image_2.1_vae_bf16.safetensors",
    url: "https://huggingface.co/Comfy-Org/Qwen-Image-2.1/resolve/aacf31a6d48e707f352ecba714cee0680da3479b/vae/qwen_image_2.1_vae_bf16.safetensors",
    bytes: 675509688,
    sha256: "bb21f7473051e1ac368515dd3f2e15cd44d7a11748ee8823e1ddca3e4876b7c9",
};
pub const PONY_V6: Arquivo = Arquivo {
    nome: "ponyDiffusionV6XL_v6StartWithThisOne.safetensors",
    url: "https://huggingface.co/LyliaEngine/Pony_Diffusion_V6_XL/resolve/14885f1c01d7723bcbf676773def286c1fd733bc/ponyDiffusionV6XL_v6StartWithThisOne.safetensors",
    bytes: 6938041050,
    sha256: "67ab2fd8ec439a89b3fedb15cc65f54336af163c7eb5e4f2acc98f090a29b0b3",
};
pub const VAE_SDXL: Arquivo = Arquivo {
    nome: "sdxl_vae.safetensors",
    url: "https://huggingface.co/LyliaEngine/Pony_Diffusion_V6_XL/resolve/14885f1c01d7723bcbf676773def286c1fd733bc/sdxl_vae.safetensors",
    bytes: 334641162,
    sha256: "235745af8d86bf4a4c1b5b4f529868b37019a10f7c0b2e79ad0abca3a22bc6e1",
};
pub const QWEN_2512: Arquivo = Arquivo {
    nome: "qwen-image-2512-Q4_K_S.gguf",
    url: "https://huggingface.co/unsloth/Qwen-Image-2512-GGUF/resolve/899597deea5b6e8593a021684b4571e06b59ebea/qwen-image-2512-Q4_K_S.gguf",
    bytes: 12322974240,
    sha256: "d0599c73ce5ac83458497d3758596e6d7ca2a83203fea034de2b65e52dfd8d33",
};
pub const QWEN_EDIT_2511: Arquivo = Arquivo {
    nome: "qwen-image-edit-2511-Q4_K_S.gguf",
    url: "https://huggingface.co/unsloth/Qwen-Image-Edit-2511-GGUF/resolve/52838251db242ddd8e8d0118de36c71006d7c397/qwen-image-edit-2511-Q4_K_S.gguf",
    bytes: 12466227808,
    sha256: "0eb6f323ab2bcbfee5cca60d2aad59071401a767895ea585c7cf2c72568dda24",
};
pub const QWEN25_VL_7B: Arquivo = Arquivo {
    nome: "Qwen2.5-VL-7B-Instruct.Q4_K_M.gguf",
    url: "https://huggingface.co/mradermacher/Qwen2.5-VL-7B-Instruct-GGUF/resolve/cfa2baa09946b211c107e6e104948987a64dd2c1/Qwen2.5-VL-7B-Instruct.Q4_K_M.gguf",
    bytes: 4683072512,
    sha256: "0f00a930ba3108b6861ddadf74d8ebbd82e257c63eba728e62c3e8970f5eed94",
};
pub const VISAO_QWEN25_VL_7B: Arquivo = Arquivo {
    nome: "Qwen2.5-VL-7B-Instruct.mmproj-Q8_0.gguf",
    url: "https://huggingface.co/mradermacher/Qwen2.5-VL-7B-Instruct-GGUF/resolve/cfa2baa09946b211c107e6e104948987a64dd2c1/Qwen2.5-VL-7B-Instruct.mmproj-Q8_0.gguf",
    bytes: 853119712,
    sha256: "2185ca0adf339f96845318c7b666f5d242f86bbace5657a89cb834785d0cea57",
};
pub const VAE_QWEN: Arquivo = Arquivo {
    nome: "qwen_image_vae.safetensors",
    url: "https://huggingface.co/Comfy-Org/Qwen-Image_ComfyUI/resolve/1f12b17be14c89b026c51a91d67c32f84bb047bc/split_files/vae/qwen_image_vae.safetensors",
    bytes: 253806246,
    sha256: "a70580f0213e67967ee9c95f05bb400e8fb08307e017a924bf3441223e023d1f",
};
pub const LTX_23: Arquivo = Arquivo {
    nome: "ltx-2.3-22b-distilled-1.1-Q3_K_M.gguf",
    url: "https://huggingface.co/unsloth/LTX-2.3-GGUF/resolve/96e8ed4925ead3db9ff4d0084f165ef6a74f28d0/distilled-1.1/ltx-2.3-22b-distilled-1.1-Q3_K_M.gguf",
    bytes: 10629508128,
    sha256: "f58cbbe86bffecc5779170142fcacf13b1eadf31940ea6945a03f07f2791940d",
};
pub const LTX_23_LIGACAO: Arquivo = Arquivo {
    nome: "ltx-2.3-22b-distilled_embeddings_connectors.safetensors",
    url: "https://huggingface.co/unsloth/LTX-2.3-GGUF/resolve/96e8ed4925ead3db9ff4d0084f165ef6a74f28d0/text_encoders/ltx-2.3-22b-distilled_embeddings_connectors.safetensors",
    bytes: 2312144712,
    sha256: "c61cbb396e2a8175d8b2da51f0fdac885a4ccd22c9f64dafa5aa2c455dc8a507",
};
pub const VAE_LTX_23: Arquivo = Arquivo {
    nome: "ltx-2.3-22b-distilled_video_vae.safetensors",
    url: "https://huggingface.co/unsloth/LTX-2.3-GGUF/resolve/96e8ed4925ead3db9ff4d0084f165ef6a74f28d0/vae/ltx-2.3-22b-distilled_video_vae.safetensors",
    bytes: 1452256522,
    sha256: "e68d6d8f8a42942ac9b862cc315beb3bc30805a8876c7ad63ba5bf7a2b8e168a",
};
pub const GEMMA3_12B: Arquivo = Arquivo {
    nome: "gemma-3-12b-it-Q4_K_S.gguf",
    url: "https://huggingface.co/unsloth/gemma-3-12b-it-GGUF/resolve/d15e4c7dc21dc55d56bf8549db57a71ad8a2a35d/gemma-3-12b-it-Q4_K_S.gguf",
    bytes: 6935333216,
    sha256: "d4d0712f25909254578c9eefddbdf30009e699d0ee8d9d2323689e0d6a925fe4",
};
pub const MINIMAX_H3: Arquivo = Arquivo {
    nome: "minimax_h3_image_pruned-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/MiniMax-H3-Image-GGUF/resolve/0d25c7349e007529691bbc0f4426b579fce7de01/minimax_h3_image_pruned-Q4_K_M.gguf",
    bytes: 12721119968,
    sha256: "ef784687ff25a974191d00f941388060ef971286fbd2e98b2769fa78c8d599a8",
};
pub const TEXTO_P_H3: Arquivo = Arquivo {
    nome: "p-h3-image_text_encoder_int8_convrot.safetensors",
    url: "https://huggingface.co/PrunaAI/P-H3-Image-Comfy/resolve/177745a635feb2f0adf3db3693297cb63fea3dda/text_encoders/p-h3-image_text_encoder_int8_convrot.safetensors",
    bytes: 5120870504,
    sha256: "fb42c9ff0597e61729475d0b48b69b591ffe06d0b442a79dde22b14fadbe1c0f",
};
pub const VAE_MINIMAX_H3: Arquivo = Arquivo {
    nome: "minimax_h3_image_vae_fp16.safetensors",
    url: "https://huggingface.co/Comfy-Org/MiniMax-H3-Image/resolve/bacff39403ac8e4a4cb6e34d5a130455b3da3bf2/vae/minimax_h3_image_vae_fp16.safetensors",
    bytes: 1168505312,
    sha256: "d80e9c2e5cfc9844869961ff5a58c9a9e52182df6bfb30b26018dd7f348721af",
};

/// O pacote oficial (Vulkan, Windows x64) do stable-diffusion.cpp, MIT.
pub const PROGRAMA: Arquivo = Arquivo {
    nome: "sd-master-addada6-bin-win-vulkan-x64.zip",
    url: "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-1288-addada6/sd-master-addada6-bin-win-vulkan-x64.zip",
    bytes: 32826391,
    sha256: "0dcd9653125f842912ee925caa1b2f483f1494934fcc5aff9709dcedc55032a0",
};
/// Do mesmo pacote: o que mantém um modelo carregado (`residente.rs`). À parte, porque quem baixou um modelo antes dele não o
/// tem, e continua gerando sem ele.
pub const SERVIDOR: (&str, u64, &str) = ("sd-server.exe", 4061696, "09989f5739334aa9432e40351b4c938db38dc912eb19b41d52f5897f5210e345");
/// O que sai do pacote, conferido ao abrir e a cada geração: o programa, as bibliotecas e as licenças delas. O resto fica de fora.
pub const DO_PROGRAMA: &[(&str, u64, &str)] = &[
    ("sd-cli.exe", 1986560, "c354a71adb6d1d7ea48716bd3c314bd8c80d5de0e5cafb25ea45a838ff9b3631"),
    ("ggml-base.dll", 745984, "917295c9ce93cc575b302f392d33a3e0fadfe95341afe06a7e4239d40233b3c1"),
    ("ggml-cpu-alderlake.dll", 993280, "8bd3c19180a453164a102486672f9278c8a100b32f596e10fe5898e187564383"),
    ("ggml-cpu-cannonlake.dll", 1038336, "6316842257d42e634185e32788ad3919ca9a776f1b737cec62257663af921481"),
    ("ggml-cpu-cascadelake.dll", 1039872, "f0a64ff4423de03c82c98c58969c1dbe894959d9e559f95aa8fa8068dd9be9bf"),
    ("ggml-cpu-haswell.dll", 994304, "e060847a02ae8642bf5904c4fe1f4e59c327a7a0f82dada26d8b1d1e93708fb0"),
    ("ggml-cpu-icelake.dll", 1039872, "86f70d34556d0a2cc93262274d105d3cebf3002315ea71f86048eb6806534a23"),
    ("ggml-cpu-sandybridge.dll", 1014784, "9edbdd076353455d023bb909efd6d328102bf0b7b0e0230516305b993253d64b"),
    ("ggml-cpu-skylakex.dll", 1038336, "50a3eb48db7ee20ccf56f4cd4eac4860c846ceed18a45eb469946cb754bb125d"),
    ("ggml-cpu-sse42.dll", 852992, "9cfa89a409fb22ae9d5f880091532eb502bb67b9c94f189b667b7cfa6bd8f2bf"),
    ("ggml-cpu-x64.dll", 854016, "96c433aa54cc2935787144a87127abe7a368675aa0d11174bc65f1894ace1571"),
    ("ggml-vulkan.dll", 40653824, "3ea7e56f72a5571301a88ac9527fce975f5705c1905ef44b4e4e72fb4ef4260d"),
    ("ggml.dll", 58368, "6ee255251b0e458eb894411e3e2956c41a3992c032b9119d1298ba8a76b65441"),
    ("libsharpyuv.dll", 24576, "23e2a9ecd89eb7e2751532b9c49d181bde4fb63643fb456ac1f6485735de7bff"),
    ("libwebp.dll", 373248, "52ca209181b29360ca0ae8d65353b300c9c5161bf613c6732bd807096a703e68"),
    ("libwebpdemux.dll", 20480, "6fd25c4be9f5c60b97887261a90f273f3f43d483682a52ddb0169768181204f5"),
    ("libwebpmux.dll", 41984, "b5f2d2039f5306c1f81493c8cd733c28b814617f8962b9661197c20fb8ae1fd6"),
    ("stable-diffusion.dll", 39681024, "efa91c11946ddeb2a5b72b4288568261602040b5106e4e994825ff1113bdd4f8"),
    ("webm.dll", 328192, "0fe9289c39b67c86bda31975f2a456ef6bb9574229667e58b8763fb38b25bc59"),
    ("boringssl.txt", 13353, "86f839d5fd287d9b155ef222ba39ccda32e5515b4573a9a1f35b5db03ff7e0a3"),
    ("ggml.txt", 1099, "bcd8ec749126d45cb06737d0690295d73df4b6e7e194205bcf91190368f27285"),
    ("libwebm.txt", 1526, "17c029a902ad45a199dfe8e3a1c39305ab28d302b0703360c4a27351a4673dcb"),
    ("libwebp.txt", 1526, "17c029a902ad45a199dfe8e3a1c39305ab28d302b0703360c4a27351a4673dcb"),
    ("stable-diffusion.cpp.txt", 1082, "4e76049398df734a97db46f3bd4b5cbc460cb5f6bfaf737cdc3d6fbb8ab3de27"),
];
