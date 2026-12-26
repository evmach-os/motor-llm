// 1) O painel web (../dist, gerado por `vite build`) é embutido no executável pelo rust-embed, que exige a
//    pasta existir na compilação. Sem o front construído, cria a pasta vazia: o programa abre e avisa como
//    construir o painel (ver telas.rs).
// 2) Ícones gerados dos SVGs canônicos copiados de brand/: símbolo mixta no executável,
//    favicon transparente na janela e na bandeja. Não editar os arquivos da marca.

use std::path::{Path, PathBuf};

use image::codecs::ico::{IcoEncoder, IcoFrame};
use resvg::{tiny_skia, usvg};
use image::{ExtendedColorType, RgbaImage};

fn main() {
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let saida = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));

    let dist = raiz.join("../dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(&dist);
    }
    println!("cargo:rerun-if-changed=../dist");

    // Cópias intactas dos SVGs canônicos: símbolo mixta no EXE; favicon na janela/bandeja.
    // Renderizar vetores sobre canvas transparente evita o fundo branco do PNG antigo.
    let simbolo = carregar_svg(&raiz.join("../recursos/evmach-simbolo-mixta.svg"));
    let favicon = carregar_svg(&raiz.join("../recursos/evmach-favicon.svg"));
    for lado in [32u32, 64] {
        std::fs::write(saida.join(format!("icone-{lado}.rgba")), renderizar_svg(&favicon, lado).into_raw()).expect("gravar ícone rgba");
    }
    renderizar_svg(&simbolo, 512).save(saida.join("icone-executavel.png")).expect("preview do ícone do executável");
    renderizar_svg(&favicon, 512).save(saida.join("icone-janela.png")).expect("preview do ícone da janela");
    let ico = saida.join("programa.ico");
    gravar_ico(&ico, &[16, 24, 32, 48, 64, 256].map(|lado| renderizar_svg(&simbolo, lado)));
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut recurso = winresource::WindowsResource::new();
        println!("cargo:rerun-if-env-changed=MOTOR_VERSAO");
        let versao = std::env::var("MOTOR_VERSAO").unwrap_or_else(|_| "0.0.0-dev".into());
        // "1.2.3-beta.1" → 1.2.3.0, o formato numérico do Windows
        let numeros: Vec<u64> = versao.split(['-', '+']).next().unwrap_or_default().split('.').map(|n| n.parse().expect("MOTOR_VERSAO: use 1.2.3")).collect();
        let numerica = numeros.iter().chain(&[0; 4]).take(4).fold(0, |v, n| v << 16 | n);
        recurso.set_version_info(winresource::VersionInfo::FILEVERSION, numerica);
        recurso.set_version_info(winresource::VersionInfo::PRODUCTVERSION, numerica);
        recurso.set("FileVersion", &versao);
        recurso.set("ProductVersion", &versao);
        recurso.set_icon(&ico.to_string_lossy());
        recurso.set("ProductName", "EvMach Motor LLM (protótipo)");
        recurso.set("FileDescription", "EvMach Motor LLM");
        recurso.set("CompanyName", "Evmach Tecnologia Ltda");
        recurso.set("LegalCopyright", "Copyright (C) 2026 Evmach Tecnologia Ltda. AGPL-3.0-only");
        recurso.set("OriginalFilename", "EvMachMotorLLM.exe");
        recurso.set("InternalName", "EvMachMotorLLM");
        println!("cargo:rerun-if-changed=programa.manifest");
        // Controles comuns 6: a janela que pergunta onde guardar os dados (src/onde.rs) só existe nessa versão. O winresource põe um
        // espaço antes do texto e troca os acentos; com `<?xml` ou acento, o Windows recusa o manifesto e o programa não abre.
        let manifesto = include_str!("programa.manifest");
        assert!(manifesto.is_ascii() && manifesto.starts_with("<assembly"), "programa.manifest: sem acento e sem <?xml");
        recurso.set_manifest(manifesto);
        recurso.compile().expect("embutir identidade e ícone do executável (requer rc.exe do Windows SDK)");
    }
}

fn gravar_ico(destino: &Path, tamanhos: &[RgbaImage]) {
    let quadros: Vec<IcoFrame> = tamanhos
        .iter()
        .map(|img| IcoFrame::as_png(img.as_raw(), img.width(), img.height(), ExtendedColorType::Rgba8).expect("quadro do ícone"))
        .collect();
    let arquivo = std::fs::File::create(destino).expect("criar .ico");
    IcoEncoder::new(arquivo).encode_images(&quadros).expect("gravar .ico");
}

fn carregar_svg(caminho: &Path) -> usvg::Tree {
    println!("cargo:rerun-if-changed={}", caminho.display());
    let bytes = std::fs::read(caminho).expect("ler SVG da marca");
    usvg::Tree::from_data(&bytes, &usvg::Options::default()).expect("interpretar SVG da marca")
}

fn renderizar_svg(arvore: &usvg::Tree, lado: u32) -> RgbaImage {
    let mut pixmap = tiny_skia::Pixmap::new(lado, lado).expect("canvas do ícone");
    let escala = tiny_skia::Transform::from_scale(lado as f32 / arvore.size().width(), lado as f32 / arvore.size().height());
    resvg::render(arvore, escala, &mut pixmap.as_mut());
    // tiny-skia guarda canais premultiplicados; ICO e tao esperam RGBA com alfa independente.
    let pixels: Vec<u8> = pixmap.pixels().iter().flat_map(|pixel| {
        let cor = pixel.demultiply();
        [cor.red(), cor.green(), cor.blue(), cor.alpha()]
    }).collect();
    let imagem = RgbaImage::from_raw(lado, lado, pixels).expect("RGBA do ícone");
    for (x, y) in [(0, 0), (lado - 1, 0), (0, lado - 1), (lado - 1, lado - 1)] {
        assert_eq!(imagem.get_pixel(x, y)[3], 0, "quinas do ícone precisam ser transparentes");
    }
    assert!(imagem.pixels().any(|p| p[3] > 0), "ícone não pode ficar vazio");
    imagem
}
