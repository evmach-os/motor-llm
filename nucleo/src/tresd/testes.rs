//! Os modelos 3D contra um provedor falso em 127.0.0.1 e um executor local falso: nada sai da máquina, nada é pago, e
//! nenhum modelo de verdade roda.

use super::local::ConfigLocal;
use super::*;
use crate::online::VERSAO_TEXTO;
use crate::online::falso::{Resposta, Servidor};

const CHAVE: &str = "tsk_FALSA0123456789abcdefghij";

fn pasta(nome: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("motor-llm-3d-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn abrir(dir: &Path) -> Arc<Tresd> {
    let t = Tresd::abrir(
        dir,
        Arc::new(Online::abrir(dir)),
        Arc::new(Registro::novo(dir.to_path_buf())),
        Arc::new(Desempenho::novo(dir.join("desempenho"))),
    );
    t.com_intervalo(Duration::from_millis(10));
    t
}

/// Com o aceite, a chave e a URL do provedor falso.
fn pronto(nome: &str, provedor: &str, srv: &Servidor) -> (PathBuf, Arc<Tresd>) {
    let dir = pasta(nome);
    let t = abrir(&dir);
    t.online.aceitar(VERSAO_TEXTO, "teste").unwrap();
    t.online.gravar_chave(provedor, CHAVE).unwrap();
    t.online.gravar_url(provedor, &srv.url).unwrap();
    (dir, t)
}

/// A consulta que já estava a caminho quando se cancelou (ou revogou) ainda chega ao servidor: espera ela assentar antes
/// de contar os pedidos ou trocar o roteiro.
fn assentar() {
    std::thread::sleep(Duration::from_millis(200));
}

fn esperar(t: &Tresd, id: &str) -> Tarefa3d {
    let ate = Instant::now() + Duration::from_secs(20);
    loop {
        let x = t.tarefa(id).unwrap();
        // a medida é gravada antes de a tarefa terminar; o fim é a última mudança
        if x.estado.terminou() && x.fim_ms > 0 {
            return x;
        }
        assert!(Instant::now() < ate, "não terminou: {x:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn png(lado: u32) -> Vec<u8> {
    let mut b = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(lado, lado, image::Rgb([200, 30, 30])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}

fn texto(provedor: &str) -> Pedido3d {
    Pedido3d { provedor: provedor.into(), prompt: "um baú de madeira".into(), textura: true, pbr: true, ..Default::default() }
}

#[test]
fn sem_aceite_nada_sai() {
    let srv = Servidor::subir(vec![Resposta::json(200, "{}")]);
    let dir = pasta("aceite");
    let t = abrir(&dir);
    t.online.gravar_chave("tripo", CHAVE).unwrap();
    t.online.gravar_url("tripo", &srv.url).unwrap();
    let com_imagem = Pedido3d { tipo: Tipo::Imagem, ..texto("tripo") };
    let recusas = [
        t.criar(texto("tripo"), None, None, "teste").unwrap_err(),
        t.criar(com_imagem, Some(&png(128)), None, "teste").unwrap_err(),
        t.saldo("tripo").unwrap_err(),
    ];
    for f in &recusas {
        assert_eq!((f.codigo, f.motivo.as_str()), (ex::CodigoErro::ConsentimentoOnline, "consentimento_online"));
    }
    assert!(t.tarefas().is_empty());
    // o aceite vale até revogar, mesmo dado num texto anterior: a tela só avisa que o texto mudou
    std::fs::write(dir.join("online.json"), r#"{"consentimento":{"aceito_em_ms":1,"versao_texto":1,"origem":"painel"}}"#).unwrap();
    let velho = abrir(&dir);
    assert!(velho.online.aceito() && velho.online.texto_mudou());
    let c = velho.online.consentimento_ex();
    assert!(c.versao_texto == crate::online::VERSAO_TEXTO && c.texto.contains("IMAGENS") && c.texto.contains("Tripo, Meshy ou fal.ai"));
    velho.online.revogar().unwrap();
    assert!(!abrir(&dir).online.aceito() && !velho.online.texto_mudou());
    // a estimativa sem aceite usa a tabela, sem rede
    assert_eq!(t.estimar(&texto("fal")).unwrap_err().codigo, ex::CodigoErro::PedidoInvalido);
    let fal = Pedido3d { tipo: Tipo::Imagem, ..texto("fal") };
    assert_eq!(t.estimar(&fal).unwrap().unwrap().origem, "tabela");
    assert!(srv.recebidos().is_empty(), "nada pode sair antes do aceite");
    // a recusa aparece na Depuração
    assert!(t.desempenho.listar(0, 10).iter().any(|m| m.resultado == "sem_aceite"));
}

#[test]
fn tripo_imagem_do_envio_ao_glb() {
    let srv = Servidor::subir(vec![Resposta::json(200, "{}")]);
    let (dir, t) = pronto("tripo", "tripo", &srv);
    let u = &srv.url;
    srv.trocar(vec![
        Resposta::json(200, r#"{"code":0,"data":{"file_token":"file_abc"}}"#),
        // recusa clara: repete o POST
        Resposta::json(429, r#"{"message":"rate limit"}"#).com_cabecalho("retry-after", "0"),
        Resposta::json(200, r#"{"code":0,"data":{"task_id":"t-1","status":"queued"}}"#),
        Resposta::json(200, r#"{"code":0,"data":{"task_id":"t-1","status":"queued"}}"#),
        Resposta::json(200, r#"{"code":0,"data":{"task_id":"t-1","status":"running","progress":40,"credits_consumed":40.0}}"#),
        Resposta::json(
            200,
            &format!(
                r#"{{"code":0,"data":{{"task_id":"t-1","status":"success","progress":100,"credits_consumed":40.0,"cost_amount":"0.40","output":{{"model_url":"{u}/m.glb?Signature=SEGREDO-ASSINADO","rendered_image_url":"{u}/p.png"}}}}}}"#
            ),
        ),
        Resposta::bruta("model/gltf-binary", glb::exemplo()),
        Resposta::bruta("image/png", png(64)),
    ]);
    let mut mudancas = t.assinar();
    let q = Pedido3d { tipo: Tipo::Imagem, faces: Some(20_000), ..texto("tripo") };
    let criada = t.criar(q, Some(&png(300)), None, "grpc").unwrap();
    assert_eq!(criada.estimativa.as_ref().unwrap().creditos, Some(40.0), "o preço da tabela, antes de gerar");
    let x = esperar(&t, &criada.id);
    assert_eq!((x.estado, x.erro.as_str()), (Estado::Pronta, ""), "{x:?}");
    assert_eq!(x.custo, Some(Custo { creditos: Some(40.0), usd: Some(0.40), origem: "informado".into() }));
    assert_eq!(x.arquivos, ["entrada.png", "modelo.glb", "previa.png", "textura-cor.png"]);
    assert_eq!(x.resumo.as_ref().unwrap().triangulos, 1);
    assert_eq!(std::fs::read(t.arquivo(&x.id, "modelo.glb").unwrap()).unwrap(), glb::exemplo());
    assert!(t.arquivo(&x.id, "../../online.json").is_none() && t.arquivo(&x.id, "tarefa.json").is_none());

    let r = srv.recebidos();
    assert_eq!((r[0].metodo.as_str(), r[0].caminho.as_str()), ("POST", "/files"));
    assert!(r[0].cabecalho("content-type").unwrap().starts_with("multipart/form-data") && r[0].corpo.contains("filename=\"imagem.png\""));
    assert_eq!(r[0].cabecalho("authorization"), Some(format!("Bearer {CHAVE}").as_str()));
    assert_eq!(r[2].caminho, "/generation/image-to-model");
    let c = r[2].json();
    assert_eq!((c["input"].as_str(), c["model"].as_str(), c["face_limit"].as_u64()), (Some("file_abc"), Some("v3.5-20261108"), Some(20_000)));
    assert_eq!(r[3].caminho, "/tasks/t-1");
    // o download vai sem a chave
    assert!(r[6].caminho.starts_with("/m.glb") && r[6].cabecalho("authorization").is_none());

    // o andamento passou pelos estados, com o progresso que o provedor informou
    std::thread::sleep(Duration::from_millis(100)); // a última mudança é avisada logo depois de gravada
    let mut vistos = Vec::new();
    while let Ok(m) = mudancas.try_recv() {
        vistos.push((m.estado, m.progresso));
    }
    assert!(vistos.contains(&(Estado::Gerando, Some(0.4))) && vistos.last() == Some(&(Estado::Pronta, Some(1.0))));

    // a depuração: uma chamada do tipo 3d, sem a chave, sem a assinatura dos endereços e com a imagem à parte
    let c = &t.online.chamadas.listar(5)[0];
    assert_eq!((c.tipo.as_str(), c.resultado.as_str(), c.pedido_id.as_str()), ("3d", "ok", x.id.as_str()));
    assert_eq!((c.medidas.repeticoes, c.medidas.custo_usd, c.medidas.id_no_provedor.as_deref()), (1, Some(0.40), Some("t-1")));
    let tudo = {
        fn ler(p: &Path, t: &mut String) {
            for e in std::fs::read_dir(p).unwrap().flatten() {
                if e.path().is_dir() {
                    ler(&e.path(), t);
                } else {
                    t.push_str(&String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()));
                }
            }
        }
        let mut t = String::new();
        ler(&dir, &mut t);
        t
    };
    assert!(!tudo.contains(CHAVE) && !tudo.contains("SEGREDO-ASSINADO"));
    // e o histórico tem a tarefa, com a duração e o provedor
    let m = &t.desempenho.listar(0, 5)[0];
    assert_eq!((m.pedido_id.as_str(), m.provedor.as_str(), m.resultado.as_str()), (x.id.as_str(), "tripo", "ok"));
}

#[test]
fn meshy_texto_textura_e_erros() {
    let srv = Servidor::subir(vec![Resposta::json(200, "{}")]);
    let (_, t) = pronto("meshy", "meshy", &srv);
    let u = &srv.url;
    let pronta = format!(r#"{{"id":"m-1","status":"SUCCEEDED","progress":100,"consumed_credits":30,"output":{{"model_urls":{{"glb":"{u}/a.glb"}},"thumbnail_url":null}}}}"#);
    srv.trocar(vec![
        Resposta::json(202, r#"{"id":"m-1","status":"PENDING"}"#),
        Resposta::json(200, &pronta),
        Resposta::bruta("model/gltf-binary", glb::exemplo()),
    ]);
    let x = esperar(&t, &t.criar(texto("meshy"), None, None, "painel").unwrap().id);
    assert_eq!(x.estado, Estado::Pronta, "{}", x.erro);
    // dólares: a Meshy não informa — fica sem valor
    assert_eq!(x.custo, Some(Custo { creditos: Some(30.0), usd: None, origem: "informado".into() }));
    let c = srv.recebidos()[0].json();
    assert_eq!((c["ai_model"].as_str(), c["texture_model"].as_str(), c["enable_pbr"].as_bool()), (Some("meshy-7.5"), Some("meshy-7"), Some(true)));
    assert_eq!(c["target_formats"][0], "glb");

    // texturizar: a malha vai como data URI, com UMA guia (a imagem vence o texto)
    srv.trocar(vec![Resposta::json(400, r#"{"message":"model_url is invalid","code":"invalid_input"}"#)]);
    let q = Pedido3d { tipo: Tipo::Textura, ..texto("meshy") };
    let x = esperar(&t, &t.criar(q, Some(&png(64)), Some(&glb::exemplo()), "painel").unwrap().id);
    assert_eq!(x.estado, Estado::Erro);
    assert!(x.erro.contains("model_url is invalid"), "{}", x.erro);
    let r = srv.recebidos();
    let c = r.last().unwrap().json();
    assert_eq!(r.last().unwrap().caminho, "/retexture");
    assert!(c["model_url"].as_str().unwrap().starts_with("data:model/gltf-binary;base64,") && c["texture_prompt"].is_null());
    assert!(c["texture_image_url"].as_str().unwrap().starts_with("data:image/png"));

    // sem crédito: erro claro, uma tentativa só
    let antes = srv.recebidos().len();
    srv.trocar(vec![Resposta::json(402, r#"{"message":"insufficient credits"}"#)]);
    let x = esperar(&t, &t.criar(texto("meshy"), None, None, "painel").unwrap().id);
    assert_eq!((x.motivo.as_str(), srv.recebidos().len() - antes), ("cota", 1));
    // o que veio não é um modelo: recusado
    srv.trocar(vec![Resposta::json(202, r#"{"id":"m-1"}"#), Resposta::json(200, &pronta), Resposta::bruta("text/html", b"<html>expirou</html>".to_vec())]);
    let x = esperar(&t, &t.criar(texto("meshy"), None, None, "painel").unwrap().id);
    assert!(x.estado == Estado::Erro && x.erro.contains("não é um .glb"), "{}", x.erro);

    srv.trocar(vec![Resposta::json(200, r#"{"balance":120,"monthly_credits":100}"#)]);
    assert_eq!(t.saldo("meshy").unwrap().unwrap().creditos, Some(120.0));
}

#[test]
fn fal_estima_cancela_e_revogar_para() {
    let srv = Servidor::subir(vec![Resposta::json(200, "{}")]);
    let (_, t) = pronto("fal", "fal", &srv);
    let u = &srv.url;
    let q = Pedido3d { tipo: Tipo::Imagem, ..texto("fal") };
    srv.trocar(vec![Resposta::json(200, r#"{"status":"complete","confidence":"exact","cost_total":"0.300000000","currency":"USD"}"#)]);
    let c = t.estimar(&q).unwrap().unwrap();
    assert_eq!((c.usd, c.origem.as_str()), (Some(0.3), "estimado pelo provedor"));
    let e = &srv.recebidos()[0];
    assert_eq!((e.caminho.as_str(), e.cabecalho("authorization")), ("/v1/models/pricing/estimate", Some(format!("Key {CHAVE}").as_str())));
    assert!(e.json()["items"][0]["input"]["image_url"].as_str().unwrap().starts_with("https://example.com"), "a imagem da pessoa não vai para estimar");

    let criada = Resposta::json(
        200,
        &format!(r#"{{"request_id":"r1","status_url":"{u}/s/status","response_url":"{u}/s","cancel_url":"{u}/s/cancel","status":"IN_QUEUE"}}"#),
    );
    let andando = Resposta::json(200, r#"{"status":"IN_PROGRESS"}"#);
    // cancelar: chega na fal, e a tarefa diz que cancelou lá também
    srv.trocar(vec![criada.clone(), andando.clone()]);
    let id = t.criar(q.clone(), Some(&png(64)), None, "painel").unwrap().id;
    while t.tarefa(&id).unwrap().referencia.is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(t.apagar(&id).is_err(), "em andamento não se apaga");
    assert!(t.cancelar(&id));
    let x = esperar(&t, &id);
    assert_eq!(x.estado, Estado::Cancelada);
    assert!(x.erro.contains("cancelada também"), "{}", x.erro);
    let r = srv.recebidos();
    assert!(r.iter().any(|r| r.metodo == "PUT" && r.caminho == "/s/cancel"));
    assert_eq!(r[1].cabecalho("x-fal-store-io"), Some("0"));
    t.apagar(&id).unwrap();
    assert!(t.tarefa(&id).is_none() && !t.pasta_da_tarefa(&id).exists());

    // falha chega como COMPLETED com `error`
    assentar();
    srv.trocar(vec![criada.clone(), Resposta::json(200, r#"{"status":"COMPLETED","error":"boom"}"#)]);
    let x = esperar(&t, &t.criar(q.clone(), Some(&png(64)), None, "painel").unwrap().id);
    assert!(x.estado == Estado::Erro && x.erro.contains("boom"));

    // revogar no meio: para, e nem o cancelamento sai mais
    srv.trocar(vec![criada, andando]);
    let id = t.criar(q, Some(&png(64)), None, "painel").unwrap().id;
    while t.tarefa(&id).unwrap().referencia.is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    t.online.revogar().unwrap();
    let x = esperar(&t, &id);
    assert_eq!((x.estado, x.motivo.as_str()), (Estado::Erro, "consentimento_online"));
    assentar();
    let n = srv.recebidos().len();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(srv.recebidos().len(), n, "depois de revogar, nada sai");
}

/// Fechar o motor no meio não perde a tarefa paga: ela volta como interrompida, e buscar o resultado não cria outra.
#[test]
fn reabrir_e_buscar_o_resultado() {
    let srv = Servidor::subir(vec![Resposta::json(200, "{}")]);
    let (dir, t) = pronto("reabrir", "tripo", &srv);
    let u = &srv.url;
    srv.trocar(vec![Resposta::json(200, r#"{"code":0,"data":{"task_id":"t-9"}}"#), Resposta::json(200, r#"{"code":0,"data":{"status":"running"}}"#)]);
    let id = t.criar(texto("tripo"), None, None, "painel").unwrap().id;
    while t.tarefa(&id).unwrap().referencia.is_none() {
        std::thread::sleep(Duration::from_millis(5));
    }
    // o estado em disco é o de "gerando": é o que outro processo leria
    let copia = pasta("reabrir-2");
    let origem = dir.join("3d").join("tarefas").join(&id);
    let destino = copia.join("3d").join("tarefas").join(&id);
    std::fs::create_dir_all(&destino).unwrap();
    std::fs::copy(origem.join("tarefa.json"), destino.join("tarefa.json")).unwrap();
    t.cancelar(&id);
    let x = esperar(&t, &id);
    assert!(x.erro.contains("não tem como cancelar") && x.erro.contains("cobrada"), "{}", x.erro);

    let t = abrir(&copia);
    let x = t.tarefa(&id).unwrap();
    assert!(x.estado == Estado::Interrompida && x.pode_retomar());
    assert!(t.retomar(&id).is_err(), "sem aceite, nem buscar");
    t.online.aceitar(VERSAO_TEXTO, "teste").unwrap();
    t.online.gravar_chave("tripo", CHAVE).unwrap();
    t.online.gravar_url("tripo", u).unwrap();
    assentar();
    let antes = srv.recebidos().len();
    srv.trocar(vec![
        Resposta::json(200, &format!(r#"{{"code":0,"data":{{"status":"success","output":{{"model_url":"{u}/m.glb"}}}}}}"#)),
        Resposta::bruta("model/gltf-binary", glb::exemplo()),
    ]);
    t.retomar(&id).unwrap();
    let x = esperar(&t, &id);
    assert_eq!(x.estado, Estado::Pronta, "{}", x.erro);
    assert!(srv.recebidos()[antes..].iter().all(|r| r.metodo == "GET"), "não criou outra");
    // o provedor não informou o custo: sem valor
    assert_eq!(x.custo, None);
}

#[test]
fn pedidos_invalidos_e_imagem_sem_metadados() {
    let dir = pasta("invalidos");
    let t = abrir(&dir);
    let recusa = |q: &Pedido3d, i: Option<&[u8]>, m: Option<&[u8]>| t.preparar(q, i, m).map(|_| ()).unwrap_err().mensagem;
    assert!(recusa(&Pedido3d { prompt: " ".into(), ..texto("tripo") }, None, None).contains("descreva"));
    assert!(recusa(&texto("fal"), None, None).contains("texto"));
    assert!(recusa(&texto("xyz"), None, None).contains("desconhecido"));
    assert!(recusa(&texto(LOCAL), None, None).contains("partem de uma imagem"));
    assert!(recusa(&Pedido3d { prompt: "x".repeat(801), ..texto("meshy") }, None, None).contains("800"));
    let textura = Pedido3d { tipo: Tipo::Textura, ..texto("tripo") };
    assert!(recusa(&textura, None, None).contains(".glb"));
    assert!(recusa(&textura, None, Some(b"nada")).contains("não é um .glb"));
    let imagem = Pedido3d { tipo: Tipo::Imagem, ..texto("tripo") };
    assert!(recusa(&imagem, Some(b"nada"), None).contains("não abre"));
    assert!(recusa(&imagem, Some(&png(10)), None).contains("pequena"));
    // uma foto com EXIF (onde vai o local): o que sai não o tem
    let mut foto = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(100, 100, image::Rgb([9, 9, 9])).write_to(&mut foto, image::ImageFormat::Jpeg).unwrap();
    let mut foto = foto.into_inner();
    let exif = b"Exif\0\0MEULOCAL";
    let mut bloco = vec![0xFF, 0xE1];
    bloco.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
    bloco.extend_from_slice(exif);
    foto.splice(2..2, bloco);
    let limpa = preparar_imagem(&foto).unwrap();
    assert!(!limpa.windows(8).any(|j| j == b"MEULOCAL"));
    // e a grande encolhe
    let e = t.preparar(&imagem, Some(&png(3000)), None).unwrap();
    assert_eq!(image::load_from_memory(&e.imagem.unwrap()).unwrap().width(), LADO_MAXIMO);
}

/// O TRELLIS.2 com um processo falso no lugar do `trellis-cli`. Não precisa de aceite, e cancelar o encerra.
#[cfg(windows)]
#[test]
fn executor_local_falso() {
    let dir = pasta("local");
    let t = abrir(&dir);
    let q = Pedido3d { tipo: Tipo::Imagem, modelo: modelos::TRELLIS_512.into(), textura: true, faces: Some(5000), ..texto(LOCAL) };
    let f = t.criar(q.clone(), Some(&png(128)), None, "painel").unwrap_err();
    assert!(f.mensagem.contains("não está baixado"), "{}", f.mensagem);

    let pronto = dir.join("pronto.glb");
    std::fs::write(&pronto, glb::exemplo()).unwrap();
    let com = |script: &str| {
        let ps1 = dir.join("falso.ps1");
        std::fs::write(&ps1, script).unwrap();
        let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
        std::fs::write(dir.join("3d").join("local.json"), serde_json::to_vec(&ConfigLocal { dispositivo: "cpu".into(), comando }).unwrap()).unwrap();
    };
    std::fs::create_dir_all(dir.join("3d")).unwrap();
    // roda na pasta da tarefa; deixa também as sobras que o trellis-cli deixa
    com(&format!(
        "if (-not (Test-Path 'entrada.png')) {{ exit 9 }}\nif (($args -join ' ') -notmatch '--res 512 .*--faces 5000') {{ exit 8 }}\n[Console]::OpenStandardOutput().Write([byte[]](0xE9,10),0,2)\nWrite-Output '[4/7] shape SLAT flow (512)'\nWrite-Output '      [flow] [####################]  6/12    9.4s  ~9s left    '\nSet-Content modelo.ply x\nCopy-Item '{}' modelo.glb\n",
        pronto.display()
    ));
    let mut mudancas = t.assinar();
    let x = esperar(&t, &t.criar(q.clone(), Some(&png(128)), None, "painel").unwrap().id);
    assert_eq!((x.estado, x.erro.as_str()), (Estado::Pronta, ""));
    assert!(x.estimativa.is_none() && x.custo.is_none() && x.arquivos.contains(&"textura-cor.png".to_string()));
    assert!(!t.pasta_da_tarefa(&x.id).join("modelo.ply").exists());
    std::thread::sleep(Duration::from_millis(100));
    let mut passos = Vec::new();
    while let Ok(m) = mudancas.try_recv() {
        passos.push((m.etapa, m.progresso));
    }
    let meio = local::Andamento::default().linha("[4/7] x").unwrap().1;
    assert!(passos.iter().any(|(e, p)| e == "gerando a forma" && p.is_some_and(|p| p > meio)), "{passos:?}");

    // sem o modelo.glb, o fim do log explica
    com("Write-Output 'CUDA error: out of memory'\nexit 1\n");
    let x = esperar(&t, &t.criar(q.clone(), Some(&png(128)), None, "painel").unwrap().id);
    assert!(x.estado == Estado::Erro && x.erro.contains("faltou memória"), "{}", x.erro);

    // cancelar encerra o processo; no meio, o modelo não sai do disco
    com("Write-Output '[5/7] x'\nStart-Sleep 60\n");
    let id = t.criar(q, Some(&png(128)), None, "painel").unwrap().id;
    while t.tarefa(&id).unwrap().etapa != "montando a malha" {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(t.remover_modelo(modelos::TRELLIS_512).unwrap_err().contains("sendo gerado"));
    let t0 = Instant::now();
    t.cancelar(&id);
    assert_eq!(esperar(&t, &id).estado, Estado::Cancelada);
    assert!(t0.elapsed() < Duration::from_secs(5));
}

/// A foto opaca tem o fundo tirado num passo próprio, e a geração recebe o PNG transparente; se o recorte falha, segue com a original.
#[cfg(windows)]
#[test]
fn recorta_antes_de_gerar() {
    let dir = pasta("recorte");
    let t = abrir(&dir);
    std::fs::create_dir_all(dir.join("3d")).unwrap();
    let (pronto, ps1, solta) = (dir.join("pronto.glb"), dir.join("falso.ps1"), dir.join("solta.png"));
    std::fs::write(&pronto, glb::exemplo()).unwrap();
    image::RgbaImage::from_pixel(128, 128, image::Rgba([200, 30, 30, 128])).save(&solta).unwrap();
    assert!(!local::opaca(&solta));
    let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
    std::fs::write(dir.join("3d").join("local.json"), serde_json::to_vec(&ConfigLocal { dispositivo: "cpu".into(), comando }).unwrap()).unwrap();
    let q = Pedido3d { tipo: Tipo::Imagem, modelo: modelos::TRELLIS_512.into(), textura: true, ..texto(LOCAL) };
    for (recorta, espera) in [(true, "--image recorte-entrada_cutout.png"), (false, "--image entrada.png")] {
        let recorte = if recorta { format!("Copy-Item '{}' recorte-entrada_cutout.png", solta.display()) } else { "exit 1".into() };
        std::fs::write(&ps1, format!("if ($args -contains '--bg-only') {{ {recorte}; exit 0 }}\nWrite-Output ('ARGS ' + ($args -join ' '))\nCopy-Item '{}' modelo.glb\n", pronto.display())).unwrap();
        let x = esperar(&t, &t.criar(q.clone(), Some(&png(255)), None, "painel").unwrap().id);
        assert_eq!((x.estado, x.erro.as_str()), (Estado::Pronta, ""));
        let p = t.pasta_da_tarefa(&x.id);
        assert!(std::fs::read_to_string(p.join("executor.log")).unwrap().contains(espera));
        assert!(!p.join("recorte-entrada_cutout.png").exists());
    }
}

/// Os outros ângulos chegam ao trellis-cli com o grau certo, e aperfeiçoar parte da peça pronta com as mesmas fotos.
#[cfg(windows)]
#[test]
fn varias_fotos_e_aperfeicoar() {
    let dir = pasta("vistas");
    let t = abrir(&dir);
    std::fs::create_dir_all(dir.join("3d")).unwrap();
    let (pronto, ps1) = (dir.join("pronto.glb"), dir.join("falso.ps1"));
    std::fs::write(&pronto, glb::exemplo()).unwrap();
    std::fs::write(&ps1, format!("Write-Output ('ARGS ' + ($args -join ' '))\nCopy-Item '{}' modelo.glb\n", pronto.display())).unwrap();
    let comando = ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1.display().to_string()].map(String::from).to_vec();
    std::fs::write(dir.join("3d").join("local.json"), serde_json::to_vec(&ConfigLocal { dispositivo: "cpu".into(), comando }).unwrap()).unwrap();
    let args = |id: &str| std::fs::read_to_string(t.pasta_da_tarefa(id).join("executor.log")).unwrap();

    let q = Pedido3d { tipo: Tipo::Imagem, modelo: modelos::TRELLIS_512.into(), textura: true, faces: Some(5000), semente: Some(7), ..texto(LOCAL) };
    let fotos = |nomes: &[&str]| Arquivos { imagem: Some(png(128)), vistas: nomes.iter().map(|n| (n.to_string(), png(128))).collect(), ..Default::default() };
    let x = esperar(&t, &t.criar_com(q.clone(), &fotos(&["costas", "direita"]), "painel").unwrap().id);
    assert_eq!((x.estado, x.erro.as_str()), (Estado::Pronta, ""));
    let a = args(&x.id);
    assert!(a.contains("--image entrada.png") && a.contains("--view entrada-direita.png:90 --view entrada-costas.png:180") && !a.contains("--refine-mesh"), "{a}");
    assert!(x.arquivos.contains(&"entrada-costas.png".to_string()) && x.pode_aperfeicoar());

    let y = esperar(&t, &t.aperfeicoar(&x.id, "painel").unwrap().id);
    assert_eq!((y.estado, y.erro.as_str(), y.pedido.tipo), (Estado::Pronta, "", Tipo::Refino));
    let a = args(&y.id);
    for parte in ["--res 1024", "--seed 7", "--faces 5000", "--view entrada-costas.png:180", "--refine-mesh entrada.glb"] {
        assert!(a.contains(parte), "{parte}: {a}");
    }
    // a original fica, e a aperfeiçoada não se aperfeiçoa de novo
    assert!(y.id != x.id && t.arquivo(&x.id, "modelo.glb").is_some());
    assert!(!y.pode_aperfeicoar() && t.aperfeicoar(&y.id, "painel").is_err() && t.aperfeicoar("nada", "painel").is_err());
    // depois de reabrir, a tarefa gravada ainda diz que dá
    assert!(abrir(&dir).tarefa(&x.id).unwrap().pode_aperfeicoar());

    let recusa = |q: &Pedido3d, a: &Arquivos| t.criar_com(q.clone(), a, "painel").unwrap_err().mensagem;
    assert!(recusa(&q, &fotos(&["cima"])).contains("ângulo desconhecido"));
    assert!(recusa(&Pedido3d { modelo: modelos::TRIPOSR.into(), ..q.clone() }, &fotos(&["costas"])).contains("mais de uma foto"));
    let ruim = Arquivos { vistas: [("costas".to_string(), b"nada".to_vec())].into(), ..fotos(&[]) };
    assert!(recusa(&q, &ruim).contains("foto costas"));
    let refino = Pedido3d { tipo: Tipo::Refino, ..q };
    assert!(recusa(&refino, &fotos(&[])).contains("faltam"));
    assert!(recusa(&refino, &Arquivos { malha: Some(glb::exemplo()), ..fotos(&[]) }).contains("1024"));
}

/// A versão leve sai de uma peça de qualquer origem, sem aceite nem modelo baixado, e guarda a nota e quem fez a original.
#[test]
fn otimizar_para_jogo() {
    let dir = pasta("otimizar");
    let t = abrir(&dir);
    let recusa = |r: Result<Tarefa3d, Falha>| r.unwrap_err().mensagem;
    assert!(recusa(t.otimizar("nada", Uso::Normal, None, "painel")).contains("não existe"));
    assert!(recusa(t.otimizar_arquivo(b"nada".to_vec(), "x", Uso::Normal, None, "painel")).contains(".glb"));
    assert!(recusa(t.otimizar_arquivo(glb::exemplo(), "x", Uso::Normal, Some(0.5), "painel")).contains("semelhança"));
    // pouca malha: a tarefa termina dizendo o motivo
    let x = esperar(&t, &t.otimizar_arquivo(glb::exemplo(), "triângulo", Uso::Normal, None, "painel").unwrap().id);
    assert_eq!((x.estado, x.pode_otimizar()), (Estado::Erro, false));
    assert!(!x.erro.is_empty() && x.otimizacao.is_none());

    // uma peça pronta da Tripo, com uma chapa ondulada de 20 mil triângulos
    let original = Tarefa3d {
        id: "3d-original".into(),
        pedido: Pedido3d { modelo: "v3.5".into(), ..texto("tripo") },
        estado: Estado::Pronta,
        arquivos: vec!["modelo.glb".into()],
        ..Default::default()
    };
    std::fs::create_dir_all(t.pasta_da_tarefa(&original.id)).unwrap();
    std::fs::write(t.pasta_da_tarefa(&original.id).join("modelo.glb"), chapa(100)).unwrap();
    t.tarefas.lock().unwrap().insert(original.id.clone(), original.clone());
    let y = esperar(&t, &t.otimizar(&original.id, Uso::Longe, Some(0.98), "painel").unwrap().id);
    assert_eq!((y.estado, y.erro.as_str(), y.pedido.modelo.as_str()), (Estado::Pronta, "", "tripo:v3.5"));
    let (o, r) = (y.otimizacao.clone().unwrap(), y.resumo.clone().unwrap());
    assert!(o.alcancou && o.imagem >= 0.98 && o.antes_triangulos == 20_000 && r.triangulos < 10_000, "{o:?} {r:?}");
    // a original fica, e a leve não se otimiza de novo, nem depois de reabrir
    assert_eq!(t.tarefa(&original.id), Some(original));
    assert!(!y.pode_otimizar() && t.otimizar(&y.id, Uso::Perto, None, "painel").is_err());
    assert_eq!(abrir(&dir).tarefa(&y.id).unwrap().otimizacao, Some(o));
}

/// As tiras só partem de uma peça original e pronta, e uma versão de tiras não gera outra.
#[test]
fn tiras_de_cabelo_so_da_original() {
    let dir = pasta("tiras");
    let t = abrir(&dir);
    let por = |id: &str, tipo: Tipo, estado: Estado| {
        let x = Tarefa3d { id: id.into(), pedido: Pedido3d { tipo, ..texto("tripo") }, estado, arquivos: vec!["modelo.glb".into()], ..Default::default() };
        t.tarefas.lock().unwrap().insert(id.into(), x);
    };
    por("3d-tiras", Tipo::Cabelo, Estado::Pronta);
    por("3d-leve", Tipo::Otimizar, Estado::Pronta);
    por("3d-gerando", Tipo::Imagem, Estado::Gerando);
    let recusa = |id: &str| t.tiras_de_cabelo(id, cabelo::Detalhe::Leve, "painel").unwrap_err().mensagem;
    assert!(recusa("nada").contains("não existe"));
    for id in ["3d-tiras", "3d-leve", "3d-gerando"] {
        assert!(recusa(id).contains("original"), "{id}");
    }
    assert!(!t.tarefa("3d-tiras").unwrap().pode_otimizar());
    // sem o arquivo na pasta não há o que abrir
    assert!(t.abrir_no_blender("3d-tiras").unwrap_err().mensagem.contains("pronta"));
    // tarefas gravadas antes desta versão continuam abrindo
    let velha: Pedido3d = serde_json::from_str(r#"{"tipo":"otimizar"}"#).unwrap();
    assert_eq!(velha.detalhe, cabelo::Detalhe::Detalhado);
}

/// Com o Blender de verdade: `CABELO_GLB` aponta para um .glb só com o cabelo.
#[test]
#[ignore = "precisa do Blender e de CABELO_GLB"]
fn tiras_de_cabelo_no_blender() {
    let dir = pasta("tiras-blender");
    let t = abrir(&dir);
    let original = Tarefa3d { id: "3d-original".into(), pedido: texto("tripo"), estado: Estado::Pronta, arquivos: vec!["modelo.glb".into()], ..Default::default() };
    std::fs::create_dir_all(t.pasta_da_tarefa(&original.id)).unwrap();
    std::fs::copy(std::env::var("CABELO_GLB").unwrap(), t.pasta_da_tarefa(&original.id).join("modelo.glb")).unwrap();
    t.tarefas.lock().unwrap().insert(original.id.clone(), original.clone());
    let fim = |id: &str| {
        let ate = Instant::now() + Duration::from_secs(90);
        while !t.tarefa(id).unwrap().estado.terminou() && Instant::now() < ate {
            std::thread::sleep(Duration::from_millis(50));
        }
        esperar(&t, id)
    };
    let y = fim(&t.tiras_de_cabelo(&original.id, cabelo::Detalhe::Leve, "painel").unwrap().id);
    assert_eq!((y.estado, y.erro.as_str(), y.pedido.modelo.as_str()), (Estado::Pronta, "", "tripo:"));
    let r = y.tiras.clone().unwrap();
    assert!(r.tiras > 20 && r.cobertura > 0.9 && y.resumo.clone().unwrap().triangulos <= 5000, "{r:?}");
    for a in ["modelo.glb", "cabelo.fbx", "previa.png", "textura-cor.png", "textura-normal.png"] {
        assert!(t.arquivo(&y.id, a).is_some(), "falta {a}: {:?}", y.arquivos);
    }
    assert!(!t.pasta_da_tarefa(&y.id).join("cabelo.py").exists());
    assert_eq!(t.tarefa(&original.id), Some(original.clone()));
    // cancelar no meio fecha o Blender
    let z = t.tiras_de_cabelo(&original.id, cabelo::Detalhe::Detalhado, "painel").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    assert!(t.cancelar(&z.id));
    assert_eq!(fim(&z.id).estado, Estado::Cancelada);
}

/// Um `.glb` sem textura: `n` × `n` quadrados, com uma onda leve.
fn chapa(n: usize) -> Vec<u8> {
    let l = n + 1;
    let ponto = |i: usize| [(i % l) as f32 / n as f32, (i / l) as f32 / n as f32, ((i % l) as f32 / n as f32 * 6.0).sin() * 0.05];
    let mut bin: Vec<u8> = (0..l * l).flat_map(ponto).flat_map(f32::to_le_bytes).collect();
    let pos = bin.len();
    let quadro = |q: usize| {
        let a = (q / n * l + q % n) as u32;
        [a, a + 1, a + l as u32 + 1, a, a + l as u32 + 1, a + l as u32]
    };
    bin.extend((0..n * n).flat_map(quadro).flat_map(u32::to_le_bytes));
    let json = json!({
        "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": [{ "buffer": 0, "byteLength": pos }, { "buffer": 0, "byteOffset": pos, "byteLength": bin.len() - pos }],
        "accessors": [
            { "bufferView": 0, "componentType": 5126, "count": l * l, "type": "VEC3", "min": [0, 0, -0.05], "max": [1, 1, 0.05] },
            { "bufferView": 1, "componentType": 5125, "count": n * n * 6, "type": "SCALAR" }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
    });
    let mut json = json.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut b = b"glTF".to_vec();
    b.extend(2u32.to_le_bytes());
    b.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
    for (tipo, dados) in [(b"JSON", &json), (b"BIN\0", &bin)] {
        b.extend((dados.len() as u32).to_le_bytes());
        b.extend(tipo);
        b.extend(dados);
    }
    b
}

/// Remover apaga só a pasta do modelo; a parte comum pela metade sai com o último TRELLIS.2 e as tarefas ficam.
#[test]
fn remover_modelo_local() {
    let dir = pasta("remover");
    let t = abrir(&dir);
    let m3d = dir.join("3d");
    let em = |p: &str| m3d.join("modelos").join(p);
    for p in ["triposr", "trellis2-512", "trellis2-1024", "trellis2-comum/programa"] {
        std::fs::create_dir_all(em(p)).unwrap();
        std::fs::write(em(p).join("x.bin"), [0; 1000]).unwrap();
    }
    std::fs::create_dir_all(m3d.join("tarefas").join("3d-a")).unwrap();
    std::fs::create_dir_all(m3d.join("triposr")).unwrap();
    assert!(t.remover_modelo("../tarefas").is_err());
    let mostra = |id: &str| t.modelos_locais().into_iter().find(|m| m["id"] == id).unwrap()["remover"].clone();
    assert_eq!((mostra("trellis2-512")["bytes"].as_u64(), mostra("trellis2-512")["pastas"].as_array().unwrap().len()), (Some(1000), 1));
    t.remover_modelo("trellis2-512").unwrap();
    assert!(!em("trellis2-512").exists() && em("trellis2-1024").exists() && em("trellis2-comum").exists() && em("triposr").exists());
    assert_eq!((mostra("trellis2-1024")["bytes"].as_u64(), mostra("trellis2-1024")["pastas"].as_array().unwrap().len()), (Some(2000), 2));
    t.remover_modelo("trellis2-1024").unwrap();
    assert!(!em("trellis2-comum").exists() && em("triposr").exists());
    // a instalação em Python só sai quando se pede
    assert!(t.instalacao_antiga().is_some() && m3d.join("triposr").exists());
    t.remover_instalacao_antiga().unwrap();
    assert!(t.instalacao_antiga().is_none() && em("triposr").exists() && m3d.join("tarefas").join("3d-a").exists());
}

/// O recorte de fundo é um download próprio, sem aceite e sem nada do DINOv3, e divide os arquivos com o TRELLIS.2.
#[test]
fn recorte_de_fundo_sozinho() {
    let r = &modelos::RECORTE_DE_FUNDO;
    assert!(r.aceite.is_empty() && !r.trellis() && r.nomes().is_empty());
    assert!(r.licencas.iter().all(|l| !l.nome.contains("DINOv3")));
    // não é um modelo que faz peças
    assert!(modelos::achar(modelos::RECORTADOR).is_none() && !modelos::e_triposr(modelos::RECORTADOR));
    let dir = pasta("recorte-sozinho");
    let t = abrir(&dir);
    let so_dele = t.bytes_do_download(r);
    let dos_pesos = |id: &str| modelos::achar(id).unwrap().bytes_dos_pesos();
    for id in [modelos::TRELLIS_512, modelos::TRELLIS_1024] {
        assert_eq!(t.bytes_do_download(modelos::achar(id).unwrap()), so_dele + dos_pesos(id), "o TRELLIS.2 traz o mesmo recorte");
    }
    assert!(!t.recorte_pronto());
    let em = |p: &str| dir.join("3d").join("modelos").join(p);
    for p in ["trellis2-512", "trellis2-comum"] {
        std::fs::create_dir_all(em(p)).unwrap();
    }
    // com um TRELLIS.2 aqui, o recorte não sai; sem nenhum, sai
    assert!(t.remover_modelo(modelos::RECORTADOR).unwrap_err().contains("TRELLIS.2"));
    assert!(em("trellis2-comum").exists());
    std::fs::remove_dir_all(em("trellis2-512")).unwrap();
    t.remover_modelo(modelos::RECORTADOR).unwrap();
    assert!(!em("trellis2-comum").exists());
}

#[test]
fn catalogo_local() {
    let dir = pasta("catalogo");
    let t = abrir(&dir);
    // o nível vem do medido
    let niveis: Vec<_> = modelos::MODELOS.iter().map(|m| m.nivel()).collect();
    assert_eq!(niveis, [Some(modelos::Nivel::Baixo), Some(modelos::Nivel::Medio), Some(modelos::Nivel::Alto)]);
    // sem aceitar a licença do DINOv3 nada é baixado
    assert!(t.baixar_modelo(modelos::TRELLIS_512, false).unwrap_err().contains("licença"));
    assert!(!dir.join("3d").join("modelos").exists());
    // a texturização local precisa do TRELLIS.2 e de uma imagem
    let recusa = |modelo: &str, i: Option<&[u8]>| {
        let q = Pedido3d { tipo: Tipo::Textura, modelo: modelo.into(), prompt: "couro".into(), ..texto(LOCAL) };
        t.preparar(&q, i, Some(&glb::exemplo())).map(|_| ()).unwrap_err().mensagem
    };
    assert!(recusa(modelos::TRIPOSR, Some(&png(128))).contains("não texturiza"));
    assert!(recusa(modelos::TRELLIS_512, None).contains("imagem de referência"));
    assert!(previa::desenhar(&glb::exemplo(), 64).is_some());
}
