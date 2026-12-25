// Cliente da API local do motor (nucleo/src/painel.rs). Mesma origem: o app serve as telas e a API.
import { config } from '@/config'
import type {
  AjusteModelo,
  Testes,
  Adicionado,
  AjustesCadastro,
  Baixavel,
  Carregado,
  ConfigModelo,
  LeituraCadastro,
  PedidoCadastro,
  RepositorioHf,
  EstadoSom,
  EstadoMovimento,
  EstadoVideo,
  InformacoesVideo,
  PedidoMovimento,
  PedidoVideo,
  ResultadoBlender,
  TarefaMovimento,
  TarefaVideo,
  ListaBaixaveis,
  PedidoSom,
  TarefaSom,
  Achado,
  AjustesTarefa,
  AndamentoComparacao,
  CatalogoComparacao,
  Config,
  ChamadaOnline,
  Conexao,
  Conjunto,
  ImportacaoVoz,
  ReservaMemoria,
  Custo3d,
  ConteudoChamada,
  DetalheCelula,
  DetalheTarefa,
  Escolha,
  Estado,
  EstadoFala,
  EstadoOnline,
  EstadoRetencao,
  EstadoImagens,
  EstadoTresd,
  EstadoVoz,
  Ferramenta,
  Funcao,
  InfoPlaca,
  ListaFerramentasInternas,
  MatrizAprendizado,
  Medida,
  Modelo,
  ModeloListadoOnline,
  PadraoFuncao,
  Parametros,
  PedidoComparacao,
  Pedido3d,
  PedidoImagem,
  PedidoEscolher,
  PontoRestauracao,
  PerfilVoz,
  RascunhoVoz,
  Recomendado,
  Residencia,
  RetencaoOnline,
  ResultadoComparacao,
  ResultadoDecisao,
  ResultadoFerramenta,
  ResultadoTeste,
  ResumoTarefa,
  RodadaComparacao,
  Sessao,
  SugestaoAprendizado,
  Tarefa3d,
  TarefaImagem,
  Uso3d,
  DetalheTiras,
  Vista3d,
  TipoAjuste,
  SituacaoVscode,
  TokenHf,
  VozListada,
  VozLocal,
  VozSalva,
} from './tipos'

export class ErroApi extends Error {
  /** legível por programa: `consentimento_online` (412: abrir o diálogo), `chave_invalida`, `sem_chave`… */
  motivo: string
  constructor(mensagem: string, motivo = '') {
    super(mensagem)
    this.motivo = motivo
  }
}

/** A falha é a falta do consentimento online? (a tela abre o diálogo) */
export function semConsentimento(falha: unknown): boolean {
  return falha instanceof ErroApi && falha.motivo === 'consentimento_online'
}

/** Mensagem legível de qualquer falha (a API responde `{ erro }`; rede cai em `TypeError`). */
export function mensagemDeErro(falha: unknown): string {
  if (falha === null || falha === undefined) return ''
  if (falha instanceof ErroApi) return falha.message
  return 'O motor não respondeu. Ele está em execução?'
}

/** `corpo`: um objeto (vai como JSON) ou um arquivo (vai como está). */
async function pedir(metodo: string, caminho: string, corpo?: object, signal?: AbortSignal): Promise<Response> {
  const arquivo = corpo instanceof Blob
  const r = await fetch(`${config.apiUrl}/api${caminho}`, {
    method: metodo,
    signal,
    headers: corpo === undefined ? undefined : { 'Content-Type': arquivo ? 'application/octet-stream' : 'application/json' },
    body: corpo === undefined ? undefined : arquivo ? corpo : JSON.stringify(corpo),
  })
  if (!r.ok) {
    const d = (await r.json().catch(() => null)) as { erro?: string; motivo?: string } | null
    throw new ErroApi(d?.erro ?? `O motor respondeu ${r.status}.`, d?.motivo ?? '')
  }
  return r
}

async function chamar<T>(metodo: string, caminho: string, corpo?: object): Promise<T> {
  const r = await pedir(metodo, caminho, corpo)
  if (r.status === 204) return undefined as T
  return (await r.json()) as T
}

const qualTarefa = (modelo: string, tarefa: string) => `modelo=${encodeURIComponent(modelo)}&tarefa=${encodeURIComponent(tarefa)}`

