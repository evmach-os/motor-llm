//! O serviço gRPC externo `motorllm.v1.Motor` (contrato em `protocolo/proto/motorllm.proto`).

use crate::Nucleo;
use crate::config::Residencia;
use crate::geracao::Depuracao;
use crate::registro::agora_ms;
use crate::saida::{Falha, Saida};
use futures_util::Stream;
use protocolo::externo as ex;
use serde_json::json;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tonic::{Request, Response, Status, Streaming};

/// Até 64 MB por mensagem (quadros e imagens crus).
pub const MAX_MENSAGEM: usize = 64 << 20;

type Fluxo<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send>>;

#[derive(Clone)]
pub struct Servico {
    nucleo: Arc<Nucleo>,
}

impl Servico {
    pub fn novo(nucleo: Arc<Nucleo>) -> Self {
        Self { nucleo }
    }

    /// O serviço pronto para o `tonic` (com o limite de mensagem).
    pub fn servidor(nucleo: Arc<Nucleo>) -> ex::motor_server::MotorServer<Servico> {
        ex::motor_server::MotorServer::new(Self::novo(nucleo)).max_decoding_message_size(MAX_MENSAGEM).max_encoding_message_size(MAX_MENSAGEM)
    }

    /// Sem provedor no pedido, vale o padrão da função 3D (ou a reserva dele).
    fn pedido_3d(&self, r: &ex::Pedido3d) -> Result<crate::tresd::Pedido3d, Status> {
        let mut q = pedido_3d(r)?;
        if q.provedor.is_empty() {
            let p = self.nucleo.config().padroes.tresd;
            (q.provedor, q.modelo) = crate::tresd::separar(&self.nucleo.comp.tresd.em_uso(&p).unwrap_or(p.modelo));
        }
        Ok(q)
    }

    fn bem_vindo(&self, conexao: &str) -> ex::DoMotor {
        ex::DoMotor {
            conteudo: Some(ex::do_motor::Conteudo::BemVindo(ex::BemVindo {
                versao_protocolo: ex::VERSAO_PROTOCOLO,
                versao_motor: crate::VERSAO_MOTOR.into(),
                modelos: self.nucleo.listar_modelos(),
                modelo_padrao: self.nucleo.modelo_ou_padrao(""),
                conexao_id: conexao.into(),
                online_aceito: self.nucleo.comp.online.aceito(),
            })),
        }
    }
}

fn erro(tx: &mpsc::UnboundedSender<Result<ex::DoMotor, Status>>, f: Falha, pedido_id: &str, sessao_id: &str) {
    let _ = tx.send(Ok(ex::DoMotor { conteudo: Some(ex::do_motor::Conteudo::Erro(f.para_erro(pedido_id, sessao_id))) }));
}

#[tonic::async_trait]
impl ex::motor_server::Motor for Servico {
    type CanalStream = Fluxo<ex::DoMotor>;

