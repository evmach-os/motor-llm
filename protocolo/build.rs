// Gera o código Rust dos protos. O `protoc` vem da crate protoc-bin-vendored: a máquina não precisa dele.
//
// - `motor.proto`    — painel de depuração (eventos por camada, candidatos, precisão);
// - `motorllm.proto` — contrato EXTERNO (`motorllm.v1`): é o que outros programas usam.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // SAFETY: build script de thread única.
    unsafe { std::env::set_var("PROTOC", protoc_bin_vendored::protoc_bin_path()?) };
    tonic_prost_build::configure()
        // os eventos viram JSON no painel (SSE para a página, JSONL em disco)
        .type_attribute(".", "#[derive(serde::Serialize)]")
        .compile_protos(&["proto/motor.proto", "proto/motorllm.proto"], &["proto"])?;
    println!("cargo:rerun-if-changed=proto/motor.proto");
    println!("cargo:rerun-if-changed=proto/motorllm.proto");
    Ok(())
}