export const api = {
  estado: () => chamar<Estado>('GET', '/estado'),
  modelos: () => chamar<Modelo[]>('GET', '/modelos'),
  carregar: (nome: string, residencia?: Residencia, dispositivo?: string) =>
    chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/carregar`, { residencia, dispositivo }),
  descarregar: (nome: string) => chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/descarregar`),
  baixar: (nome: string) => chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/baixar`),
  cancelarDownload: (nome: string) => chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/cancelar-download`),
  esquecerDownload: (nome: string) => chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/esquecer-download`),
  testarModelo: (nome: string) => chamar<void>('POST', `/modelos/${encodeURIComponent(nome)}/testar`),
  removerModelo: (nome: string) => chamar<void>('DELETE', `/modelos/${encodeURIComponent(nome)}`),
  exportarDepuracao: (formato: 'json' | 'md', conteudo: string) => chamar<{ caminho: string; bytes: number }>('POST', '/depuracao/exportar', { formato, conteudo }),
  abrirExportacoes: () => chamar<{ pasta: string }>('POST', '/depuracao/abrir-pasta'),
  recomendados: () => chamar<{ recomendados: Recomendado[] }>('GET', '/recomendados'),
  buscarHf: (q: string, soCompativeis: boolean) =>
    chamar<{ resultados: Achado[] }>('GET', `/huggingface/buscar?q=${encodeURIComponent(q)}&so=${soCompativeis}`),
  baixarHf: (repositorio: string) => chamar<{ ok: boolean; modelo: Achado }>('POST', '/huggingface/baixar', { repositorio }),
  tokenHf: () => chamar<TokenHf>('GET', '/huggingface/token'),
  gravarTokenHf: (token: string) => chamar<TokenHf>('PUT', '/huggingface/token', { token }),
  apagarTokenHf: () => chamar<TokenHf>('DELETE', '/huggingface/token'),
  config: () => chamar<Config>('GET', '/config'),
  gravarConfig: (c: Config) => chamar<void>('PUT', '/config', c),
  /** As ferramentas internas (calculadora, calendário, busca na web): o modo e quais estão ligadas. */
  ferramentasInternas: () => chamar<ListaFerramentasInternas>('GET', '/ferramentas'),
  sessoes: () => chamar<Sessao[]>('GET', '/sessoes'),
  /** `ferramentasInternas`: o padrão da sessão (sem o campo = o da configuração). */
  abrirSessao: (modelo: string, system: string, parametros: Parametros, ferramentas: Ferramenta[], ferramentasInternas?: string[] | null) =>
    chamar<{ sessao_id: string }>('POST', '/sessoes', { modelo, system, parametros, ferramentas, ferramentas_internas: ferramentasInternas }),
  fecharSessao: (id: string) => chamar<void>('DELETE', `/sessoes/${encodeURIComponent(id)}`),
  conexoes: () => chamar<Conexao[]>('GET', '/conexoes'),
  enviar: (p: {
    sessao_id: string
    texto: string
    imagens: string[]
    resultados?: ResultadoFerramenta[]
    parametros: Parametros
    comparar_precisao: string
    camadas_no_decode: boolean
    /** as internas deste pedido (vence a sessão; [] = nenhuma; sem o campo = o padrão da sessão/config) */
    ferramentas_internas?: string[] | null
  }) =>
    chamar<{ pedido_id: string }>('POST', '/pedidos', p),
  cancelar: (id: string) => chamar<void>('POST', `/pedidos/${encodeURIComponent(id)}/cancelar`),
  historico: (desde: number) => chamar<{ itens: Record<string, unknown>[]; total: number }>('GET', `/historico?desde=${desde}`),
  placa: () => chamar<InfoPlaca>('GET', '/placa'),
  instalarPlaca: () => chamar<void>('POST', '/placa/instalar'),
  vscode: () => chamar<SituacaoVscode>('GET', '/vscode'),
  instalarVscode: () => chamar<SituacaoVscode>('POST', '/vscode'),
  testarGrpc: () => chamar<{ tcp?: ResultadoTeste; pipe?: ResultadoTeste }>('POST', '/testar-grpc'),
  // ─── nível 2: Escolher e o aprendizado por (modelo, tarefa) ───
  /** Escolhe uma das opções sem gerar texto. A 1ª vez pode levar alguns segundos (carrega o modelo). */
  escolher: (p: PedidoEscolher) => chamar<Escolha>('POST', '/escolher', p),
  /** O retorno de uma decisão: a recompensa (o final traz o total) ou "não executada" (fecha sem aprender). */
  resultadoDecisao: (r: ResultadoDecisao) => chamar<{ ok: boolean }>('POST', '/aprendizado/resultado', r),
  aprendizadoTarefas: () => chamar<{ tarefas: ResumoTarefa[] }>('GET', '/aprendizado/tarefas'),
  /** `max`: quantas decisões (0 = 200; o motor guarda até 500 fechadas). */
  aprendizadoTarefa: (modelo: string, tarefa: string, max = 0) => chamar<DetalheTarefa>('GET', `/aprendizado/tarefa?${qualTarefa(modelo, tarefa)}&max=${max}`),
  /** Situação × opção com o valor aprendido. */
  aprendizadoMatriz: (modelo: string, tarefa: string) => chamar<MatrizAprendizado>('GET', `/aprendizado/matriz?${qualTarefa(modelo, tarefa)}`),
  /** De onde veio o valor de uma célula e como mudou no tempo. */
  aprendizadoCelula: (modelo: string, tarefa: string, linha: string, opcao: string) =>
    chamar<DetalheCelula>('GET', `/aprendizado/celula?${qualTarefa(modelo, tarefa)}&linha=${encodeURIComponent(linha)}&opcao=${encodeURIComponent(opcao)}`),
  aprendizadoAjustes: (modelo: string, tarefa: string) => chamar<AjustesTarefa>('GET', `/aprendizado/ajustes?${qualTarefa(modelo, tarefa)}`),
  /** Sem `tipo`, tira o ajuste da opção; com `opcao` vazia, `valor` é o limite da exploração (sem valor = sem limite). */
  ajustarAprendizado: (p: { modelo: string; tarefa: string; opcao: string; tipo: TipoAjuste | null; valor?: number }) => chamar<AjustesTarefa>('PUT', '/aprendizado/ajustes', p),
  aprendizadoSugestoes: (modelo: string, tarefa: string) => chamar<SugestaoAprendizado[]>('GET', `/aprendizado/sugestoes?${qualTarefa(modelo, tarefa)}`),
  decidirSugestao: (p: { modelo: string; tarefa: string; id: string; aceitar: boolean }) => chamar<AjustesTarefa>('POST', '/aprendizado/sugestoes', p),
  aprendizadoPontos: (modelo: string, tarefa: string) => chamar<PontoRestauracao[]>('GET', `/aprendizado/pontos?${qualTarefa(modelo, tarefa)}`),
  criarPonto: (modelo: string, tarefa: string, nome: string) => chamar<PontoRestauracao>('POST', '/aprendizado/pontos', { modelo, tarefa, nome }),
  /** O estado de agora vira um ponto antes: dá para desfazer. */
  voltarPonto: (modelo: string, tarefa: string, id: string) => chamar<void>('POST', '/aprendizado/pontos/voltar', { modelo, tarefa, id }),
  apagarPonto: (modelo: string, tarefa: string, id: string) => chamar<void>('DELETE', '/aprendizado/pontos', { modelo, tarefa, id }),
  zerarTarefa: (modelo: string, tarefa: string) => chamar<{ ok: boolean }>('POST', '/aprendizado/zerar', { modelo, tarefa }),
  /** Grava a tarefa num arquivo em dados\exportacoes. */
  exportarTarefa: (modelo: string, tarefa: string) => chamar<{ caminho: string; bytes: number }>('POST', '/aprendizado/exportar', { modelo, tarefa }),
  /** Substitui o aprendizado da tarefa pelo de um arquivo exportado do MESMO modelo. */
  importarTarefa: (modelo: string, tarefa: string, conteudoBase64: string) =>
    chamar<{ ok: boolean }>('POST', '/aprendizado/importar', { modelo, tarefa, conteudo_base64: conteudoBase64 }),
  /** Abre dados\aprendizado no Explorador. */
  abrirAprendizado: () => chamar<{ pasta: string }>('POST', '/aprendizado/abrir-pasta'),
  /** O que a tela lembra entre aberturas (dados\\tela.json): a porta do painel muda, o localStorage não serve. */
  preferencias: () => chamar<Record<string, string>>('GET', '/tela'),
  gravarPreferencias: (p: Record<string, string>) => chamar<Record<string, string>>('PUT', '/tela', p),
  // ─── modelos online (docs/ONLINE.md) ───
  /** Consentimento, provedores (chave só mascarada) e os modelos online adicionados. */
  online: () => chamar<EstadoOnline>('GET', '/online'),
  /** Aceita (com a versão do texto que a pessoa leu) ou revoga o envio de dados para fora. */
  decidirConsentimento: (aceitar: boolean, versaoTexto: number) => chamar<EstadoOnline>('POST', '/online/consentimento', { aceitar, versao_texto: versaoTexto }),
  gravarChaveOnline: (provedor: string, chave: string) => chamar<{ ok: boolean; chave: string }>('PUT', `/online/chaves/${encodeURIComponent(provedor)}`, { chave }),
  apagarChaveOnline: (provedor: string) => chamar<void>('DELETE', `/online/chaves/${encodeURIComponent(provedor)}`),
  /** Lista os modelos do provedor com a chave (ou, sem lista, um pedido mínimo com texto fixo). */
  testarChaveOnline: (provedor: string) => chamar<{ ok: boolean; modelos: number; ms: number; como: string }>('POST', `/online/chaves/${encodeURIComponent(provedor)}/testar`),
  gravarUrlOnline: (provedor: string, url: string) => chamar<void>('PUT', `/online/provedores/${encodeURIComponent(provedor)}/url`, { url }),
  modelosDoProvedor: (provedor: string, atualizar = false) =>
    chamar<ModeloListadoOnline[]>('GET', `/online/provedores/${encodeURIComponent(provedor)}/modelos?atualizar=${atualizar}`),
  adicionarOnline: (id: string) => chamar<{ ok: boolean; id: string }>('POST', '/online/modelos', { id }),
  removerOnline: (id: string) => chamar<void>('DELETE', `/online/modelos/${encodeURIComponent(id)}`),
  // ─── imagens (docs/IMAGENS.md) ───
  imagens: () => chamar<EstadoImagens>('GET', '/imagens'),
  /** `imagens`: data URLs, na ordem. */
  criarImagem: (pedido: PedidoImagem, imagens: string[]) => chamar<TarefaImagem>('POST', '/imagens/tarefas', { pedido, imagens }),
  cancelarImagem: (id: string) => chamar<{ ok: boolean }>('POST', `/imagens/tarefas/${encodeURIComponent(id)}/cancelar`),
  apagarTarefaImagem: (id: string) => chamar<void>('DELETE', `/imagens/tarefas/${encodeURIComponent(id)}`),
  /** Com a última imagem, a tarefa sai junto. */
  apagarImagem: (id: string, nome: string) => chamar<void>('DELETE', `/imagens/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`),
  abrirPastaImagem: (id: string) => chamar<void>('POST', `/imagens/tarefas/${encodeURIComponent(id)}/abrir-pasta`),
  /** `aceito`: a pessoa viu e aceitou a licença mostrada. */
  baixarModeloImagem: (id: string, aceito: boolean) => chamar<void>('POST', `/imagens/modelos/${encodeURIComponent(id)}/baixar`, { aceito }),
  cancelarModeloImagem: (id: string) => chamar<void>('POST', `/imagens/modelos/${encodeURIComponent(id)}/cancelar`),
  removerModeloImagem: (id: string) => chamar<void>('DELETE', `/imagens/modelos/${encodeURIComponent(id)}`),
  // ─── música e efeitos (docs/SONS.md) ───
  som: () => chamar<EstadoSom>('GET', '/som'),
  criarSom: (pedido: PedidoSom) => chamar<TarefaSom>('POST', '/som/tarefas', pedido),
  cancelarSom: (id: string) => chamar<{ ok: boolean }>('POST', `/som/tarefas/${encodeURIComponent(id)}/cancelar`),
  apagarSom: (id: string) => chamar<void>('DELETE', `/som/tarefas/${encodeURIComponent(id)}`),
  abrirPastaSom: (id: string) => chamar<void>('POST', `/som/tarefas/${encodeURIComponent(id)}/abrir-pasta`),
  removerModeloSom: (id: string) => chamar<void>('DELETE', `/som/modelos/${encodeURIComponent(id)}`),
  // ─── vídeo (docs/VIDEO.md) ───
  video: () => chamar<EstadoVideo>('GET', '/video'),
  /** `imagens`: data URL ou base64. */
  criarVideo: (pedido: PedidoVideo, imagens: string[]) => chamar<TarefaVideo>('POST', '/video/tarefas', { pedido, imagens }),
  cancelarVideo: (id: string) => chamar<{ ok: boolean }>('POST', `/video/tarefas/${encodeURIComponent(id)}/cancelar`),
  apagarVideo: (id: string) => chamar<void>('DELETE', `/video/tarefas/${encodeURIComponent(id)}`),
  abrirPastaVideo: (id: string) => chamar<void>('POST', `/video/tarefas/${encodeURIComponent(id)}/abrir-pasta`),
  // ─── vídeo para animação (docs/ANIMACAO.md) ───
  movimento: () => chamar<EstadoMovimento>('GET', '/movimento'),
  criarMovimento: (pedido: PedidoMovimento) => chamar<TarefaMovimento>('POST', '/movimento/tarefas', pedido),
  cancelarMovimento: (id: string) => chamar<{ ok: boolean }>('POST', `/movimento/tarefas/${encodeURIComponent(id)}/cancelar`),
  apagarMovimento: (id: string) => chamar<void>('DELETE', `/movimento/tarefas/${encodeURIComponent(id)}`),
  abrirPastaMovimento: (id: string) => chamar<void>('POST', `/movimento/tarefas/${encodeURIComponent(id)}/abrir-pasta`),
  informacoesDoVideo: (video: string) => chamar<InformacoesVideo>('GET', `/movimento/video?video=${encodeURIComponent(video)}`),
  /** Abre a janela do Windows; `caminho` '' = a pessoa desistiu. */
  escolherArquivo: (tipo: 'video' | 'personagem' | 'blender' | 'saida' | 'modelo-pasta' | 'modelo-arquivo', sugestao = '') => chamar<{ caminho: string }>('POST', '/movimento/escolher', { tipo, sugestao }),
  escolherBlender: (caminho: string) => chamar<void>('POST', '/movimento/blender', { caminho }),
  /** `saida` '' = abre o Blender; senão, grava este arquivo novo e volta quando terminar. */
  levarAoBlender: (id: string, l: { personagem: string; armadura: string; saida: string }) => chamar<ResultadoBlender>('POST', `/movimento/tarefas/${encodeURIComponent(id)}/blender`, l),
  // ─── baixar modelos de qualquer função ───
  baixaveis: (funcao = '') => chamar<ListaBaixaveis>('GET', `/baixaveis?funcao=${encodeURIComponent(funcao)}`),
  /** `licencaAceita`: a `versao_licenca` que a pessoa leu e aceitou; '' = não havia o que aceitar. */
  baixarBaixavel: (funcao: string, id: string, licencaAceita: string) =>
    chamar<Baixavel>('POST', `/baixaveis/${encodeURIComponent(funcao)}/${encodeURIComponent(id)}/baixar`, { licenca_aceita: licencaAceita }),
  cancelarBaixavel: (funcao: string, id: string) => chamar<void>('POST', `/baixaveis/${encodeURIComponent(funcao)}/${encodeURIComponent(id)}/cancelar`),
  /** O que já veio fica: baixar de novo continua dali. */
  pausarBaixavel: (funcao: string, id: string) => chamar<void>('POST', `/baixaveis/${encodeURIComponent(funcao)}/${encodeURIComponent(id)}/pausar`),
  /** Apaga o que veio baixado; um modelo apontado só sai da lista. */
  removerBaixavel: (funcao: string, id: string) => chamar<void>('DELETE', `/baixaveis/${encodeURIComponent(funcao)}/${encodeURIComponent(id)}`),
  // ─── os modelos que a pessoa adiciona ───
  cadastro: () => chamar<Adicionado[]>('GET', '/cadastro'),
  /** Descobre o que é o modelo, sem baixar os pesos nem guardar nada. */
  lerCadastro: (p: PedidoCadastro) => chamar<LeituraCadastro>('POST', '/cadastro/ler', p),
  adicionarModelo: (m: PedidoCadastro & { ajustes: AjustesCadastro; config: ConfigModelo | null; baixar: boolean; licenca_aceita: string }) =>
    chamar<Adicionado>('POST', '/cadastro', m),
  editarAdicionado: (funcao: string, id: string, a: AjustesCadastro) => chamar<Adicionado>('PUT', `/cadastro/${encodeURIComponent(funcao)}/${encodeURIComponent(id)}`, a),
  /** A busca das funções que não são de texto: só nomes, sem conferir. */
  buscarHfDe: (funcao: string, q: string) => chamar<{ resultados: RepositorioHf[] }>('GET', `/huggingface/buscar?funcao=${encodeURIComponent(funcao)}&q=${encodeURIComponent(q)}`),
  // ─── modelos 3D (docs/3D.md) ───
  tresd: () => chamar<EstadoTresd>('GET', '/3d'),
  /** Quanto deve custar, antes de gerar (nem o texto nem a imagem saem para isto). */
  estimar3d: (p: Pedido3d) => chamar<{ custo: Custo3d | null }>('POST', '/3d/estimar', p),
  /** `imagem`, `malha` e `vistas`: data URL ou base64. 412 sem o aceite. */
  criar3d: (pedido: Pedido3d, imagem: string, malha: string, vistas: Partial<Record<Vista3d, string>> = {}) => chamar<Tarefa3d>('POST', '/3d/tarefas', { pedido, imagem, malha, vistas }),
  /** Refaz no TRELLIS.2 1024 uma peça pronta: cria outra tarefa e a original fica. */
  aperfeicoar3d: (id: string) => chamar<Tarefa3d>('POST', `/3d/tarefas/${encodeURIComponent(id)}/aperfeicoar`),
  /** Faz a versão leve, para jogo: cria outra tarefa e a original fica. */
  otimizar3d: (id: string, uso: Uso3d, semelhanca: number) => chamar<Tarefa3d>('POST', `/3d/tarefas/${encodeURIComponent(id)}/otimizar`, { uso, semelhanca }),
  /** O mesmo, com um .glb da pessoa (data URL). */
  otimizarArquivo3d: (malha: string, nome: string, uso: Uso3d, semelhanca: number) =>
    chamar<Tarefa3d>('POST', '/3d/tarefas', { pedido: { tipo: 'otimizar', provedor: 'local', prompt: nome, uso, semelhanca }, malha }),
  /** O cabelo em tiras, feito pelo Blender deste computador. Volta na hora, com a tarefa nova. */
  tirasDeCabelo: (id: string, detalhe: DetalheTiras) => chamar<Tarefa3d>('POST', `/3d/tarefas/${encodeURIComponent(id)}/tiras`, { detalhe }),
  abrirNoBlender3d: (id: string) => chamar<void>('POST', `/3d/tarefas/${encodeURIComponent(id)}/blender`),
  cancelar3d: (id: string) => chamar<{ ok: boolean }>('POST', `/3d/tarefas/${encodeURIComponent(id)}/cancelar`),
  /** Busca o resultado de uma tarefa já criada no provedor (não cria outra). */
  retomar3d: (id: string) => chamar<Tarefa3d>('POST', `/3d/tarefas/${encodeURIComponent(id)}/retomar`),
  apagar3d: (id: string) => chamar<void>('DELETE', `/3d/tarefas/${encodeURIComponent(id)}`),
  abrirPasta3d: (id: string) => chamar<void>('POST', `/3d/tarefas/${encodeURIComponent(id)}/abrir-pasta`),
  saldo3d: (provedor: string) => chamar<{ saldo: Custo3d | null }>('GET', `/3d/saldo/${encodeURIComponent(provedor)}`),
  dispositivo3d: (dispositivo: string) => chamar<void>('PUT', '/3d/local', { dispositivo }),
  /** `aceito`: a pessoa aceitou as licenças mostradas. Continua de onde parou. */
  baixarModelo3d: (id: string, aceito: boolean) => chamar<void>('POST', `/3d/local/${encodeURIComponent(id)}/baixar`, { aceito }),
  cancelarModelo3d: (id: string) => chamar<void>('POST', `/3d/local/${encodeURIComponent(id)}/cancelar`),
  removerModelo3d: (id: string) => chamar<void>('DELETE', `/3d/local/${encodeURIComponent(id)}`),
  /** A instalação em Python de versões anteriores. */
  removerAntiga3d: () => chamar<void>('DELETE', '/3d/local/antiga'),
  // ─── padrões por função e texto → voz (docs/VOZ.md) ───
  padroes: () => chamar<PadraoFuncao[]>('GET', '/padroes'),
  /** Troca o principal e a reserva de uma função, sem tocar nas outras. 412 sem o aceite, para um modelo online. */
  gravarPadrao: (funcao: Funcao, modelo: string, reserva: string) => chamar<PadraoFuncao[]>('PUT', `/padroes/${funcao}`, { modelo, reserva }),
  /** Em `q`: '' = o online já escolhido, senão o do conjunto; 'local' = o do conjunto; ou um modelo online (412 sem o aceite ao usar) */
  conjuntos: (q: { texto: string; voz: string }) => chamar<Conjunto[]>('GET', `/conjuntos?${new URLSearchParams(q)}`),
  usarConjunto: (id: string, q: { texto: string; voz: string }) => chamar<Conjunto[]>('PUT', `/conjuntos/${id}?${new URLSearchParams(q)}`),
  gravarReservaDeMemoria: (r: ReservaMemoria) => chamar<Conjunto[]>('PUT', '/reserva-de-memoria', r),
  voz: () => chamar<EstadoVoz>('GET', '/voz'),
  /** Cria (id vazio) ou muda uma voz. */
  gravarVoz: (v: RascunhoVoz) => chamar<VozSalva>('POST', '/voz/vozes', v),
  apagarVoz: (id: string) => chamar<void>('DELETE', `/voz/vozes/${encodeURIComponent(id)}`),
  escolherVoz: (id: string) => chamar<void>('PUT', `/voz/vozes/${encodeURIComponent(id)}/padrao`),
  /** A importação de gravações: uma por vez, no motor, até salvar ou limpar. */
  limparImportacao: () => chamar<void>('DELETE', '/voz/importacao'),
  importarPasta: (pasta: string) => chamar<ImportacaoVoz>('POST', '/voz/importacao/pasta', { pasta }),
  enviarGravacao: (nome: string, audio: Blob, texto = '') =>
    chamar<ImportacaoVoz>('POST', `/voz/importacao/arquivos?nome=${encodeURIComponent(nome)}&texto=${encodeURIComponent(texto)}`, audio),
  montarGravacoes: (e: { pessoa: string; emocoes: Record<string, string> }) => chamar<ImportacaoVoz>('POST', '/voz/importacao/montar', e),
  salvarGravacoes: (s: PerfilVoz & { voz: string; nome: string; textos: Record<string, string>; origem: string; licenca: string; autorizada: boolean; sintetica: boolean | null }) =>
    chamar<VozSalva>('POST', '/voz/importacao/salvar', s),
  qualidadeDaVoz: (qualidade: VozLocal['qualidade']) => chamar<void>('PUT', '/voz/local', { qualidade }),
  vozLocal: (nome: string, acao: 'baixar' | 'cancelar' | 'carregar' | 'fechar' | 'remover') => chamar<VozLocal>('POST', `/voz/local/${encodeURIComponent(nome)}/${acao}`),
  /** A tomada (semente) que vale daqui em diante para a emoção, naquele modelo. */
  escolherTomada: (id: string, modelo: string, emocao: string, semente: number) => chamar<VozSalva>('PUT', `/voz/vozes/${encodeURIComponent(id)}/semente`, { modelo, emocao, semente }),
  abrirPastaDasVozes: () => chamar<{ pasta: string }>('POST', '/voz/abrir-pasta'),
  apagarReferencia: (id: string, referencia: string) => chamar<VozSalva>('DELETE', `/voz/vozes/${encodeURIComponent(id)}/referencias/${referencia}`),
  corrigirReferencia: (id: string, referencia: string, transcricao: string) => chamar<VozSalva>('PUT', `/voz/vozes/${encodeURIComponent(id)}/referencias/${referencia}`, { transcricao }),
  /** Ouve cada gravação salva com o modelo de fala para texto e compara com o texto dela. */
  conferirReferencias: (id: string) => chamar<{ id: string; ouvido: string; difere: boolean; repete: boolean }[]>('POST', `/voz/vozes/${encodeURIComponent(id)}/conferir`),
  /** As vozes da conta (não gera áudio). 412 sem o aceite. */
  vozesDoProvedor: (provedor: string, idioma: string) => chamar<VozListada[]>('GET', `/voz/provedores/${encodeURIComponent(provedor)}/vozes?idioma=${encodeURIComponent(idioma)}`),
  /** A fala inteira num WAV. Abortar para a geração. */
  testarVoz: async (p: { texto: string; voz: string; emocao: string; intensidade: number; modelo: string; semente?: number }, signal: AbortSignal) => {
    const r = await pedir('POST', '/voz/falar', p, signal)
    return { audio: await r.blob(), modelo: r.headers.get('x-modelo') ?? '', doCache: r.headers.get('x-do-cache') === 'true', primeiroMs: Number(r.headers.get('x-primeiro-ms')) }
  },
  // ─── fala → texto (docs/FALA.md) ───
  fala: () => chamar<EstadoFala>('GET', '/fala'),
  baixarFala: (nome: string) => chamar<void>('POST', `/fala/${encodeURIComponent(nome)}/baixar`),
  cancelarFala: (nome: string) => chamar<void>('POST', `/fala/${encodeURIComponent(nome)}/cancelar`),
  /** O modelo de imagem ou vídeo que fica na memória: um por vez. */
  carregado: () => chamar<Carregado>('GET', '/carregado'),
  /** Volta quando o modelo já está na memória. */
  carregarMidia: (funcao: string, id: string) => chamar<void>('POST', `/carregado/${funcao}/${encodeURIComponent(id)}`),
  descarregarMidia: () => chamar<void>('DELETE', '/carregado'),
  ajustarModelo: (funcao: string, id: string, a: AjusteModelo) => chamar<void>('PUT', `/ajustes/${funcao}/${encodeURIComponent(id)}`, a),
  testes: () => chamar<Testes>('GET', '/testes'),
  testarOutro: (funcao: string, id: string) => chamar<void>('POST', `/testes/${funcao}/${encodeURIComponent(id)}`),
  pararTeste: (funcao: string, id: string) => chamar<void>('DELETE', `/testes/${funcao}/${encodeURIComponent(id)}`),
  /** Volta quando o modelo já está na memória. */
  carregarFala: (nome: string) => chamar<void>('POST', `/fala/${encodeURIComponent(nome)}/carregar`),
  descarregarFala: (nome: string) => chamar<void>('POST', `/fala/${encodeURIComponent(nome)}/descarregar`),
  removerFala: (nome: string) => chamar<void>('DELETE', `/fala/${encodeURIComponent(nome)}`),
  // ─── desempenho e depuração das chamadas ───
  /** Uma medida por pedido, local ou online, da mais nova para a mais antiga. */
  desempenho: (max = 1000) => chamar<{ medidas: Medida[] }>('GET', `/desempenho?max=${max}`),
  limparDesempenho: () => chamar<void>('DELETE', '/desempenho'),
  chamadasOnline: () => chamar<{ chamadas: ChamadaOnline[] }>('GET', '/online/chamadas'),
  /** Uma chamada com o conteúdo, se estiver guardado. */
  chamadaOnline: (id: string) => chamar<{ chamada: ChamadaOnline; conteudo: ConteudoChamada | null }>('GET', `/online/chamadas/${encodeURIComponent(id)}`),
  exportarChamada: (id: string) => chamar<{ caminho: string; bytes: number }>('POST', `/online/chamadas/${encodeURIComponent(id)}/exportar`),
  /** Apaga as chamadas guardadas e o conteúdo online da memória do motor. */
  limparChamadas: () => chamar<{ ok: boolean; apagadas: number }>('DELETE', '/online/chamadas'),
  retencaoOnline: () => chamar<EstadoRetencao>('GET', '/online/depuracao'),
  gravarRetencaoOnline: (r: RetencaoOnline) => chamar<EstadoRetencao>('PUT', '/online/depuracao', r),
  // ─── Comparar modelos (docs/PLANO_COMPARAR.md §5) ───
  /** Os 7 tipos de cenário (com os extras da pasta) e a base sugerida. */
  comparacaoCatalogo: () => chamar<CatalogoComparacao>('GET', '/comparacao/catalogo'),
  /** Começa uma rodada (uma de cada vez). `por_tipo` 0 = todos os cenários. */
  iniciarComparacao: (p: PedidoComparacao) => chamar<{ id: string }>('POST', '/comparacao/iniciar', p),
  comparacaoAndamento: () => chamar<AndamentoComparacao>('GET', '/comparacao/andamento'),
  cancelarComparacao: () => chamar<{ ok: boolean }>('POST', '/comparacao/cancelar'),
  /** As rodadas guardadas, da mais nova para a mais antiga. */
  comparacaoHistorico: () => chamar<RodadaComparacao[]>('GET', '/comparacao/historico'),
  /** O resultado.json inteiro de uma rodada. */
  comparacaoResultado: (id: string) => chamar<ResultadoComparacao>('GET', `/comparacao/resultado?id=${encodeURIComponent(id)}`),
  apagarComparacao: (id: string) => chamar<void>('DELETE', `/comparacao/${encodeURIComponent(id)}`),
  /** Abre dados\comparacoes no Explorador. */
  abrirComparacoes: () => chamar<{ pasta?: string }>('POST', '/comparacao/abrir-pasta'),
}

/** Um áudio da importação: `gravacoes/<id>` ou `montagens/<emoção>`. */
export function urlImportacao(qual: string): string {
  return `${config.apiUrl}/api/voz/importacao/${qual}`
}

/** Um áudio de referência de uma voz. */
export function urlReferencia(id: string, referencia: string): string {
  return `${config.apiUrl}/api/voz/vozes/${encodeURIComponent(id)}/referencias/${referencia}`
}

/** Um arquivo de uma tarefa 3D (modelo.glb, previa.png, textura-*.png). */
export function urlArquivo3d(id: string, nome: string): string {
  return `${config.apiUrl}/api/3d/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`
}

/** Uma imagem de uma tarefa (imagem-1.png, entrada-1.png). */
export function urlImagem(id: string, nome: string): string {
  return `${config.apiUrl}/api/imagens/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`
}

/** video.mp4 ou capa.jpg de um vídeo gerado. */
export function urlVideo(id: string, nome: string): string {
  return `${config.apiUrl}/api/video/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`
}

/** movimento.glb, movimento.bvh ou capa.jpg de uma animação. */
export function urlMovimento(id: string, nome: string): string {
  return `${config.apiUrl}/api/movimento/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`
}

/** Um quadro de um vídeo deste computador. */
export function urlQuadro(video: string, t: number): string {
  return `${config.apiUrl}/api/movimento/quadro?video=${encodeURIComponent(video)}&t=${t}`
}

export function urlAddonBlender(): string {
  return `${config.apiUrl}/api/movimento/addon.py`
}

/** Um som de uma tarefa (som-1.wav). */
export function urlSom(id: string, nome: string): string {
  return `${config.apiUrl}/api/som/tarefas/${encodeURIComponent(id)}/arquivo/${encodeURIComponent(nome)}`
}

/** A imagem de um pedido recente (só enquanto está na memória do motor). */
export function urlImagemPedido(id: string): string {
  return `${config.apiUrl}/api/depuracao/imagem/${encodeURIComponent(id)}`
}

/** O endereço do PNG de um cenário de imagem (para o `<img>`). */
export function urlImagemComparacao(nome: string): string {
  return `${config.apiUrl}/api/comparacao/imagem/${encodeURIComponent(nome)}`
}

/** A janela do app expõe `window.ipc` (wry); no navegador do dev ele não existe. */
interface JanelaDoApp extends Window {
  ipc?: { postMessage: (m: string) => void }
}
const doApp = window as JanelaDoApp

/** Fala com a janela do app (barra própria). Fora do app (navegador do dev), não faz nada. */
export function janela(acao: 'arrastar' | 'minimizar' | 'maximizar' | 'fechar' | 'sair' | 'redimensionar-topo') {
  doApp.ipc?.postMessage(JSON.stringify({ tipo: 'janela', acao }))
}

/** Abre uma página da lista permitida (Hugging Face, chaves, licenças) no navegador padrão (dentro do app, pelo app: a janela só mostra o painel). */
export function abrirNoNavegador(url: string) {
  if (doApp.ipc) doApp.ipc.postMessage(JSON.stringify({ tipo: 'abrir', url }))
  else window.open(url, '_blank', 'noopener,noreferrer')
}

export function dentroDoApp(): boolean {
  return doApp.ipc !== undefined
}

/** A miniatura do último teste; `quando` separa um teste do outro no cache. */
export function urlAmostra(funcao: string, id: string, quando: number): string {
  return `${config.apiUrl}/api/testes/${funcao}/${encodeURIComponent(id)}/amostra?q=${quando}`
}