    async fn canal(&self, req: Request<Streaming<ex::DoCliente>>) -> Result<Response<Self::CanalStream>, Status> {
        let transporte = if req.remote_addr().is_some() { "tcp" } else { "pipe" };
        let mut entrada = req.into_inner();
        let n = self.nucleo.clone();
        let conexao = n.comp.proximo_id("c-");
        n.comp.conexoes.lock().unwrap().insert(
            conexao.clone(),
            crate::Conexao { id: conexao.clone(), cliente: "(sem nome)".into(), transporte: transporte.into(), desde_ms: agora_ms() as u64, pedidos: 0 },
        );
        n.comp.registro.publicar(json!({ "tipo": "conexao", "acao": "aberta", "conexao": conexao, "transporte": transporte }));
        let (tx, rx) = mpsc::unbounded_channel::<Result<ex::DoMotor, Status>>();
        let _ = tx.send(Ok(self.bem_vindo(&conexao)));

        // estados dos modelos, empurrados enquanto o canal estiver aberto
        {
            let mut estados = n.assinar_estados();
            let tx = tx.clone();
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = tx.closed() => break,
                        r = estados.recv() => match r {
                            Ok(e) => { let _ = tx.send(Ok(ex::DoMotor { conteudo: Some(ex::do_motor::Conteudo::EstadoModelo(e)) })); }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                }
            });
        }

        // o que o cliente manda
        let eu = self.clone();
        tokio::spawn(async move {
            let mut cliente = String::from("(sem nome)");
            loop {
                let msg = tokio::select! {
                    _ = tx.closed() => break,
                    m = entrada.message() => m,
                };
                let Ok(Some(msg)) = msg else { break };
                let Some(c) = msg.conteudo else { continue };
                let contar = || {
                    if let Some(x) = n.comp.conexoes.lock().unwrap().get_mut(&conexao) {
                        x.pedidos += 1;
                    }
                };
                match c {
                    ex::do_cliente::Conteudo::Ola(o) => {
                        cliente = if o.cliente.trim().is_empty() { "(sem nome)".into() } else { o.cliente.trim().to_string() };
                        if let Some(x) = n.comp.conexoes.lock().unwrap().get_mut(&conexao) {
                            x.cliente = cliente.clone();
                        }
                        n.comp.registro.publicar(json!({ "tipo": "conexao", "acao": "ola", "conexao": conexao, "cliente": cliente, "versao_protocolo": o.versao_protocolo }));
                        let _ = tx.send(Ok(eu.bem_vindo(&conexao)));
                    }
                    ex::do_cliente::Conteudo::AbrirSessao(a) => {
                        let (pid, sid) = (a.pedido_id.clone(), a.sessao_id.clone());
                        if let Err(f) = n.abrir_sessao(a, &conexao, Saida::Canal(tx.clone())) {
                            erro(&tx, f, &pid, &sid);
                        }
                    }
                    ex::do_cliente::Conteudo::Adicionar(a) => {
                        let (pid, sid) = (a.pedido_id.clone(), a.sessao_id.clone());
                        if let Err(f) = n.adicionar(a, Saida::Canal(tx.clone())) {
                            erro(&tx, f, &pid, &sid);
                        }
                    }
                    ex::do_cliente::Conteudo::Gerar(g) => {
                        contar();
                        let (pid, sid) = (g.pedido_id.clone(), g.sessao_id.clone());
                        if let Err(f) = n.gerar(g, &format!("grpc:{cliente}"), &conexao, Saida::Canal(tx.clone()), Depuracao::default()) {
                            erro(&tx, f, &pid, &sid);
                        }
                    }
                    ex::do_cliente::Conteudo::Cancelar(c) => {
                        n.cancelar(&c.pedido_id);
                    }
                    ex::do_cliente::Conteudo::FecharSessao(f) => {
                        n.fechar_sessao(&f.sessao_id);
                    }
                    ex::do_cliente::Conteudo::Escolher(e) => {
                        contar();
                        let (pid, sid) = (e.pedido_id.clone(), e.sessao_id.clone());
                        if let Err(f) = n.escolher(e, crate::escolher::Resposta::Canal(tx.clone())) {
                            erro(&tx, f, &pid, &sid);
                        }
                    }
                    ex::do_cliente::Conteudo::Resultado(r) => {
                        // sem resposta; decisão desconhecida ou já fechada → Erro com o pedido vazio (só registro)
                        if let Err(m) = n.resultado(&r) {
                            erro(&tx, Falha::nova(ex::CodigoErro::PedidoInvalido, m), "", "");
                        }
                    }
                    ex::do_cliente::Conteudo::Ping(p) => {
                        let _ = tx.send(Ok(ex::DoMotor { conteudo: Some(ex::do_motor::Conteudo::Pong(ex::Pong { t: p.t })) }));
                    }
                }
            }
            // o cliente parou de mandar (fechou o canal ou caiu): o que ele pediu e ainda roda, para
            n.cancelar_da_conexao(&conexao);
            n.comp.conexoes.lock().unwrap().remove(&conexao);
            n.comp.registro.publicar(json!({ "tipo": "conexao", "acao": "fechada", "conexao": conexao, "cliente": cliente }));
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    type GerarStream = Fluxo<ex::EventoGeracao>;

    async fn gerar(&self, req: Request<ex::PedidoGerar>) -> Result<Response<Self::GerarStream>, Status> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.nucleo.gerar_avulso(req.into_inner(), "grpc:avulso", Saida::Gerar(tx)).map_err(|f| f.status())?;
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn modelos(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaModelos>, Status> {
        Ok(Response::new(ex::ListaModelos { modelos: self.nucleo.listar_modelos(), padrao: self.nucleo.comp.modelo_padrao() }))
    }

    type CarregarStream = Fluxo<ex::ProgressoCarga>;

    async fn carregar(&self, req: Request<ex::PedidoCarregar>) -> Result<Response<Self::CarregarStream>, Status> {
        let r = req.into_inner();
        let residencia = match ex::Residencia::try_from(r.residencia).unwrap_or(ex::Residencia::Padrao) {
            ex::Residencia::Padrao => None,
            ex::Residencia::Disco => Some(Residencia::Disco),
            ex::Residencia::Ram => Some(Residencia::Ram),
            ex::Residencia::Vram => Some(Residencia::Vram),
        };
        if !r.dispositivo.is_empty() && !crate::sistema::dispositivo_valido(&r.dispositivo) {
            return Err(Status::invalid_argument(format!("dispositivo \"{}\" não existe nesta máquina", r.dispositivo)));
        }
        let mut estados = self.nucleo.assinar_estados();
        let disp = (!r.dispositivo.is_empty()).then_some(r.dispositivo.as_str());
        let (inst, mut pronto) = self.nucleo.carregar(&r.modelo, disp, residencia).map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let n = self.nucleo.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    r = &mut pronto => {
                        let m = crate::modelo_ex(&n.comp, &inst, &inst.info());
                        match r {
                            Ok(Ok(())) => { let _ = tx.send(Ok(ex::ProgressoCarga { modelo: Some(m), etapa: "pronto".into(), progresso: 1.0 })); }
                            Ok(Err(f)) => { let _ = tx.send(Err(f.status())); }
                            Err(_) => { let _ = tx.send(Err(Status::aborted("o motor encerrou durante a carga"))); }
                        }
                        break;
                    }
                    e = estados.recv() => {
                        if let Ok(e) = e
                            && let Some(m) = e.modelo
                            && m.nome == inst.modelo && m.dispositivo == inst.dispositivo
                        {
                            let etapa = inst.info().etapa;
                            let _ = tx.send(Ok(ex::ProgressoCarga { progresso: m.progresso, modelo: Some(m), etapa }));
                        }
                    }
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn descarregar(&self, req: Request<ex::PedidoDescarregar>) -> Result<Response<ex::Vazio>, Status> {
        self.nucleo.descarregar(&req.into_inner().modelo).map_err(|f| f.status())?;
        Ok(Response::new(ex::Vazio {}))
    }

    async fn saude(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::EstadoMotor>, Status> {
        Ok(Response::new(self.nucleo.estado_motor()))
    }

    async fn ferramentas(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaFerramentas>, Status> {
        Ok(Response::new(crate::internas::lista(&self.nucleo.config().ferramentas_internas)))
    }

    async fn tarefas(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaTarefas>, Status> {
        let a = self.nucleo.comp.aprendizado.clone();
        aprender(move || Ok(a.tarefas())).await
    }

    async fn tarefa(&self, req: Request<ex::PedidoTarefa>) -> Result<Response<ex::DetalheTarefa>, Status> {
        let (a, r) = (self.nucleo.comp.aprendizado.clone(), req.into_inner());
        let modelo = self.nucleo.modelo_ou_padrao(&r.modelo);
        aprender(move || a.tarefa(&modelo, &r.tarefa)).await
    }

    async fn zerar_tarefa(&self, req: Request<ex::PedidoTarefa>) -> Result<Response<ex::Vazio>, Status> {
        let (a, r) = (self.nucleo.comp.aprendizado.clone(), req.into_inner());
        let modelo = self.nucleo.modelo_ou_padrao(&r.modelo);
        aprender(move || a.zerar(&modelo, &r.tarefa).map(|()| ex::Vazio {})).await
    }

    async fn exportar_tarefa(&self, req: Request<ex::PedidoTarefa>) -> Result<Response<ex::ArquivoTarefa>, Status> {
        let (a, r) = (self.nucleo.comp.aprendizado.clone(), req.into_inner());
        let modelo = self.nucleo.modelo_ou_padrao(&r.modelo);
        aprender(move || a.exportar(&modelo, &r.tarefa).map(|conteudo| ex::ArquivoTarefa { modelo, tarefa: r.tarefa, conteudo })).await
    }

    async fn importar_tarefa(&self, req: Request<ex::ArquivoTarefa>) -> Result<Response<ex::Vazio>, Status> {
        let (a, r) = (self.nucleo.comp.aprendizado.clone(), req.into_inner());
        let modelo = self.nucleo.modelo_ou_padrao(&r.modelo);
        aprender(move || a.importar(&modelo, &r.tarefa, &r.conteudo).map(|()| ex::Vazio {})).await
    }

    async fn reprocessar(&self, req: Request<ex::PedidoReprocessar>) -> Result<Response<ex::Vazio>, Status> {
        let (a, r) = (self.nucleo.comp.aprendizado.clone(), req.into_inner());
        let modelo = self.nucleo.modelo_ou_padrao(&r.modelo);
        aprender(move || a.reprocessar(&modelo, &r.tarefa, &r.recompensas).map(|_| ex::Vazio {})).await
    }

    async fn online(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::EstadoOnline>, Status> {
        let o = self.nucleo.comp.online.clone();
        // a DPAPI das chaves (só para saber SE há chave; a chave em si nunca sai) roda fora das threads do gRPC
        tokio::task::spawn_blocking(move || o.estado_ex()).await.map(Response::new).map_err(|e| Status::internal(e.to_string()))
    }

    async fn decidir_consentimento(&self, req: Request<ex::PedidoConsentimento>) -> Result<Response<ex::EstadoOnline>, Status> {
        let r = req.into_inner();
        let origem = if r.origem.trim().is_empty() { "grpc".to_string() } else { format!("grpc:{}", r.origem.trim()) };
        let n = self.nucleo.clone();
        let feito = tokio::task::spawn_blocking(move || {
            if r.aceitar { n.aceitar_online(r.versao_texto, &origem) } else { n.revogar_online(&origem) }.map(|()| n.comp.online.estado_ex())
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?;
        feito.map(Response::new).map_err(Status::failed_precondition)
    }

    async fn desempenho(&self, req: Request<ex::PedidoDesempenho>) -> Result<Response<ex::ListaDesempenho>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        let max = if r.max == 0 { 1_000 } else { r.max as usize };
        aprender(move || {
            let medidas = n.comp.desempenho.listar(r.desde_unix_ms.max(0) as u64, max).iter().map(|m| m.para_ex()).collect();
            Ok(ex::ListaDesempenho { medidas })
        })
        .await
    }

    async fn modelos3d(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::Estado3d>, Status> {
        let n = self.nucleo.clone();
        aprender(move || {
            let (o, t) = (&n.comp.online, &n.comp.tresd);
            let mut provedores: Vec<ex::Provedor3d> = crate::tresd::provedores::PROVEDORES
                .iter()
                .map(|p| ex::Provedor3d {
                    id: p.id.into(),
                    nome: p.nome.into(),
                    pronto: o.chave(p.id).is_some(),
                    aviso: p.aviso.into(),
                    modelos: p
                        .modelos
                        .iter()
                        .map(|m| ex::Modelo3d { id: m.id.into(), descricao: m.descricao.into(), texto: m.texto, imagem: m.imagem, textura: m.textura })
                        .collect(),
                })
                .collect();
            provedores.push(ex::Provedor3d {
                id: crate::tresd::LOCAL.into(),
                nome: "Neste computador".into(),
                pronto: crate::tresd::modelos::todos().iter().any(|m| t.modelo_baixado(m)),
                aviso: "Nada sai do computador. Baixe os modelos na tela Modelos do motor, aba Modelagem 3D.".into(),
                // só os que já dá para usar
                modelos: crate::tresd::modelos::todos()
                    .into_iter()
                    .filter(|m| t.modelo_baixado(m))
                    .map(|m| ex::Modelo3d { id: m.id.into(), descricao: format!("{}: {}", m.nome, m.descricao), texto: false, imagem: true, textura: m.textura })
                    .collect(),
            });
            Ok(ex::Estado3d { consentimento_aceito: o.aceito(), provedores })
        })
        .await
    }

    async fn estimar3d(&self, req: Request<ex::Pedido3d>) -> Result<Response<ex::Custo3d>, Status> {
        let (t, q) = (self.nucleo.comp.tresd.clone(), self.pedido_3d(req.get_ref())?);
        let r = tokio::task::spawn_blocking(move || t.estimar(&q)).await.map_err(|e| Status::internal(e.to_string()))?;
        r.map(|c| Response::new(c.as_ref().map(custo_3d).unwrap_or_default())).map_err(|f| f.status())
    }

    type Gerar3dStream = Fluxo<ex::Tarefa3d>;

    async fn gerar3d(&self, req: Request<ex::Pedido3d>) -> Result<Response<Self::Gerar3dStream>, Status> {
        let r = req.into_inner();
        let (n, q, a) = (self.nucleo.clone(), self.pedido_3d(&r)?, arquivos_3d(&r)?);
        // assina antes de criar: nenhuma mudança se perde
        let mudancas = n.comp.tresd.assinar();
        let t = n.comp.tresd.clone();
        let criada = tokio::task::spawn_blocking(move || {
            t.criar_com(q, &a, "grpc")
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))?
        .map_err(|f| f.status())?;
        Ok(Response::new(acompanhar_3d(n, mudancas, criada)))
    }

    type Aperfeicoar3dStream = Fluxo<ex::Tarefa3d>;

    async fn aperfeicoar3d(&self, req: Request<ex::PedidoTarefas3d>) -> Result<Response<Self::Aperfeicoar3dStream>, Status> {
        let (n, id) = (self.nucleo.clone(), req.into_inner().id);
        let mudancas = n.comp.tresd.assinar();
        let t = n.comp.tresd.clone();
        let criada = tokio::task::spawn_blocking(move || t.aperfeicoar(&id, "grpc")).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        Ok(Response::new(acompanhar_3d(n, mudancas, criada)))
    }

    type Otimizar3dStream = Fluxo<ex::Tarefa3d>;

    async fn otimizar3d(&self, req: Request<ex::PedidoOtimizar3d>) -> Result<Response<Self::Otimizar3dStream>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        let uso = uso_3d(&r.uso)?;
        if r.id.is_empty() && r.malha.is_empty() {
            return Err(Status::invalid_argument("diga a tarefa (id) ou mande o .glb (malha)"));
        }
        let mudancas = n.comp.tresd.assinar();
        let t = n.comp.tresd.clone();
        let criar = move || {
            if r.id.is_empty() { t.otimizar_arquivo(r.malha, &r.nome, uso, r.semelhanca, "grpc") } else { t.otimizar(&r.id, uso, r.semelhanca, "grpc") }
        };
        let criada = tokio::task::spawn_blocking(criar).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        Ok(Response::new(acompanhar_3d(n, mudancas, criada)))
    }

    async fn tarefas3d(&self, req: Request<ex::PedidoTarefas3d>) -> Result<Response<ex::ListaTarefas3d>, Status> {
        let id = req.into_inner().id;
        let tarefas = self.nucleo.comp.tresd.tarefas().iter().filter(|t| id.is_empty() || t.id == id).map(tarefa_3d).collect();
        Ok(Response::new(ex::ListaTarefas3d { tarefas }))
    }

    async fn cancelar3d(&self, req: Request<ex::PedidoTarefas3d>) -> Result<Response<ex::Vazio>, Status> {
        let id = req.into_inner().id;
        if self.nucleo.comp.tresd.cancelar(&id) {
            Ok(Response::new(ex::Vazio {}))
        } else {
            Err(Status::not_found("esta tarefa 3D não existe ou já terminou"))
        }
    }

    type Arquivo3dStream = Fluxo<ex::PedacoArquivo>;

    async fn arquivo3d(&self, req: Request<ex::PedidoArquivo3d>) -> Result<Response<Self::Arquivo3dStream>, Status> {
        let r = req.into_inner();
        let caminho = self.nucleo.comp.tresd.arquivo(&r.id, &r.nome).ok_or_else(|| Status::not_found("este arquivo não existe na tarefa"))?;
        let bytes = tokio::fs::read(&caminho).await.map_err(|e| Status::aborted(format!("não deu para ler o arquivo: {e}")))?;
        let total = bytes.len() as u64;
        let pedacos: Vec<_> = bytes.chunks(1 << 20).map(|p| Ok(ex::PedacoArquivo { dados: p.to_vec(), total })).collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pedacos))))
    }

    async fn modelos_imagem(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaModelosImagem>, Status> {
        let n = self.nucleo.clone();
        aprender(move || {
            let modelos = crate::imagens::modelos::todos()
                .into_iter()
                .map(|m| ex::ModeloImagem {
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: m.descricao.into(),
                    pronto: n.comp.imagens.modelo_baixado(m),
                    texto: m.texto,
                    forca: m.forca,
                    referencias: m.referencias as u32,
                    negativo: m.negativo,
                    passos: m.passos,
                    guia: m.guia,
                    largura: m.largura,
                    altura: m.altura,
                    multiplo: m.multiplo,
                    positivo_sugerido: m.positivo_sugerido.into(),
                    negativo_sugerido: m.negativo_sugerido.into(),
                    licenca: m.resumo_licenca.into(),
                    uso: Some(m.uso.no_contrato(crate::imagens::Imagens::cabe(m))),
                })
                .collect();
            Ok(ex::ListaModelosImagem { modelos })
        })
        .await
    }

    type GerarImagemStream = Fluxo<ex::TarefaImagem>;

    async fn gerar_imagem(&self, req: Request<ex::PedidoImagem>) -> Result<Response<Self::GerarImagemStream>, Status> {
        use crate::imagens::Modo;
        let r = req.into_inner();
        let modo = match r.modo.as_str() {
            "" | "texto" => Modo::Texto,
            "imagem" => Modo::Imagem,
            "referencia" => Modo::Referencia,
            "recorte" => Modo::Recorte,
            m => return Err(Status::invalid_argument(format!("modo desconhecido: \"{m}\" (use texto, imagem, referencia ou recorte)"))),
        };
        let q = crate::imagens::PedidoImagem {
            modelo: r.modelo,
            modo,
            positivo: r.positivo,
            negativo: r.negativo,
            largura: r.largura,
            altura: r.altura,
            passos: r.passos,
            guia: r.guia,
            forca: r.forca,
            semente: r.semente,
            quantidade: r.quantidade,
            prioridade: r.prioridade,
        };
        let (n, i) = (self.nucleo.clone(), self.nucleo.comp.imagens.clone());
        // assina antes de criar: nenhuma mudança se perde
        let mut mudancas = i.assinar();
        let criada = tokio::task::spawn_blocking(move || n.criar_imagem(q, &r.imagens, "grpc")).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let i = self.nucleo.comp.imagens.clone();
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(tarefa_imagem(&criada)));
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let atual = tokio::select! {
                    _ = tx.closed() => break, // quem pediu saiu: a tarefa continua
                    m = mudancas.recv() => match m {
                        Ok(t) if t.id == criada.id => t,
                        Ok(_) => continue,
                        // perdeu mudanças: o retrato de agora serve
                        Err(RecvError::Lagged(_)) => match i.tarefa(&criada.id) {
                            Some(t) => t,
                            None => break,
                        },
                        Err(_) => break,
                    },
                };
                if tx.send(Ok(tarefa_imagem(&atual))).is_err() || atual.estado.terminou() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn tarefas_imagem(&self, req: Request<ex::PedidoTarefasImagem>) -> Result<Response<ex::ListaTarefasImagem>, Status> {
        let id = req.into_inner().id;
        let tarefas = self.nucleo.comp.imagens.tarefas().iter().filter(|t| id.is_empty() || t.id == id).map(tarefa_imagem).collect();
        Ok(Response::new(ex::ListaTarefasImagem { tarefas }))
    }

    async fn cancelar_imagem(&self, req: Request<ex::PedidoTarefasImagem>) -> Result<Response<ex::Vazio>, Status> {
        if self.nucleo.comp.imagens.cancelar(&req.into_inner().id) { Ok(Response::new(ex::Vazio {})) } else { Err(Status::not_found("esta tarefa não existe ou já terminou")) }
    }

    type ArquivoImagemStream = Fluxo<ex::PedacoArquivo>;

    async fn arquivo_imagem(&self, req: Request<ex::PedidoArquivoImagem>) -> Result<Response<Self::ArquivoImagemStream>, Status> {
        let r = req.into_inner();
        let caminho = self.nucleo.comp.imagens.arquivo(&r.id, &r.nome).ok_or_else(|| Status::not_found("esta imagem não existe na tarefa"))?;
        let bytes = tokio::fs::read(&caminho).await.map_err(|e| Status::aborted(format!("não deu para ler a imagem: {e}")))?;
        let total = bytes.len() as u64;
        let pedacos: Vec<_> = bytes.chunks(1 << 20).map(|p| Ok(ex::PedacoArquivo { dados: p.to_vec(), total })).collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pedacos))))
    }

    // ─── v8: baixar, reservar e som ──────────────────────────────────────────────────────────────

    async fn baixaveis(&self, req: Request<ex::PedidoBaixaveis>) -> Result<Response<ex::ListaBaixaveis>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        fora_do_grpc(move || n.baixaveis(r.funcao.trim())).await
    }

    type BaixarStream = Fluxo<ex::Baixavel>;

    async fn baixar(&self, req: Request<ex::PedidoBaixar>) -> Result<Response<Self::BaixarStream>, Status> {
        let r = req.into_inner();
        let origem = if r.origem.trim().is_empty() { "grpc".to_string() } else { format!("grpc:{}", r.origem.trim()) };
        let n = self.nucleo.clone();
        let (f, i) = (r.funcao.clone(), r.id.clone());
        let primeira = tokio::task::spawn_blocking(move || n.baixar_modelo_de(&f, &i, &r.licenca_aceita, &origem)).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(primeira.clone()));
        let n = self.nucleo.clone();
        tokio::spawn(async move {
            let mut antes = primeira;
            // fechar o fluxo só para de acompanhar: o download continua
            while !crate::baixaveis::terminou(&antes) {
                tokio::select! {
                    _ = tx.closed() => break,
                    _ = tokio::time::sleep(std::time::Duration::from_millis(300)) => {}
                }
                let (n2, f, i) = (n.clone(), antes.funcao.clone(), antes.id.clone());
                let passo = tokio::task::spawn_blocking(move || match n2.recusa_da_fila(&f, &i) {
                    Some(e) => Err(e),
                    None => n2.baixavel(&f, &i),
                });
                let agora = match passo.await {
                    Ok(Ok(b)) => b,
                    Ok(Err(f)) => {
                        let _ = tx.send(Err(f.status()));
                        break;
                    }
                    Err(e) => {
                        let _ = tx.send(Err(Status::internal(e.to_string())));
                        break;
                    }
                };
                if (&agora.estado, agora.bytes_baixados, &agora.erro) != (&antes.estado, antes.bytes_baixados, &antes.erro) {
                    if tx.send(Ok(agora.clone())).is_err() {
                        break;
                    }
                    antes = agora;
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn cancelar_baixar(&self, req: Request<ex::PedidoBaixavel>) -> Result<Response<ex::Vazio>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        fora_do_grpc(move || n.cancelar_baixar(&r.funcao, &r.id).map(|()| ex::Vazio {})).await
    }

    type ReservarStream = Fluxo<ex::EstadoReserva>;

    async fn reservar(&self, req: Request<ex::PedidoReserva>) -> Result<Response<Self::ReservarStream>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        let r = tokio::task::spawn_blocking(move || n.conferir_reserva(&r)).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(self.nucleo.clone().reservar(r, tx));
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn modelos_som(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaModelosSom>, Status> {
        let n = self.nucleo.clone();
        aprender(move || {
            let modelos = crate::som::modelos::todos()
                .into_iter()
                .map(|m| ex::ModeloSom {
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: format!("{} {}", m.descricao, m.dica),
                    pronto: n.comp.som.modelo_baixado(m),
                    musica: m.musica,
                    efeito: m.efeito,
                    letra: m.letra,
                    repetir: true,
                    segundos_max: m.segundos_max,
                    licenca: m.resumo_licenca.into(),
                    uso: Some(m.uso.no_contrato(crate::som::Som::cabe(m))),
                })
                .collect();
            Ok(ex::ListaModelosSom { modelos })
        })
        .await
    }

    type GerarSomStream = Fluxo<ex::TarefaSom>;

    async fn gerar_som(&self, req: Request<ex::PedidoSom>) -> Result<Response<Self::GerarSomStream>, Status> {
        let r = req.into_inner();
        let tipo = crate::som::Tipo::ler(&r.tipo).ok_or_else(|| Status::invalid_argument(format!("tipo desconhecido: \"{}\" (use musica ou efeito)", r.tipo)))?;
        let q = crate::som::PedidoSom {
            modelo: r.modelo,
            tipo,
            prompt: r.prompt,
            letra: r.letra,
            segundos: r.segundos,
            bpm: r.bpm,
            tom: r.tom,
            repetir: r.repetir,
            semente: r.semente,
            quantidade: r.quantidade,
            prioridade: r.prioridade,
        };
        let (n, s) = (self.nucleo.clone(), self.nucleo.comp.som.clone());
        // assina antes de criar: nenhuma mudança se perde
        let mut mudancas = s.assinar();
        let criada = tokio::task::spawn_blocking(move || n.criar_som(q, "grpc")).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(tarefa_som(&criada)));
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let atual = tokio::select! {
                    _ = tx.closed() => break, // quem pediu saiu: a tarefa continua
                    m = mudancas.recv() => match m {
                        Ok(t) if t.id == criada.id => t,
                        Ok(_) => continue,
                        // perdeu mudanças: o retrato de agora serve
                        Err(RecvError::Lagged(_)) => match s.tarefa(&criada.id) {
                            Some(t) => t,
                            None => break,
                        },
                        Err(_) => break,
                    },
                };
                if tx.send(Ok(tarefa_som(&atual))).is_err() || atual.estado.terminou() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn tarefas_som(&self, req: Request<ex::PedidoTarefasSom>) -> Result<Response<ex::ListaTarefasSom>, Status> {
        let id = req.into_inner().id;
        let tarefas = self.nucleo.comp.som.tarefas().iter().filter(|t| id.is_empty() || t.id == id).map(tarefa_som).collect();
        Ok(Response::new(ex::ListaTarefasSom { tarefas }))
    }

    async fn cancelar_som(&self, req: Request<ex::PedidoTarefasSom>) -> Result<Response<ex::Vazio>, Status> {
        if self.nucleo.comp.som.cancelar(&req.into_inner().id) { Ok(Response::new(ex::Vazio {})) } else { Err(Status::not_found("esta tarefa não existe ou já terminou")) }
    }

    type ArquivoSomStream = Fluxo<ex::PedacoArquivo>;

    async fn arquivo_som(&self, req: Request<ex::PedidoArquivoSom>) -> Result<Response<Self::ArquivoSomStream>, Status> {
        let r = req.into_inner();
        let caminho = self.nucleo.comp.som.arquivo(&r.id, &r.nome).ok_or_else(|| Status::not_found("este som não existe na tarefa"))?;
        let bytes = tokio::fs::read(&caminho).await.map_err(|e| Status::aborted(format!("não deu para ler o som: {e}")))?;
        let total = bytes.len() as u64;
        let pedacos: Vec<_> = bytes.chunks(1 << 20).map(|p| Ok(ex::PedacoArquivo { dados: p.to_vec(), total })).collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pedacos))))
    }

    // ─── v9: vídeo para animação ───────────────────────────────────────────────

    async fn modelos_movimento(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaModelosMovimento>, Status> {
        let n = self.nucleo.clone();
        aprender(move || {
            let modelos = crate::movimento::modelos::MODELOS
                .iter()
                .map(|m| ex::ModeloMovimento {
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: format!("{} {}", m.descricao, m.limites).trim().into(),
                    pronto: n.comp.movimento.modelo_baixado(m),
                    maos: !m.livre(),
                    varias_pessoas: false,
                    segundos_max: crate::movimento::SEGUNDOS_MAX,
                    licenca: m.resumo_licenca.into(),
                    uso: Some(m.uso.no_contrato(crate::movimento::Movimento::cabe(m))),
                })
                .collect();
            Ok(ex::ListaModelosMovimento { modelos })
        })
        .await
    }

    type ExtrairMovimentoStream = Fluxo<ex::TarefaMovimento>;

    async fn extrair_movimento(&self, req: Request<ex::PedidoMovimento>) -> Result<Response<Self::ExtrairMovimentoStream>, Status> {
        let r = req.into_inner();
        let q = crate::movimento::PedidoMovimento {
            modelo: r.modelo,
            video: r.video_caminho,
            inicio_s: r.inicio_s,
            duracao_s: r.duracao_s,
            fps: r.fps,
            pessoa: r.pessoa.map(|p| crate::movimento::Ponto { x: p.x, y: p.y }),
            no_lugar: r.no_lugar,
            pes_no_chao: r.pes_no_chao,
            suavizar: r.suavizar,
            repetir: r.repetir,
            nome: r.nome,
            prioridade: r.prioridade,
        };
        let video = (!r.video.is_empty()).then_some(r.video);
        let (n, s) = (self.nucleo.clone(), self.nucleo.comp.movimento.clone());
        // assina antes de criar: nenhuma mudança se perde
        let mut mudancas = s.assinar();
        let criada = tokio::task::spawn_blocking(move || n.criar_movimento(q, video, "grpc")).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(tarefa_movimento(&criada)));
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let atual = tokio::select! {
                    _ = tx.closed() => break, // quem pediu saiu: a tarefa continua
                    m = mudancas.recv() => match m {
                        Ok(t) if t.id == criada.id => t,
                        Ok(_) => continue,
                        // perdeu mudanças: o retrato de agora serve
                        Err(RecvError::Lagged(_)) => match s.tarefa(&criada.id) {
                            Some(t) => t,
                            None => break,
                        },
                        Err(_) => break,
                    },
                };
                if tx.send(Ok(tarefa_movimento(&atual))).is_err() || atual.estado.terminou() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn tarefas_movimento(&self, req: Request<ex::PedidoTarefasMovimento>) -> Result<Response<ex::ListaTarefasMovimento>, Status> {
        let id = req.into_inner().id;
        let tarefas = self.nucleo.comp.movimento.tarefas().iter().filter(|t| id.is_empty() || t.id == id).map(tarefa_movimento).collect();
        Ok(Response::new(ex::ListaTarefasMovimento { tarefas }))
    }

    async fn cancelar_movimento(&self, req: Request<ex::PedidoTarefasMovimento>) -> Result<Response<ex::Vazio>, Status> {
        if self.nucleo.comp.movimento.cancelar(&req.into_inner().id) { Ok(Response::new(ex::Vazio {})) } else { Err(Status::not_found("esta tarefa não existe ou já terminou")) }
    }

    type ArquivoMovimentoStream = Fluxo<ex::PedacoArquivo>;

    async fn arquivo_movimento(&self, req: Request<ex::PedidoArquivoMovimento>) -> Result<Response<Self::ArquivoMovimentoStream>, Status> {
        let r = req.into_inner();
        let caminho = self.nucleo.comp.movimento.arquivo(&r.id, &r.nome).ok_or_else(|| Status::not_found("este arquivo não existe na tarefa"))?;
        let bytes = tokio::fs::read(&caminho).await.map_err(|e| Status::aborted(format!("não deu para ler a animação: {e}")))?;
        let total = bytes.len() as u64;
        let pedacos: Vec<_> = bytes.chunks(1 << 20).map(|p| Ok(ex::PedacoArquivo { dados: p.to_vec(), total })).collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pedacos))))
    }

    async fn modelos_video(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaModelosVideo>, Status> {
        let n = self.nucleo.clone();
        aprender(move || {
            let modelos = crate::video::modelos::MODELOS
                .iter()
                .map(|m| ex::ModeloVideo {
                    id: m.id.into(),
                    nome: m.nome.into(),
                    descricao: format!("{} {}", m.descricao, m.dica),
                    pronto: n.comp.video.modelo_baixado(m),
                    modos: m.modos.iter().map(|x| x.nome().into()).collect(),
                    negativo: m.negativo,
                    passos: m.passos,
                    guia: m.guia,
                    largura: m.largura,
                    altura: m.altura,
                    multiplo: m.multiplo,
                    quadros: m.quadros,
                    quadros_max: m.quadros_max,
                    fps: m.fps,
                    // o LTX-2.3 sabe fazer, mas aqui ele roda sem a parte do som
                    som: false,
                    licenca: m.resumo_licenca.into(),
                    uso: Some(m.uso.no_contrato(crate::video::Video::cabe(m))),
                })
                .collect();
            Ok(ex::ListaModelosVideo { modelos })
        })
        .await
    }

    type GerarVideoStream = Fluxo<ex::TarefaVideo>;

    async fn gerar_video(&self, req: Request<ex::PedidoVideo>) -> Result<Response<Self::GerarVideoStream>, Status> {
        let r = req.into_inner();
        let modo = crate::video::Modo::ler(&r.modo).ok_or_else(|| Status::invalid_argument(format!("modo desconhecido: \"{}\" (use texto, imagem, editar, trocar_pessoa, continuar ou aumentar_quadros)", r.modo)))?;
        let q = crate::video::PedidoVideo {
            modelo: r.modelo,
            modo,
            positivo: r.positivo,
            negativo: r.negativo,
            video_caminho: r.video_caminho,
            inicio_s: r.inicio_s,
            duracao_s: r.duracao_s,
            largura: r.largura,
            altura: r.altura,
            fps: r.fps,
            passos: r.passos,
            guia: r.guia,
            forca: r.forca,
            mais_s: r.mais_s,
            semente: r.semente,
            pessoa: r.pessoa.map(|p| crate::video::Ponto { x: p.x, y: p.y }),
            manter_som: r.manter_som,
            autorizado: r.autorizado,
            prioridade: r.prioridade,
        };
        let (n, s, imagens, video) = (self.nucleo.clone(), self.nucleo.comp.video.clone(), r.imagens, r.video);
        // assina antes de criar: nenhuma mudança se perde
        let mut mudancas = s.assinar();
        let criada = tokio::task::spawn_blocking(move || n.criar_video(q, &imagens, &video, "grpc")).await.map_err(|e| Status::internal(e.to_string()))?.map_err(|f| f.status())?;
        let (tx, rx) = mpsc::unbounded_channel();
        let _ = tx.send(Ok(tarefa_video(&criada)));
        tokio::spawn(async move {
            use tokio::sync::broadcast::error::RecvError;
            loop {
                let atual = tokio::select! {
                    _ = tx.closed() => break, // quem pediu saiu: a tarefa continua
                    m = mudancas.recv() => match m {
                        Ok(t) if t.id == criada.id => t,
                        Ok(_) => continue,
                        // perdeu mudanças: o retrato de agora serve
                        Err(RecvError::Lagged(_)) => match s.tarefa(&criada.id) {
                            Some(t) => t,
                            None => break,
                        },
                        Err(_) => break,
                    },
                };
                if tx.send(Ok(tarefa_video(&atual))).is_err() || atual.estado.terminou() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn tarefas_video(&self, req: Request<ex::PedidoTarefasVideo>) -> Result<Response<ex::ListaTarefasVideo>, Status> {
        let id = req.into_inner().id;
        let tarefas = self.nucleo.comp.video.tarefas().iter().filter(|t| id.is_empty() || t.id == id).map(tarefa_video).collect();
        Ok(Response::new(ex::ListaTarefasVideo { tarefas }))
    }

    async fn cancelar_video(&self, req: Request<ex::PedidoTarefasVideo>) -> Result<Response<ex::Vazio>, Status> {
        if self.nucleo.comp.video.cancelar(&req.into_inner().id) { Ok(Response::new(ex::Vazio {})) } else { Err(Status::not_found("esta tarefa não existe ou já terminou")) }
    }

    type ArquivoVideoStream = Fluxo<ex::PedacoArquivo>;

    async fn arquivo_video(&self, req: Request<ex::PedidoArquivoVideo>) -> Result<Response<Self::ArquivoVideoStream>, Status> {
        let r = req.into_inner();
        let caminho = self.nucleo.comp.video.arquivo(&r.id, &r.nome).ok_or_else(|| Status::not_found("este arquivo não existe na tarefa"))?;
        let bytes = tokio::fs::read(&caminho).await.map_err(|e| Status::aborted(format!("não deu para ler o vídeo: {e}")))?;
        let total = bytes.len() as u64;
        let pedacos: Vec<_> = bytes.chunks(1 << 20).map(|p| Ok(ex::PedacoArquivo { dados: p.to_vec(), total })).collect();
        Ok(Response::new(Box::pin(tokio_stream::iter(pedacos))))
    }

    async fn fala(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::EstadoFala>, Status> {
        Ok(Response::new(self.nucleo.comp.fala.estado()))
    }

    async fn transcrever(&self, req: Request<ex::PedidoTranscrever>) -> Result<Response<ex::Transcricao>, Status> {
        /// Quem pediu desistiu (o tonic descarta este futuro): a transcrição para no meio.
        struct Desistiu(Arc<AtomicBool>);
        impl Drop for Desistiu {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }
        let (f, mut p) = (self.nucleo.comp.fala.clone(), req.into_inner());
        if p.modelo.is_empty() {
            // nenhum baixado: segue com o principal, e o erro diz qual falta
            let padrao = self.nucleo.config().padroes.transcricao;
            p.modelo = f.em_uso(&padrao).map(String::from).unwrap_or(padrao.modelo);
        }
        let cancelada = Arc::new(AtomicBool::new(false));
        let _guarda = Desistiu(cancelada.clone());
        let r = tokio::task::spawn_blocking(move || f.transcrever(&p, &cancelada)).await.map_err(|e| Status::internal(e.to_string()))?;
        r.map(Response::new).map_err(|f| f.status())
    }

    async fn baixar_fala(&self, req: Request<ex::PedidoFala>) -> Result<Response<ex::EstadoFala>, Status> {
        let (n, r) = (self.nucleo.clone(), req.into_inner());
        fora_do_grpc(move || {
            let id = if r.modelo.is_empty() { crate::fala::MODELOS[0].nome } else { r.modelo.as_str() };
            // o contrato antigo não tem fila nem aceite: os modelos de fala são MIT, ou a pessoa os adicionou
            n.baixar_modelo_de("transcricao", id, "", "grpc")?;
            Ok(n.comp.fala.estado())
        })
        .await
    }

    async fn descarregar_fala(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::EstadoFala>, Status> {
        let f = self.nucleo.comp.fala.clone();
        aprender(move || {
            f.descarregar();
            Ok(f.estado())
        })
        .await
    }

    async fn padroes(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::ListaPadroes>, Status> {
        let n = self.nucleo.clone();
        aprender(move || Ok(ex::ListaPadroes { padroes: n.padroes() })).await
    }

    async fn voz(&self, _req: Request<ex::Vazio>) -> Result<Response<ex::EstadoVoz>, Status> {
        let n = self.nucleo.clone();
        aprender(move || Ok(n.comp.voz.estado(&n.config().padroes.voz))).await
    }

    type FalarStream = Fluxo<ex::PedacoVoz>;

    async fn falar(&self, req: Request<ex::PedidoFalar>) -> Result<Response<Self::FalarStream>, Status> {
        let (n, q) = (self.nucleo.clone(), req.into_inner());
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::task::spawn_blocking(move || {
            let padrao = n.config().padroes.voz;
            // quem pediu fechou o fluxo: a geração para (e, no provedor, a conexão cai)
            let r = n.comp.voz.falar(&q, &padrao, "grpc", &|| tx.is_closed(), &mut |p| {
                let _ = tx.send(Ok(p));
            });
            if let Err(f) = r {
                let _ = tx.send(Err(f.status()));
            }
        });
        Ok(Response::new(Box::pin(UnboundedReceiverStream::new(rx))))
    }

    async fn chamadas_online(&self, req: Request<ex::PedidoChamadasOnline>) -> Result<Response<ex::ListaChamadasOnline>, Status> {
        let r = req.into_inner();
        let max = if r.max == 0 { 100 } else { r.max as usize };
        let todas = self.nucleo.comp.online.chamadas.listar(usize::MAX);
        let chamadas = todas
            .into_iter()
            .filter(|c| (r.id.is_empty() || c.id == r.id) && (r.pedido_id.is_empty() || c.pedido_id == r.pedido_id))
            .take(max)
            .map(chamada_ex)
            .collect();
        Ok(Response::new(ex::ListaChamadasOnline { chamadas }))
    }
}

// ─── 3D ──────────────────────────────────────────────────────────────────────────────────────────

fn pedido_3d(r: &ex::Pedido3d) -> Result<crate::tresd::Pedido3d, Status> {
    use crate::tresd::Tipo;
    Ok(crate::tresd::Pedido3d {
        tipo: match r.tipo() {
            ex::Tipo3d::Texto => Tipo::Texto,
            ex::Tipo3d::Imagem => Tipo::Imagem,
            ex::Tipo3d::Textura => Tipo::Textura,
            ex::Tipo3d::Otimizar => return Err(Status::invalid_argument("para otimizar, use Otimizar3d")),
            ex::Tipo3d::Cabelo => return Err(Status::invalid_argument("o cabelo em tiras se pede na tela Modelos 3D")),
            ex::Tipo3d::Desconhecido => return Err(Status::invalid_argument("diga o tipo: texto, imagem ou textura")),
        },
        provedor: r.provedor.clone(),
        modelo: r.modelo.clone(),
        prompt: r.prompt.clone(),
        textura: r.textura,
        pbr: r.pbr,
        alta: r.alta,
        faces: r.faces,
        semente: r.semente,
        prioridade: r.prioridade,
        ..Default::default()
    })
}

fn uso_3d(nome: &str) -> Result<crate::tresd::Uso, Status> {
    use crate::tresd::Uso;
    match nome {
        "perto" => Ok(Uso::Perto),
        "" | "normal" => Ok(Uso::Normal),
        "longe" => Ok(Uso::Longe),
        _ => Err(Status::invalid_argument(format!("uso desconhecido: \"{nome}\" (use perto, normal ou longe)"))),
    }
}

/// As fotos do pedido. Com `vistas`, a frente é a marcada "frente" (ou a única sem lado) e `imagem` é ignorada.
fn arquivos_3d(r: &ex::Pedido3d) -> Result<crate::tresd::Arquivos, Status> {
    let parte = |b: &Vec<u8>| (!b.is_empty()).then(|| b.clone());
    let mut a = crate::tresd::Arquivos { malha: parte(&r.malha), ..Default::default() };
    if r.vistas.is_empty() {
        a.imagem = parte(&r.imagem);
        return Ok(a);
    }
    for v in &r.vistas {
        let lado = v.lado.trim().to_lowercase();
        if v.imagem.is_empty() {
            return Err(Status::invalid_argument("uma das fotos veio vazia"));
        }
        let repetida = if lado.is_empty() || lado == "frente" { a.imagem.replace(v.imagem.clone()).is_some() } else { a.vistas.insert(lado.clone(), v.imagem.clone()).is_some() };
        if repetida {
            let qual = if lado.is_empty() || lado == "frente" { "da frente (ou sem lado)" } else { lado.as_str() };
            return Err(Status::invalid_argument(format!("há duas fotos {qual}: diga o lado de cada uma (frente, costas, esquerda ou direita)")));
        }
    }
    if a.imagem.is_none() {
        return Err(Status::invalid_argument("falta a foto da frente entre as vistas"));
    }
    Ok(a)
}

/// A tarefa criada e cada mudança dela, até o fim. `mudancas` foi assinado antes de criar.
fn acompanhar_3d(n: Arc<Nucleo>, mut mudancas: tokio::sync::broadcast::Receiver<crate::tresd::Tarefa3d>, criada: crate::tresd::Tarefa3d) -> Fluxo<ex::Tarefa3d> {
    let (tx, rx) = mpsc::unbounded_channel();
    let _ = tx.send(Ok(tarefa_3d(&criada)));
    tokio::spawn(async move {
        loop {
            let atual = tokio::select! {
                _ = tx.closed() => break, // quem pediu saiu: a tarefa (que pode ser paga) continua
                m = mudancas.recv() => match m {
                    Ok(t) if t.id == criada.id => t,
                    Ok(_) => continue,
                    // perdeu mudanças: o retrato de agora serve
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => match n.comp.tresd.tarefa(&criada.id) {
                        Some(t) => t,
                        None => break,
                    },
                    Err(_) => break,
                },
            };
            let fim = atual.estado.terminou();
            if tx.send(Ok(tarefa_3d(&atual))).is_err() || fim {
                break;
            }
        }
    });
    Box::pin(UnboundedReceiverStream::new(rx))
}

fn tarefa_imagem(t: &crate::imagens::TarefaImagem) -> ex::TarefaImagem {
    let q = &t.pedido;
    ex::TarefaImagem {
        id: t.id.clone(),
        modelo: q.modelo.clone(),
        modo: q.modo.nome().into(),
        positivo: q.positivo.clone(),
        negativo: q.negativo.clone(),
        largura: q.largura,
        altura: q.altura,
        passos: q.passos,
        guia: q.guia,
        forca: q.forca,
        semente: q.semente.unwrap_or_default(),
        quantidade: q.quantidade,
        origem: t.origem.clone(),
        estado: t.estado.nome().into(),
        progresso: t.progresso,
        etapa: t.etapa.clone(),
        erro: t.erro.clone(),
        motivo: t.motivo.clone(),
        criada_unix_ms: t.criada_ms as i64,
        fim_unix_ms: t.fim_ms as i64,
        imagens: t.imagens.clone(),
    }
}

fn tarefa_som(t: &crate::som::TarefaSom) -> ex::TarefaSom {
    ex::TarefaSom {
        id: t.id.clone(),
        modelo: t.pedido.modelo.clone(),
        tipo: t.pedido.tipo.nome().into(),
        prompt: t.pedido.prompt.clone(),
        segundos: t.pedido.segundos,
        semente: t.pedido.semente.unwrap_or_default(),
        origem: t.origem.clone(),
        estado: t.estado.nome().into(),
        progresso: t.progresso,
        etapa: t.etapa.clone(),
        erro: t.erro.clone(),
        motivo: t.motivo.clone(),
        criada_unix_ms: t.criada_ms as i64,
        fim_unix_ms: t.fim_ms as i64,
        arquivos: t.arquivos.clone(),
        taxa_hz: t.taxa_hz,
        canais: t.canais,
    }
}

fn tarefa_video(t: &crate::video::TarefaVideo) -> ex::TarefaVideo {
    ex::TarefaVideo {
        id: t.id.clone(),
        modelo: t.pedido.modelo.clone(),
        modo: t.pedido.modo.nome().into(),
        positivo: t.pedido.positivo.clone(),
        negativo: t.pedido.negativo.clone(),
        largura: t.pedido.largura,
        altura: t.pedido.altura,
        fps: t.pedido.fps,
        // a do resultado: ao continuar, é maior que a do trecho pedido
        duracao_s: t.quadros as f32 / t.pedido.fps.max(1) as f32,
        semente: t.pedido.semente.unwrap_or_default(),
        origem: t.origem.clone(),
        estado: t.estado.nome().into(),
        progresso: t.progresso,
        etapa: t.etapa.clone(),
        erro: t.erro.clone(),
        motivo: t.motivo.clone(),
        criada_unix_ms: t.criada_ms as i64,
        fim_unix_ms: t.fim_ms as i64,
        arquivos: t.arquivos.clone(),
    }
}

fn tarefa_movimento(t: &crate::movimento::TarefaMovimento) -> ex::TarefaMovimento {
    ex::TarefaMovimento {
        id: t.id.clone(),
        modelo: t.pedido.modelo.clone(),
        nome: t.pedido.nome.clone(),
        fps: t.pedido.fps,
        quadros: t.quadros,
        origem: t.origem.clone(),
        estado: t.estado.nome().into(),
        progresso: t.progresso,
        etapa: t.etapa.clone(),
        erro: t.erro.clone(),
        motivo: t.motivo.clone(),
        criada_unix_ms: t.criada_ms as i64,
        fim_unix_ms: t.fim_ms as i64,
        confianca: t.confianca,
        arquivos: t.arquivos.clone(),
    }
}

fn custo_3d(c: &crate::tresd::Custo) -> ex::Custo3d {
    ex::Custo3d { creditos: c.creditos, usd: c.usd, origem: c.origem.clone() }
}

fn tarefa_3d(t: &crate::tresd::Tarefa3d) -> ex::Tarefa3d {
    use crate::tresd::Tipo;
    let resumo = t.resumo.clone().unwrap_or_default();
    ex::Tarefa3d {
        id: t.id.clone(),
        tipo: match t.pedido.tipo {
            Tipo::Texto => ex::Tipo3d::Texto,
            Tipo::Imagem => ex::Tipo3d::Imagem,
            // quem não conhece `aperfeicoada` vê uma texturização: também parte de malha e imagem
            Tipo::Textura | Tipo::Refino => ex::Tipo3d::Textura,
            Tipo::Otimizar => ex::Tipo3d::Otimizar,
            Tipo::Cabelo => ex::Tipo3d::Cabelo,
        } as i32,
        provedor: t.pedido.provedor.clone(),
        modelo: t.pedido.modelo.clone(),
        prompt: t.pedido.prompt.clone(),
        origem: t.origem.clone(),
        estado: t.estado.nome().into(),
        progresso: t.progresso,
        etapa: t.etapa.clone(),
        erro: t.erro.clone(),
        motivo: t.motivo.clone(),
        criada_unix_ms: t.criada_ms as i64,
        fim_unix_ms: t.fim_ms as i64,
        estimativa: t.estimativa.as_ref().map(custo_3d),
        custo: t.custo.as_ref().map(custo_3d),
        arquivos: t.arquivos.clone(),
        bytes: t.bytes,
        triangulos: resumo.triangulos,
        vertices: resumo.vertices,
        pode_aperfeicoar: t.pode_aperfeicoar(),
        aperfeicoada: t.pedido.tipo == Tipo::Refino,
        pode_otimizar: t.pode_otimizar(),
        otimizacao: t.otimizacao.as_ref().map(|o| ex::Otimizacao3d {
            uso: t.pedido.uso.nome().into(),
            semelhanca: t.pedido.semelhanca.unwrap_or(crate::tresd::SEMELHANCA),
            alcancou: o.alcancou,
            imagem: o.imagem,
            contorno: o.contorno,
            desvio: o.desvio,
            antes_triangulos: o.antes_triangulos,
            antes_bytes: o.antes_bytes,
            antes_textura: o.antes_textura,
            textura: o.textura,
        }),
    }
}

/// Uma chamada online no contrato: tudo menos o conteúdo (os cabeçalhos já foram gravados mascarados).
fn chamada_ex(c: crate::online::chamadas::Chamada) -> ex::ChamadaOnline {
    let limites = |v: Vec<(String, String)>| v.into_iter().map(|(nome, valor)| ex::Limite { nome, valor }).collect();
    ex::ChamadaOnline {
        id: c.id,
        pedido_id: c.pedido_id,
        sessao_id: c.sessao,
        origem: c.origem,
        tipo: c.tipo,
        provedor: c.provedor,
        inicio_unix_ms: c.inicio_unix_ms as i64,
        url: c.url,
        resultado: c.resultado,
        motivo: c.motivo,
        erro: c.erro,
        medidas: Some(c.medidas.para_ex()),
        tentativas: c
            .tentativas
            .into_iter()
            .map(|t| ex::TentativaOnline {
                numero: t.numero,
                inicio_ms: t.inicio_ms,
                dns_ms: t.dns_ms,
                tcp_ms: t.tcp_ms,
                tls_ms: t.tls_ms,
                conexao_reaproveitada: t.conexao_reaproveitada,
                enviado_ms: t.enviado_ms,
                resposta_ms: t.resposta_ms,
                fim_ms: t.fim_ms,
                status_http: t.status.map(u32::from),
                cabecalhos: limites(t.cabecalhos),
                motivo: t.motivo,
                mensagem: t.mensagem,
                espera_ms: t.espera_ms,
            })
            .collect(),
        linha_do_tempo: c.linha_do_tempo.into_iter().map(|m| ex::MarcoTempo { nome: m.nome, ms: m.ms }).collect(),
        cabecalhos_pedido: limites(c.cabecalhos_pedido),
    }
}

/// Como `aprender`, para o que já devolve a falha com o motivo do contrato.
async fn fora_do_grpc<T: Send + 'static>(f: impl FnOnce() -> Result<T, Falha> + Send + 'static) -> Result<Response<T>, Status> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Status::internal(e.to_string()))?.map(Response::new).map_err(|f| f.status())
}

/// As consultas do aprendizado leem e gravam arquivos: rodam fora das threads do gRPC.
async fn aprender<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<Response<T>, Status> {
    match tokio::task::spawn_blocking(f).await {
        Ok(Ok(v)) => Ok(Response::new(v)),
        Ok(Err(m)) => Err(Status::invalid_argument(m)),
        Err(e) => Err(Status::internal(e.to_string())),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn vista(lado: &str, b: u8) -> ex::Vista3d {
        ex::Vista3d { imagem: vec![b], lado: lado.into() }
    }

    #[test]
    fn as_fotos_do_3d_pelo_lado() {
        let p = |vistas: Vec<ex::Vista3d>| arquivos_3d(&ex::Pedido3d { imagem: vec![9], vistas, ..Default::default() });
        assert_eq!(p(vec![]).unwrap().imagem, Some(vec![9]));
        let a = p(vec![vista("costas", 2), vista("Frente", 1), vista("direita", 3)]).unwrap();
        assert_eq!(a.imagem, Some(vec![1]), "com vistas, `imagem` é ignorada");
        assert_eq!(a.vistas.keys().collect::<Vec<_>>(), ["costas", "direita"]);
        assert_eq!(p(vec![vista("", 1)]).unwrap().imagem, Some(vec![1]));
        for ruim in [vec![vista("costas", 2)], vec![vista("frente", 1), vista("", 2)], vec![vista("frente", 1), vista("costas", 2), vista("costas", 3)]] {
            assert_eq!(p(ruim).unwrap_err().code(), tonic::Code::InvalidArgument);
        }
    }
}
