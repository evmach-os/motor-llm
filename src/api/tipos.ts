// Tipos da API do painel (nucleo/src/painel.rs) e dos itens do registro (nucleo/src/registro.rs).

export type Situacao = 'ausente' | 'no_disco' | 'carregando' | 'na_ram' | 'na_vram' | 'erro' | 'desconhecida' | 'online'
export type Residencia = 'disco' | 'ram' | 'vram'
export type PrecisaoPesos = 'q8' | 'original' | 'q6'
/** O que a atenção guarda de cada token da conversa; separado do formato dos pesos. */
export type FormatoCache = 'f32' | 'bf16' | 'q8' | 'q6'

/** Um formato que a tela oferece; `motivo` = por que não serve neste modelo ('' = serve). */
export interface OpcaoFormato<T extends string> {
  valor: T
  motivo: string
}

export interface FormatosDoModelo {
  pesos: OpcaoFormato<PrecisaoPesos>[]
  cache: OpcaoFormato<FormatoCache>[]
}

export type NivelDetalhe = 'nenhum' | 'basico' | 'depuracao'

export interface Capacidades {
  texto: boolean
  imagem: boolean
  audio: boolean
  video: boolean
  pensamento: boolean
  ferramentas: boolean
  json: boolean
  /** nível 2: escolhe uma ação de uma lista sem gerar texto (motor com `versao_protocolo` 2) */
  escolher?: boolean
  /** guarda o aprendizado do Escolher por (modelo, tarefa) */
  aprendizado?: boolean
}

/** O pico de memória de um modelo local em uso, e o nível que sai dele. */
export interface UsoLocal {
  /** '' = passa do alto */
  nivel: '' | 'baixo' | 'medio' | 'alto'
  bytes_vram: number
  bytes_ram: number
  medido: boolean
  cabe: 'agora' | 'se_liberar' | 'nao'
}

export interface ConfigModelo {
  dispositivo: string
  residencia: Residencia
  pre_carregar: boolean
  precisao: PrecisaoPesos
  /** só texto e visão */
  cache: FormatoCache
  /** onde fica a tabela por camada do Gemma 4; auto = na RAM só se houver folga */
  tabela: 'auto' | 'ram' | 'disco'
}

export interface Modelo {
  nome: string
  repositorio: string
  arquitetura: string
  situacao: Situacao
  dispositivo: string
  progresso: number
  capacidades?: Capacidades
  bytes_ram: number
  bytes_vram: number
  /** só nos locais */
  uso?: UsoLocal | null
  padrao: boolean
  erro: string
  contexto_max: number
  bytes_disco: number
  precisao: string
  config: ConfigModelo
  /** de onde veio, para a tela (catálogo do motor) */
  descricao: string
  /** download que parou no meio: baixar de novo continua de onde parou */
  interrompido: boolean
  /** só nos que estão no disco */
  formatos?: FormatosDoModelo
  /** está em uso com outro formato: a troca vale na próxima carga */
  proxima_carga?: boolean
  /** não é erro: respondendo pela RAM porque a placa encheu */
  aviso?: string
  /** o teste depois do download (`origem.json`); null = ainda não testado */
  teste: TesteModelo | null
  /** modelo online (`provedor:modelo`): roda numa API externa, os dados saem do computador */
  online?: boolean
  /** o provedor do modelo online (anthropic, openai, xai, nvidia, google, deepseek, minimax, zai, openrouter) */
  provedor?: string
}

/** O teste que o motor roda depois de baixar: carrega o modelo e faz uma pergunta de controle. */
export interface TesteModelo {
  ok: boolean
  /** a resposta fala de Brasília (pesos lidos certo) */
  coerente?: boolean
  pergunta?: string
  resposta?: string
  erro?: string
  dispositivo: string
  carga_s?: number
  ttft_ms?: number
  /** do pedido à resposta completa */
  total_ms?: number
  decode_tok_s?: number
  tokens_gerados?: number
  /** por que o teste não rodou onde o modelo está configurado (ex.: placa ocupada → CPU) */
  nota?: string
  quando_ms: number
}

/** O que a conferência concluiu sobre um modelo do Hugging Face (nucleo/src/huggingface.rs). */
export type Veredito = 'roda' | 'nao_roda' | 'nao_cabe' | 'precisa_token' | 'sem_acesso' | 'indeterminado'

export interface Achado {
  repositorio: string
  arquitetura: string
  downloads: number
  curtidas: number
  atualizado: string
  licenca: string
  restrito: boolean
  parametros: number
  bytes_download: number
  bytes_memoria: number
  veredito: Veredito
  motivo: string
  onde: string
  onde_texto: string
  pasta: string
  baixado: boolean
}

/** Uma medida de um recomendado num dispositivo (nucleo/src/recomendados.rs). */
export interface MedidaRecomendado {
  erro?: string
  /** a decisão inteira: 1º token + o resto */
  decisao_ms?: number
  primeiro_token_ms?: number
  tok_s?: number
  json_valido?: boolean
  decisao?: string
  traducao?: string
  fala?: string
  carga_s?: number
  bytes_ram?: number
  bytes_vram?: number
  threads_cpu?: number
}

export type FaixaRecomendado = 'leve' | 'intermediaria' | 'capaz'

export interface Recomendado {
  repositorio: string
  nome: string
  familia: string
  faixa: FaixaRecomendado
  bom_para: string[]
  nota: string
  licenca: string
  /** bateria das ferramentas internas: certas de 7 (null = não medido) */
  ferramentas: number | null
  pasta: string
  baixado: boolean
  /** onde rodar junto com o jogo */
  onde: 'cpu' | 'gpu'
  cpu: MedidaRecomendado | null
  gpu: MedidaRecomendado | null
}

export interface TokenHf {
  configurado: boolean
  conta: string
}

export interface Placa {
  indice: number
  nome: string
  vram_total: number
  vram_livre: number
  arquitetura: string
}

export interface Download {
  repositorio: string
  /** a pasta do modelo (o nome dele no motor) */
  nome: string
  arquivo: string
  baixados: number
  total: number
  terminado: boolean
  cancelado: boolean
  erro: string
}

export interface Estado {
  versao: string
  versao_protocolo: number
  modelos: Modelo[]
  clientes: number
  sessoes: number
  na_fila: number
  ram_total: number
  ram_livre: number
  placas: Placa[]
  nucleos_fisicos: number
  threads: number
  pasta_modelos: string
  pasta_dados: string
  acessos: { tcp?: string | null; pipe?: string | null; http?: string | null }
  avisos: string[]
  downloads: Download[]
  /** testes de modelo em andamento: nome → etapa (na_fila | carregando | gerando) */
  testes: Record<string, string>
  /** a memória que outros programas reservaram (rpc Reservar) */
  reservas: ReservaAberta[]
}

export interface ReservaAberta {
  id: number
  cliente: string
  /** o índice da placa; null = só RAM */
  placa: number | null
  vram: number
  ram: number
  atendida: boolean
  esperando: string
}

/** A extensão do VS Code (nucleo/src/vscode.rs). */
export interface SituacaoVscode {
  vscode: boolean
  instalada: string | null
  versao: string
}

export interface Config {
  pasta_modelos: string
  tcp: string
  pipe: string
  /** a API no formato da OpenAI (VS Code); '' = desligada */
  http: string
  modelo_padrao: string
  /** o modelo local que assume quando o padrão é online e o consentimento foi revogado; '' = o de fábrica */
  reserva_local: string
  /** o padrão das outras funções; só muda por `api.gravarPadrao` */
  padroes?: unknown
  /** só muda por `api.gravarReservaDeMemoria` */
  memoria: ReservaMemoria
  /** com a placa cheia, o modelo responde pela RAM? */
  usar_ram: boolean
  /** VRAM que uma conversa longa deixa livre; perto disso, ela é compactada */
  folga_conversa_mb: number
  threads_cpu: number
  detalhe_externo: NivelDetalhe
  sessao_expira_min: number
  max_sessoes_por_modelo: number
  travar_clock_placa: boolean
  manter_placa_acordada: boolean
  iniciar_com_windows: boolean
  prioridade_alta: boolean
  modelos: Record<string, ConfigModelo>
  /** os que não são de texto, por `funcao:id`; só muda por `api.ajustarModelo` */
  outros: Record<string, AjusteModelo>
  ferramentas_internas: ConfigFerramentasInternas
}

/** Quando as ferramentas internas entram nos pedidos (nucleo/src/config.rs › ModoFerramentas). */
export type ModoFerramentas = 'desativado' | 'sob_demanda' | 'padrao'

/** Os nomes das ferramentas internas, na ordem da tela. São também as chaves de ligar/desligar na config. */
export const NOMES_FERRAMENTAS_INTERNAS = ['calculadora', 'calendario', 'busca_web'] as const
export type NomeFerramentaInterna = (typeof NOMES_FERRAMENTAS_INTERNAS)[number]

/** O modo e quais ferramentas internas estão ligadas. */
export type ConfigFerramentasInternas = { modo: ModoFerramentas } & Record<NomeFerramentaInterna, boolean>

/** Uma ferramenta que o próprio motor executa (GET /api/ferramentas). */
export interface FerramentaInterna {
  nome: string
  /** nome para a tela: Calculadora, Calendário, Busca na web */
  titulo: string
  /** o texto que o modelo lê */
  descricao: string
  /** JSON Schema dos argumentos, em texto */
  parametros_json: string
  ligada: boolean
}

export interface ListaFerramentasInternas {
  modo: string
  ferramentas: FerramentaInterna[]
}

/** Um uso de ferramenta interna no meio da resposta (evento `uso_ferramenta` e `fim.usos`). */
export interface UsoFerramenta {
  nome: string
  argumentos_json: string
  /** o que voltou para o modelo (JSON em texto; com erro, `{"erro": "…"}`) */
  resultado: string
  erro: boolean
  ms: number
}

export interface Sessao {
  id: string
  modelo: string
  dono: string
  mensagens: number
  tokens: number
  kv: number
  ociosa_s: number
  ao_vivo: boolean
  ocupada: boolean
}

export interface Conexao {
  id: string
  cliente: string
  transporte: string
  desde_ms: number
  pedidos: number
}

export interface InfoPlaca {
  tarefas_instaladas: boolean
  travado: boolean
  placas: Placa[]
}

export interface ResultadoTeste {
  ok: boolean
  ms?: number
  erro?: string
  versao_protocolo?: number
}

/** Parâmetros de geração que o painel manda. */
export interface Parametros {
  max_tokens?: number
  temperatura?: number
  top_k?: number
  top_p?: number
  semente?: number
  pensar?: boolean
  candidatos?: number
  esquema_json?: string
  parar_em?: string[]
  detalhe?: NivelDetalhe
}

// ─── eventos de depuração (protocolo/proto/motor.proto) ─────────────────────────────────────────

export interface Etapa {
  categoria: string
  nome: string
  detalhe: string
  duracao_ms: number
}

export interface Candidato {
  id: number
  texto: string
  prob: number
  logit: number
}

export interface Token {
  passo: number
  posicao: number
  id: number
  texto: string
  prob: number
  prob_amostragem: number
  rank: number
  entropia: number
  pensamento: boolean
  candidatos: Candidato[]
  forward_ms: number
  amostragem_ms: number
  bytes_estado: number
}

export interface Camada {
  fase: string
  passo: number
  indice: number
  tipo: string
  ms: number
  partes: { nome: string; ms: number }[]
  norma: number
  media: number
  desvio: number
  max_abs: number
}

export interface Precisao {
  modo: string
  camadas: { indice: number; tipo: string; erro_relativo: number; cosseno: number }[]
  erro_logits: number
  kl: number
  top1_igual: boolean
  top5_comuns: number
  ms_f32: number
  ms_modo: number
}

export interface FimDepuracao {
  texto: string
  pensamento: string
  resposta: string
  tokens_prompt: number
  tokens_gerados: number
  prefill_ms: number
  decode_ms: number
  ttft_ms: number
  prefill_tok_s: number
  decode_tok_s: number
  gflops_prefill: number
  gflops_decode: number
  motivo: string
}

export interface Evento {
  pedido_id: string
  seq: number
  t_ms: number
  tipo:
    | { Etapa: Etapa }
    | { Token: Token }
    | { Camada: Camada }
    | { Precisao: Precisao }
    | { Fim: FimDepuracao }
    | { Erro: { mensagem: string } }
}

export interface Metricas {
  tokens_prompt: number
  tokens_reusados: number
  tokens_processados: number
  tokens_gerados: number
  espera_fila_ms: number
  ttft_ms: number
  prefill_ms: number
  decode_ms: number
  prefill_tok_s: number
  decode_tok_s: number
  dispositivo: string
  /** do pedido à resposta completa: fila, prefill, decode e, com ferramentas internas, todas as rodadas e a
   * execução delas (ausente nos pedidos de um motor de versão anterior) */
  total_ms?: number
  /** modelo online: o provedor que respondeu */
  provedor?: string
  /** modelo online: o custo estimado em US$ (0 = desconhecido) */
  custo_usd?: number
  /** modelo online: só o que o provedor informou (motor com protocolo 4) */
  online?: MedidasOnline | null
}

/** O que o provedor informou de um pedido online. `null` = não informado (nunca zero no lugar de desconhecido). */
export interface MedidasOnline {
  tokens_entrada: number | null
  tokens_saida: number | null
  /** lidos do cache de prompt do provedor (dentro da entrada) */
  tokens_cache: number | null
  tokens_cache_escrita: number | null
  /** dentro da saída */
  tokens_raciocinio: number | null
  /** do envio ao 1º token, sem a fila do motor */
  ttft_ms: number | null
  total_ms: number
  tokens_por_segundo: number | null
  custo_usd: number | null
  custo_origem: 'informado' | 'estimado' | ''
  repeticoes: number
  status_http: number | null
  modelo_pedido: string
  modelo_respondeu: string | null
  id_no_provedor: string | null
  /** no histórico, pares [nome, valor]; no registro ao vivo, objetos */
  limites: [string, string][] | { nome: string; valor: string }[]
  chamadas: number
}

export type ResultadoPedido = 'ok' | 'erro' | 'cancelada' | 'tempo_esgotado' | 'limite_provedor' | 'sem_aceite'

/** Um pedido no histórico de desempenho (GET /api/desempenho): local ou online, só números e nomes. */
export interface Medida {
  inicio_unix_ms: number
  pedido_id: string
  sessao: string
  origem: string
  modelo: string
  dispositivo: string
  /** vazio = local */
  provedor: string
  resultado: ResultadoPedido
  motivo: string
  erro: string
  fim: string
  duracao_ms: number
  numeros: {
    tokens_prompt: number
    tokens_reusados: number
    tokens_processados: number
    tokens_gerados: number
    espera_fila_ms: number
    ttft_ms: number
    prefill_ms: number
    decode_ms: number
    prefill_tok_s: number
    decode_tok_s: number
    total_ms: number
  } | null
  online: MedidasOnline | null
}

export interface TentativaOnline {
  numero: number
  inicio_ms: number
  dns_ms: number | null
  tcp_ms: number | null
  tls_ms: number | null
  conexao_reaproveitada: boolean
  enviado_ms: number | null
  resposta_ms: number | null
  fim_ms: number
  status: number | null
  cabecalhos: [string, string][]
  motivo: string
  mensagem: string
  espera_ms: number | null
}

/** Uma chamada HTTP a um provedor, sem o conteúdo (nucleo/src/online/chamadas.rs). */
export interface ChamadaOnline {
  id: string
  pedido_id: string
  sessao: string
  origem: string
  tipo: string
  provedor: string
  inicio_unix_ms: number
  metodo: string
  url: string
  resultado: ResultadoPedido
  motivo: string
  erro: string
  fim: string
  medidas: MedidasOnline
  tentativas: TentativaOnline[]
  linha_do_tempo: { nome: string; ms: number }[]
  cabecalhos_pedido: [string, string][]
  tem_conteudo: boolean
}

/** Prompt, resposta e eventos de uma chamada: ficam só neste computador. */
export interface ConteudoChamada {
  pedido: unknown
  imagens: string[]
  resposta: string
  pensamento: string
  ferramentas: { id: string; nome: string; argumentos: string }[]
  eventos: { ms: number; evento: string; dado: string }[]
  eventos_cortados: number
  erros: string[]
}

export interface RetencaoOnline {
  conteudo: boolean
  dias: number
  max_chamadas: number
  max_mb: number
}

export interface EstadoRetencao {
  retencao: RetencaoOnline
  chamadas: number
  bytes: number
}

// ─── modelos online (nucleo/src/online) ───

export interface ConsentimentoOnline {
  /** vale até revogar, mesmo que o texto mude depois */
  aceito: boolean
  /** o aceite é de uma versão anterior do texto */
  texto_mudou: boolean
  aceito_em_ms: number
  aceito_por: string
  revogado_em_ms: number
  /** a versão do texto: o aceite manda a versão que a pessoa leu */
  versao_texto: number
  titulo: string
  texto: string
}

export interface RecomendadoOnline {
  /** `provedor:modelo` */
  id: string
  modelo: string
  descricao: string
  imagem: boolean
  /** US$ por milhão de tokens; 0 = não informado */
  preco_entrada: number
  preco_saida: number
  /** tokens que o modelo aceita; 0 = não informado */
  contexto: number
}

export interface ProvedorOnline {
  id: string
  nome: string
  familia: 'anthropic' | 'openai'
  site_chaves: string
  url_padrao: string
  /** a URL base trocada ('' = a padrão) */
  url_base: string
  /** a chave MASCARADA (`sk-ant…a1b2`); null = sem chave. A chave em si nunca sai do motor. */
  chave: string | null
  lista_modelos: boolean
  recomendados: RecomendadoOnline[]
}

export interface EstadoOnline {
  consentimento: ConsentimentoOnline
  provedores: ProvedorOnline[]
  /** os modelos online adicionados (`provedor:modelo`) */
  modelos: string[]
  /** o padrão que vale agora (a reserva local, se o padrão é online e não há consentimento) */
  padrao_efetivo: string
}

export interface ModeloListadoOnline {
  id: string
  nome: string
  imagem: boolean | null
  /** [entrada, saída] em US$ por milhão de tokens */
  preco: [number, number]
  contexto: number
}

// ─── modelos 3D (nucleo/src/tresd, docs/3D.md) ───

export type Tipo3d = 'texto' | 'imagem' | 'textura'
/** De que distância o objeto otimizado será visto. */
export type Uso3d = 'perto' | 'normal' | 'longe'
export type Estado3dTarefa = 'na_fila' | 'enviando' | 'gerando' | 'baixando' | 'pronta' | 'erro' | 'cancelada' | 'interrompida'

export interface Pedido3d {
  tipo: Tipo3d
  /** tripo | meshy | fal | local */
  provedor: string
  modelo: string
  prompt: string
  textura: boolean
  pbr: boolean
  alta: boolean
  faces: number | null
  semente: number | null
}

/** `null` = não informado. */
export interface Custo3d {
  creditos: number | null
  usd: number | null
  origem: string
}

/** Os outros ângulos do objeto; "direita" = o lado à direita de quem olha a frente. */
export type Vista3d = 'direita' | 'costas' | 'esquerda'

export interface Tarefa3d {
  id: string
  /** 'refino' nasce de uma peça pronta (aperfeicoar3d), não do formulário */
  pedido: Omit<Pedido3d, 'tipo'> & { tipo: Tipo3d | 'refino' | 'otimizar' | 'cabelo'; uso: Uso3d; semelhanca: number | null; detalhe: DetalheTiras }
  origem: string
  estado: Estado3dTarefa
  /** 0..1; null = o provedor não informa */
  progresso: number | null
  etapa: string
  erro: string
  motivo: string
  criada_ms: number
  fim_ms: number
  estimativa: Custo3d | null
  custo: Custo3d | null
  arquivos: string[]
  resumo: { malhas: number; vertices: number; triangulos: number; texturas: number } | null
  bytes: number
  /** a tarefa existe no provedor: dá para buscar o resultado sem criar (nem pagar) outra */
  pode_retomar: boolean
  /** feita aqui num modelo menor: dá para refazer no 1024 mantendo a forma */
  pode_aperfeicoar: boolean
  pode_otimizar: boolean
  otimizacao: Otimizacao3d | null
  /** uma peça original pronta; se ela é um cabelo, quem sabe é a pessoa */
  pode_virar_tiras: boolean
  tiras: Tiras3d | null
}

export type DetalheTiras = 'detalhado' | 'leve'

/** O cabelo em tiras que saiu de uma peça. */
export interface Tiras3d {
  tiras: number
  /** grupos de mechas que balançam; 0 = cabelo curto */
  correntes: number
  ossos: number
  textura: number
  /** 0 a 1: quanto da original tem tira por perto */
  cobertura: number
  antes_triangulos: number
}

/** A versão leve comparada com a original. Notas de 0 a 1. */
export interface Otimizacao3d {
  antes_triangulos: number
  antes_bytes: number
  antes_textura: number
  textura: number
  imagem: number
  contorno: number
  /** fração do maior lado do objeto */
  desvio: number
  /** chegou na semelhança pedida */
  alcancou: boolean
}

export interface ProvedorTresd {
  id: string
  nome: string
  aviso: string
  site_chaves: string
  url_padrao: string
  url_base: string
  /** mascarada; null = sem chave */
  chave: string | null
  prompt_max: number
  modelos: { id: string; descricao: string; texto: boolean; imagem: boolean; textura: boolean }[]
}

/** Um modelo 3D que roda neste computador (nucleo/src/tresd/modelos.rs). */
export interface ModeloLocal3d {
  id: string
  nome: string
  descricao: string
  /** pelo maior pico medido: baixo < 2,5 GB, medio < 5 GB, alto < 16 GB (de VRAM e de RAM) */
  nivel: 'baixo' | 'medio' | 'alto' | null
  pico: { vram: number; ram: number }
  resolucao: number
  textura: boolean
  cpu: boolean
  licencas: { de: string; nome: string; url: string }[]
  /** o que precisa ser aceito antes de baixar; vazio = nada */
  aceite: string
  cabe: boolean
  /** por que não cabe nesta máquina */
  motivo: string
  bytes: number
  /** o que falta baixar */
  falta: number
  baixado: boolean
  remover: { pastas: string[]; bytes: number }
  baixando: boolean
  feitos: number
  total: number
  etapa: string
  erro: string
  /** espera outro modelo 3D terminar de baixar */
  na_fila: boolean
}

export interface EstadoTresd {
  aceito: boolean
  provedores: ProvedorTresd[]
  /** a data da tabela de preços embutida */
  tabela_de: string
  local: {
    /** onde roda o TripoSR (o TRELLIS.2 é sempre na placa) */
    dispositivo: 'cpu' | 'cuda'
    modelos: ModeloLocal3d[]
    /** a instalação em Python de versões anteriores, se ainda está no disco */
    antiga: { pasta: string; bytes: number } | null
  }
  tarefas: Tarefa3d[]
}

// ─── imagens (nucleo/src/imagens, docs/IMAGENS.md) ───

/** texto = só o texto; imagem = parte de uma imagem, com força; referencia = edita ou junta as imagens pelo texto; recorte = só tira o fundo */
export type ModoImagem = 'texto' | 'imagem' | 'referencia' | 'recorte'

export interface PedidoImagem {
  modelo: string
  modo: ModoImagem
  positivo: string
  negativo: string
  largura: number
  altura: number
  passos: number
  guia: number
  forca: number
  semente: number | null
  quantidade: number
  /** maior sai antes na fila */
  prioridade: number
}

export interface TarefaImagem {
  id: string
  pedido: PedidoImagem
  origem: string
  estado: 'na_fila' | 'gerando' | 'pronta' | 'erro' | 'cancelada' | 'interrompida'
  progresso: number
  etapa: string
  erro: string
  motivo: string
  criada_ms: number
  inicio_ms: number
  fim_ms: number
  placa: string
  entradas: string[]
  imagens: string[]
}

export interface ModeloImagem {
  id: string
  nome: string
  descricao: string
  dica: string
  nivel: 'baixo' | 'medio' | 'alto' | null
  vram: number
  ram: number
  /** medido nesta base; false = conta pelo tamanho dos arquivos */
  medido: boolean
  vram_minima: number
  texto: boolean
  forca: boolean
  /** a força de partida deste modelo; 0 = não usa */
  forca_padrao: number
  referencias: number
  negativo: boolean
  passos: number
  passos_fixos: boolean
  guia: number
  multiplo: number
  largura: number
  altura: number
  positivo_sugerido: string
  negativo_sugerido: string
  licencas: { de: string; nome: string; url: string }[]
  resumo_licenca: string
  /** o que precisa ser aceito antes de baixar; vazio = licença livre */
  aceite: string
  aceito: boolean
  cabe: boolean
  motivo: string
  bytes: number
  falta: number
  baixado: boolean
  /** quanto sai do disco ao remover (os arquivos que outro modelo usa ficam) */
  remover: number
  baixando: boolean
  feitos: number
  total: number
  etapa: string
  erro: string
  /** espera outro modelo de imagem terminar de baixar */
  na_fila: boolean
}

export interface EstadoImagens {
  modelos: ModeloImagem[]
  tarefas: TarefaImagem[]
}

// ─── música e efeitos (nucleo/src/som, docs/SONS.md) ───

export type TipoSom = 'musica' | 'efeito'

export interface PedidoSom {
  modelo: string
  tipo: TipoSom
  prompt: string
  /** só música; '' = instrumental */
  letra: string
  segundos: number
  /** só música; 0 = livre */
  bpm: number
  /** só música, ex.: "Am"; '' = livre */
  tom: string
  /** emenda o fim no começo */
  repetir: boolean
  semente: number | null
  quantidade: number
  prioridade: number
}

export interface TarefaSom {
  id: string
  pedido: PedidoSom
  origem: string
  estado: 'na_fila' | 'gerando' | 'pronta' | 'erro' | 'cancelada' | 'interrompida'
  progresso: number
  etapa: string
  erro: string
  motivo: string
  criada_ms: number
  inicio_ms: number
  fim_ms: number
  placa: string
  /** som-N.wav */
  arquivos: string[]
  taxa_hz: number
  canais: number
}

export interface ModeloSom {
  id: string
  nome: string
  descricao: string
  dica: string
  musica: boolean
  efeito: boolean
  letra: boolean
  segundos_min: number
  segundos_max: number
  segundos: number
  /** quanto o motor gera a mais para emendar o fim no começo */
  sobra: number
  nivel: 'baixo' | 'medio' | 'alto' | null
  vram: number
  ram: number
  medido: boolean
  licencas: { de: string; nome: string; url: string }[]
  resumo_licenca: string
  cabe: boolean
  motivo: string
  bytes: number
  falta: number
  baixado: boolean
  baixando: boolean
  feitos: number
  total: number
  etapa: string
  erro: string
}

export interface EstadoSom {
  modelos: ModeloSom[]
  tarefas: TarefaSom[]
}

// ─── vídeo (nucleo/src/video, docs/VIDEO.md) ───

export type ModoVideo = 'texto' | 'imagem' | 'editar' | 'trocar_pessoa' | 'continuar' | 'aumentar_quadros'

/** Zero ou '' = o padrão do modelo. */
export interface PedidoVideo {
  modelo: string
  modo: ModoVideo
  positivo: string
  negativo: string
  /** o caminho neste computador; '' = sem vídeo, ou chegou em bytes de outro programa */
  video_caminho: string
  inicio_s: number
  /** do trecho de entrada (0 = até o fim) ou do vídeo a gerar */
  duracao_s: number
  /** só ao continuar: quantos segundos acrescentar */
  mais_s: number
  largura: number
  altura: number
  fps: number
  passos: number
  guia: number
  /** 0 a 1, só ao editar */
  forca: number
  semente: number | null
  /** 0 a 1 sobre o primeiro quadro do trecho; null = a maior pessoa */
  pessoa: { x: number; y: number } | null
  manter_som: boolean
  /** a pessoa declarou, neste pedido, que quem aparece é inventado ou autorizou */
  autorizado: boolean
  prioridade: number
}

export interface TarefaVideo {
  id: string
  pedido: PedidoVideo
  quadros: number
  origem: string
  estado: 'na_fila' | 'gerando' | 'pronta' | 'erro' | 'cancelada' | 'interrompida'
  progresso: number
  etapa: string
  erro: string
  motivo: string
  criada_ms: number
  inicio_ms: number
  fim_ms: number
  placa: string
  entradas: string[]
  /** video.mp4 e capa.jpg */
  arquivos: string[]
}

export interface ModeloVideo {
  id: string
  nome: string
  descricao: string
  dica: string
  modos: ModoVideo[]
  nivel: 'baixo' | 'medio' | 'alto' | null
  vram: number
  ram: number
  medido: boolean
  negativo: boolean
  passos: number
  passos_fixos: boolean
  guia: number
  largura: number
  altura: number
  multiplo: number
  area_max: number
  quadros: number
  quadros_max: number
  fps: number
  forca_padrao: number
  licencas: { de: string; nome: string; url: string }[]
  resumo_licenca: string
  cabe: boolean
  motivo: string
  baixado: boolean
}

export interface EstadoVideo {
  modelos: ModeloVideo[]
  tarefas: TarefaVideo[]
  /** o recorte de fundo (BiRefNet), que acha a pessoa a trocar, está baixado */
  recorte: boolean
  /** onde ficam as tarefas: o vídeo de cada uma é `<pasta>\<id>\video.mp4` */
  pasta: string
}

// ─── vídeo para animação (nucleo/src/movimento, docs/ANIMACAO.md) ───

export interface PedidoMovimento {
  modelo: string
  /** o caminho neste computador; '' = chegou em bytes, de outro programa */
  video: string
  inicio_s: number
  /** 0 = até o fim */
  duracao_s: number
  fps: number
  /** 0 a 1 sobre o primeiro quadro do trecho; null = a maior pessoa */
  pessoa: { x: number; y: number } | null
  no_lugar: boolean
  pes_no_chao: boolean
  /** 0 a 1 */
  suavizar: number
  repetir: boolean
  nome: string
  prioridade: number
}

export interface TarefaMovimento {
  id: string
  pedido: PedidoMovimento
  origem: string
  estado: 'na_fila' | 'gerando' | 'pronta' | 'erro' | 'cancelada' | 'interrompida'
  progresso: number
  etapa: string
  erro: string
  motivo: string
  criada_ms: number
  inicio_ms: number
  fim_ms: number
  placa: string
  quadros: number
  /** 0 a 1 */
  confianca: number
  arquivos: string[]
}

export interface ModeloMovimento {
  id: string
  nome: string
  descricao: string
  /** o que ele não faz, ou faz pior que os outros; '' = nada a dizer */
  limites: string
  /** sabe prender os pés no chão */
  prende_pes: boolean
  segundos_max: number
  nivel: 'baixo' | 'medio' | 'alto' | null
  vram: number
  ram: number
  medido: boolean
  resumo_licenca: string
  cabe: boolean
  motivo: string
  bytes: number
  baixado: boolean
  baixando: boolean
}

export interface Blender {
  caminho: string
  versao: [number, number] | null
  escolhido: boolean
}

export interface EstadoMovimento {
  modelos: ModeloMovimento[]
  tarefas: TarefaMovimento[]
  /** o primeiro é o que se usa */
  blenders: Blender[]
}

export interface InformacoesVideo {
  duracao_s: number
  largura: number
  altura: number
  fps: number
  tem_som: boolean
}

/** O que o movimento.py contou. */
export interface ResultadoBlender {
  ok: boolean
  aberto?: boolean
  saida?: string
  avisos?: string[]
  /** ossos do personagem que ficaram parados */
  sem_par?: string[]
}

// ─── baixar modelos de qualquer função (nucleo/src/baixaveis.rs) ───

export interface Baixavel {
  funcao: Funcao
  id: string
  nome: string
  descricao: string
  bytes: number
  estado: 'ausente' | 'na_fila' | 'baixando' | 'conferindo' | 'pronto' | 'erro' | 'cancelado'
  bytes_baixados: number
  erro: string
  motivo: string
  licenca: string
  licenca_url: string
  /** a versão que a pessoa aceita; '' = não pede aceite */
  versao_licenca: string
  licenca_ja_aceita: boolean
  uso_comercial: 'livre' | 'com_limite' | 'proibido' | 'desconhecido'
  /** o limite, em uma frase; '' = nenhum */
  restricao: string
  uso?: UsoLocal | null
  recomendado: boolean
  origem: 'catalogo' | 'huggingface' | 'local'
  habilidades: Habilidade[]
  /** o formato em uso, ex.: "bf16", "q8" */
  formato: string
  formatos: string[]
  /** a pessoa pausou: continua de onde parou */
  pausado: boolean
}

/** O modelo de imagem ou vídeo que ficou na memória. */
export interface Carregado {
  /** `funcao` vazia = nenhum */
  atual: { funcao: string; id: string; abrindo: boolean; etapa: string; na_placa: boolean }
  /** parado por isto, ele sai */
  minutos: number
  /** os que podem ficar carregados */
  podem: { imagem: string[]; video: string[] }
  /** os que ficam na placa ou na RAM, como a pessoa quiser */
  escolhem: { imagem: string[]; video: string[] }
}

/** Os ajustes de um modelo que não é de texto (nucleo/src/ajustes.rs). */
export interface AjusteModelo {
  pre_carregar: boolean
  fica: 'auto' | 'vram' | 'ram'
}

/** O teste de um modelo que não é de texto (nucleo/src/testar.rs). */
export type TesteDeModelo = { quando_ms: number } & (
  | { ok: false; erro: string }
  | { ok: true; coerente: boolean; resumo: string; total_s: number; /** `cpu`, `gpu:N`, o nome da placa ou vazio */ dispositivo: string; amostra: boolean }
)

export interface Testes {
  /** por `funcao:id` (os de texto, só o nome): a etapa */
  andando: Record<string, string>
  feitos: Record<string, TesteDeModelo>
}

/** O que um modelo faz, como a tela Modelos separa. */
export type Habilidade = Exclude<Funcao, 'transcricao'> | 'visao' | 'audicao' | 'video_edicao' | 'video_troca' | 'video_quadros'

export type UsoComercial = Baixavel['uso_comercial']

export interface ParteDoModelo {
  papel: string
  nome: string
  caminho: string
  bytes: number
  sha256: string
  formato: string
  do_catalogo: boolean
}

/** Um modelo que a pessoa adicionou (nucleo/src/cadastro). */
export interface Adicionado {
  id: string
  nome: string
  funcao: Funcao
  origem: 'huggingface' | 'local'
  repositorio: string
  caminho: string
  familia: string
  partes: ParteDoModelo[]
  /** os mesmos pesos noutros formatos */
  variantes: ParteDoModelo[]
  habilidades: Habilidade[]
  /** só estas o motor executa neste modelo */
  possiveis: Habilidade[]
  licenca: string
  licenca_url: string
  uso_comercial: UsoComercial
  contexto: number
  contexto_max: number
  vram: number
  ram: number
}

export interface PedidoCadastro {
  origem: 'huggingface' | 'local'
  /** dono/nome, o endereço da página, ou o caminho no disco */
  endereco: string
  /** qual dos arquivos, quando há vários */
  arquivo: string
}

export interface LeituraCadastro {
  modelo: Adicionado | null
  escolhas: { arquivo: string; formato: string; bytes: number }[]
  avisos: string[]
  /** os campos que o motor não conseguiu preencher */
  em_branco: string[]
  formatos: FormatosDoModelo | null
}

export interface AjustesCadastro {
  nome?: string
  habilidades?: Habilidade[]
  licenca?: string
  uso_comercial?: UsoComercial
  contexto?: number
}

/** Um repositório achado na busca das funções que não são de texto. */
export interface RepositorioHf {
  repositorio: string
  downloads: number
  atualizado: string
  licenca: string
  restrito: boolean
}

export interface ListaBaixaveis {
  modelos: Baixavel[]
  /** no disco onde os modelos ficam; 0 = não deu para medir */
  disco_livre: number
}

// ─── padrões por função e texto → voz (docs/VOZ.md) ───

export type Funcao = 'texto' | 'transcricao' | 'voz' | '3d' | 'imagem' | 'musica' | 'efeito' | 'movimento' | 'video'

export interface PadraoFuncao {
  funcao: Funcao
  /** um modelo ou um nível (`@automatico`, `@alto`…); '' = nenhum */
  modelo: string
  reserva: string
  online: boolean
  /** o que vale agora; '' = nenhum disponível */
  em_uso: string
}

export interface ReservaMemoria {
  margem_vram_mb: number
  margem_ram_mb: number
  /** só entra na conta com o jogo fechado */
  jogo_vram_mb: number
  jogo_ram_mb: number
  jogos: string[]
}

/** sobra = livre + do_motor − margem − jogo − outros */
export interface LadoDaConta {
  livre: number
  do_motor: number
  margem: number
  jogo: number
  outros: number
  sobra: number
}

export interface ParteConjunto {
  funcao: 'texto' | 'transcricao' | 'voz'
  /** '' = o nível de voz ainda não tem modelo: a memória fica guardada para ela */
  modelo: string
  /** o que fica gravado como principal: o modelo, ou o nível da voz */
  principal: string
  vram: number
  ram: number
  medido: boolean
  /** ainda não baixado */
  falta: boolean
  online: boolean
}

/** Texto, transcrição e voz de uma vez, com a memória somada. */
export interface Conjunto {
  id: string
  nome: string
  /** a máquina para a qual foi pensado */
  para: string
  partes: ParteConjunto[]
  vram: number
  ram: number
  /** commit = o que o Windows ainda deixa reservar */
  conta: { vram: LadoDaConta; ram: LadoDaConta; commit: number; jogo_aberto: string }
  cabe: boolean
  tabela_no_disco: boolean
  /** o que saber antes de escolher; '' = nada */
  nota: string
  ativo: boolean
}

export interface ModeloVoz {
  nome: string
  descricao: string
  online: boolean
  pronto: boolean
  /** por que não está pronto */
  motivo: string
  emocoes: boolean
  /** só nos locais */
  uso?: UsoLocal | null
}

/** Uma voz que o provedor oferece. */
export interface VozListada {
  id: string
  nome: string
  descricao: string
}

export interface ProvedorVoz {
  id: string
  nome: string
  /** de qual provedor é a chave (o Gemini usa a do Google) */
  chave_de: string
  aviso: string
  site_chaves: string
  url_padrao: string
  url_base: string
  /** mascarada; null = sem chave */
  chave: string | null
  vozes: VozListada[]
}

/** De quem a voz soa e a idade que aparenta; null = não informado. */
export interface PerfilVoz {
  genero: 'masculino' | 'feminino' | 'outros' | null
  faixa: 'adolescente' | 'jovem' | 'adulto' | 'idoso' | null
}

export interface RascunhoVoz extends PerfilVoz {
  /** '' = criar */
  id: string
  nome: string
  idioma: string
  modelo: string
  /** provedor → id da voz lá */
  online: Record<string, string>
}

/** Gravações sendo importadas para uma voz. */
export interface ImportacaoVoz {
  gravacoes: { id: number; nome: string; pessoa: string; emocao: string | null; segundos: number; avisos: string[]; texto: string }[]
  recusados: { nome: string; motivo: string }[]
  mais_recusados: number
  /** uma por emoção, com as gravações usadas em `de` */
  montagens: { emocao: string; segundos: number; de: number[]; texto: string; /** o que o Whisper ouviu, se for diferente do texto */ ouvido: string; avisos: string[] }[]
  pasta: string
}

export interface ReferenciaVoz {
  id: string
  /** o que é dito na gravação */
  transcricao: string
  /** de quem é a voz, ou de onde veio */
  origem: string
  licenca: string
  duracao_ms: number
}

export interface VozSalva extends RascunhoVoz {
  padrao: boolean
  /** emoção → gravações atuadas nela */
  referencias: Record<string, ReferenciaVoz[]>
  /** modelo → emoção → a tomada escolhida; as que faltam usam a padrão do motor */
  sementes: Record<string, Record<string, number>>
  versao: number
}

/** O motor de voz deste computador (VoxCPM2, num programa à parte). */
export interface VozLocal {
  nome: string
  nivel: 'baixo' | 'medio' | 'alto' | null
  baixado: boolean
  bytes: number
  baixando: boolean
  feitos: number
  etapa: string
  erro: string
  qualidade: 'automatico' | 'rapido' | 'qualidade'
  aberto: boolean
  abrindo: boolean
  /** o que o automático escolheu, ou a escolha à mão; null = fechado */
  em_uso: 'rapido' | 'qualidade' | null
  /** segundos para gerar um segundo de áudio, medidos; null = fechado */
  s_por_s: number | null
  /** a placa não acompanha: junta áudio antes de tocar */
  devagar: boolean
  licencas: { de: string; nome: string; url: string }[]
}

export interface EstadoVoz {
  locais: VozLocal[]
  aceito: boolean
  modelos: ModeloVoz[]
  provedores: ProvedorVoz[]
  vozes: VozSalva[]
  /** o modelo que falaria agora com a voz padrão; null = nenhum (veja `motivo`) */
  em_uso: string | null
  motivo: string
  emocoes: string[]
  intensidade_padrao: number
  max_caracteres: number
  tabela_de: string
  /** o que está em avaliação para cada nível local */
  /** há um modelo de transcrição baixado */
  transcreve: boolean
  /** pastas com áudio colado e ainda não importado; `voz` = a dona da pasta, se é a de uma */
  pendentes: { pasta: string; voz: string; arquivos: number }[]
}

export interface ChamadaFerramenta {
  chamada_id: string
  nome: string
  argumentos_json: string
}

/** Ferramenta declarada na sessão: o modelo pode pedir para chamá-la. */
export interface Ferramenta {
  nome: string
  descricao: string
  /** JSON Schema dos argumentos */
  parametros: object
}

/** A resposta do programa a uma chamada de ferramenta. */
export interface ResultadoFerramenta {
  chamada_id: string
  nome: string
  conteudo: string
}

// ─── nível 2: Escolher e o aprendizado por (modelo, tarefa) (docs/PLANO_ESCOLHER.md) ────────────

/** Como o motor explora (escolhe outra opção que não a melhor para descobrir se ela rende mais). */
export type ModoExploracao = 'auto' | 'desligada' | 'treino'

/** A chance de uma opção (0..1). */
export interface ChanceOpcao {
  nome: string
  p: number
}

/** Uma parte da recompensa, como o cliente mandou (ex.: impacto "matou_hostil", valor 3, detalhe "creeper #77"). */
export interface ParteRecompensa {
  impacto: string
  valor: number
  detalhe: string
}

/** aberta: esperando o resultado final · aprendida: virou experiência · ignorada: não executada · expirada: 10 min sem final */
export type EstadoDecisao = 'aberta' | 'aprendida' | 'ignorada' | 'expirada'

/** Uma tarefa de um modelo no menu Aprendizado (GET /api/aprendizado/tarefas). */
export interface ResumoTarefa {
  modelo: string
  tarefa: string
  experiencias: number
  recompensa_media_recente: number
  /** fração das decisões recentes que exploraram (0..1) */
  exploracao_recente: number
  ultima_atividade_unix_ms: number
  decisoes: number
  abertas: number
}

/** Um minuto da curva da recompensa média. */
export interface PontoCurva {
  instante_unix_ms: number
  recompensa_media: number
  decisoes: number
}

/** Uma decisão do Escolher, com o que voltou dela. */
export interface DecisaoRegistrada {
  decisao_id: string
  instante_unix_ms: number
  situacao: string
  /** a chance final (palpite + aprendido), da maior para a menor */
  probabilidades: ChanceOpcao[]
  /** o palpite do modelo, na mesma ordem */
  probabilidades_llm: ChanceOpcao[]
  escolhida: string
  explorou: boolean
  executada: boolean
  recompensa: number
  partes: ParteRecompensa[]
  nota: string
  estado: EstadoDecisao
  /** experiências parecidas que pesaram nesta decisão */
  experiencias: number
  ms_calculo: number
  /** false = decisão de antes de o motor gravar o porquê: "não registrado" */
  detalhe_registrado: boolean
  /** o valor aprendido de cada opção na hora da decisão; `valor` null = sem experiência parecida */
  valores: { nome: string; valor: number | null; amostras: number }[]
  /** as que mais pesaram (até 12), da maior para a menor */
  parecidas: { decisao_id: string; semelhanca: number; peso: number; escolhida: string; recompensa: number; situacao: string }[]
  parecidas_total: number
  /** o valor da escolhida nesta situação, antes e depois do resultado */
  valor_antes?: number | null
  valor_depois?: number | null
  /** os ajustes manuais que valeram ("atacar: proibida") */
  ajustes: string[]
}

export type TipoAjuste = 'somar' | 'travar' | 'forcar' | 'proibir'

export interface Ajuste {
  tipo: TipoAjuste
  valor: number
  origem: string
  instante_ms: number
}

/** O que a pessoa mudou à mão numa tarefa (GET /api/aprendizado/ajustes). */
export interface AjustesTarefa {
  opcoes: Record<string, Ajuste>
  /** teto da chance de explorar (0..1); null = sem limite */
  exploracao_max: number | null
}

export interface ColunaMatriz {
  nome: string
  vezes: number
  recompensa_media: number | null
}

export interface LinhaMatriz {
  /** a decisão que representa a linha */
  id: string
  situacao: string
  experiencias: number
  ultima_ms: number
  /** na ordem de `opcoes`; `valor` null = sem dados */
  celulas: { valor: number | null; amostras: number; experiencias: number }[]
}

/** Situação × opção com o valor aprendido (nucleo/src/aprendizado/analise.rs). */
export interface MatrizAprendizado {
  opcoes: ColunaMatriz[]
  linhas: LinhaMatriz[]
  experiencias: number
  fora: number
  sigma: number
  semelhanca_do_grupo: number
}

export interface DetalheCelula {
  situacao: string
  opcao: string
  valor: number | null
  amostras: number
  confianca: number
  experiencias: number
  origens: {
    decisao_id: string
    instante_ms: number
    situacao: string
    semelhanca: number
    peso: number
    recompensa: number
    partes: ParteRecompensa[]
    explorou: boolean
    nota: string
    contribuicao: number
  }[]
  no_tempo: { instante_ms: number; valor: number; experiencias: number }[]
}

export interface SugestaoAprendizado {
  id: string
  tipo: string
  opcao: string
  proposta: string
  motivo: string
  numeros: [string, string][]
}

export interface PontoRestauracao {
  id: string
  instante_ms: number
  /** "manual" ou por que o motor o criou */
  motivo: string
  nome: string
  experiencias: number
  ajustes: number
  bytes: number
}

/** GET /api/aprendizado/tarefa: o resumo, a curva por minuto e as últimas decisões (da mais nova para a mais antiga). */
export interface DetalheTarefa {
  resumo: ResumoTarefa | null
  curva: PontoCurva[]
  ultimas: DecisaoRegistrada[]
}

/** Uma ação possível no Escolher. */
export interface OpcaoEscolher {
  nome: string
  descricao: string
}

/** POST /api/escolher. */
export interface PedidoEscolher {
  /** vazio = o modelo padrão do motor */
  modelo?: string
  sessao_id?: string
  tarefa: string
  papel?: string
  situacao: string
  opcoes: OpcaoEscolher[]
  exploracao: ModoExploracao
}

/** A resposta do Escolher. Com `atrasada`, o pedido venceu na fila: não há cálculo nem `decisao_id`. */
export interface Escolha {
  pedido_id: string
  decisao_id: string
  escolhida: string
  explorou: boolean
  probabilidades: ChanceOpcao[]
  probabilidades_llm: ChanceOpcao[]
  experiencias: number
  ms_fila: number
  ms_calculo: number
  atrasada: boolean
  modelo: string
}

/** POST /api/aprendizado/resultado. O final traz o TOTAL da decisão; `executada = false` fecha sem aprender. */
export interface ResultadoDecisao {
  decisao_id: string
  recompensa: number
  final: boolean
  executada: boolean
  partes: ParteRecompensa[]
  nota: string
}

// ─── Comparar modelos (docs/PLANO_COMPARAR.md §5 e §6) ──────────────────────────────────────────

/** Um tipo de cenário do catálogo (GET /api/comparacao/catalogo). */
export interface TipoCatalogo {
  /** conversa · imagem · json · escolher · ferramentas · traducao · raciocinio */
  tipo: string
  titulo: string
  descricao: string
  /** quantos cenários o tipo tem (os embutidos + os extras da pasta) */
  quantidade: number
  /** quantos vieram de dados\comparacao\cenarios */
  extras: number
}

/** As respostas de um modelo (o Gemma 4 E4B) a todos os cenários, embutidas no executável: servem de base
 * sem rodar o modelo de novo. */
export interface ReferenciaComparacao {
  modelo: string
  medido_em_unix_ms: number
  maquina: MaquinaComparacao
  dispositivo: string
  precisao: string
  cenarios: number
  /** quantos dos cenários de hoje a referência ainda cobre (mesma entrada e conferências) */
  cobre: number
  /** quantos cenários existem hoje */
  total: number
}

export interface CatalogoComparacao {
  tipos: TipoCatalogo[]
  /** o modelo base sugerido (gemma-4-E4B-it) */
  base_sugerida: string
  /** a referência embutida no executável; null = não há */
  referencia?: ReferenciaComparacao | null
}

/** POST /api/comparacao/iniciar (e `config` do resultado). */
export interface PedidoComparacao {
  modelos: string[]
  base: string
  tipos: string[]
  /** cenários por tipo; 0 = todos */
  por_tipo: number
  pensar: boolean
  /** a base (se for o modelo da referência, sem raciocínio) entra com as respostas e os tempos da referência embutida */
  usar_referencia?: boolean
}

/** GET /api/comparacao/andamento. Sem rodada: `rodando = false` e o último id. */
export interface AndamentoComparacao {
  rodando: boolean
  id: string
  modelo: string
  tipo: string
  cenario: string
  feitos: number
  total: number
  inicio_unix_ms: number
  erros: string[]
}

export interface MaquinaComparacao {
  cpu: string
  placas: string[]
  ram_gb: number
}

/** Uma rodada no histórico (GET /api/comparacao/historico, da mais nova para a mais antiga). */
export interface RodadaComparacao {
  id: string
  inicio_unix_ms: number
  fim_unix_ms: number
  base: string
  modelos: string[]
  tipos: string[]
  completa: boolean
  maquina: MaquinaComparacao
}

/** Acerto, pontuação e tempos de um modelo (no geral ou num tipo). */
export interface ResumoComparacao {
  /** fração dos cenários em que TODAS as conferências passaram (0..1) */
  acerto: number
  /** média da fração de conferências que passaram (0..1) */
  pontuacao: number
  cenarios: number
  ms_total_p50: number
  ms_total_p95: number
  ttft_p50: number
  tok_s: number
}

export interface ContraBase {
  pontos: number
  ganhos: number
  perdas: number
}

export interface ResumoTipoComparacao extends ResumoComparacao {
  contra_base?: ContraBase
}

/** Uma conferência do cenário, como está no arquivo (`verificar`). */
export interface Verificacao {
  tipo: string
  valor?: string | number | boolean
  valores?: (string | number)[]
  campo?: string
  min?: number
  max?: number
  tolerancia?: number
  nome?: string
}

/** O que a conferência deu na resposta. */
export interface Conferencia {
  tipo: string
  ok: boolean
  detalhe: string
}

export interface CenarioComparado {
  id: string
  tipo: string
  titulo: string
  /** a última mensagem do usuário (ou a situação do Escolher) */
  entrada: string
  /** nome do PNG (GET /api/comparacao/imagem/{nome}); vazio = sem imagem */
  imagem: string
  verificar: Verificacao[]
  acerto: boolean
  pontuacao: number
  resposta: string
  conferencias: Conferencia[]
  ttft_ms: number
  total_ms: number
  tokens: number
  tok_s: number
  /** as ferramentas internas que o motor usou (o nome) */
  ferramentas: (string | { nome: string })[]
  erro: string
}

export interface ModeloComparado {
  modelo: string
  dispositivo: string
  precisao: string
  erro: string
  /** a base veio da referência embutida (não rodou nesta rodada): os tempos são os da máquina da medição */
  referencia?: boolean
  medido_em_unix_ms?: number
  maquina_referencia?: MaquinaComparacao
  resumo: ResumoComparacao
  por_tipo: Record<string, ResumoTipoComparacao>
  cenarios: CenarioComparado[]
}

/** O `resultado.json` inteiro (GET /api/comparacao/resultado?id=). */
export interface ResultadoComparacao {
  id: string
  versao: number
  inicio_unix_ms: number
  fim_unix_ms: number
  completa: boolean
  maquina: MaquinaComparacao
  config: PedidoComparacao
  modelos: ModeloComparado[]
}

/** Um modelo de fala → texto (Whisper, só na CPU). */
export interface ModeloFala {
  nome: string
  descricao: string
  bytes: number
  baixado: boolean
  baixando: boolean
  bytes_baixados: number
  erro: string
  carregado: boolean
  recomendado: boolean
  uso?: UsoLocal | null
}

export interface EstadoFala {
  /** esta CPU roda (precisa de AVX2) */
  disponivel: boolean
  modelos: ModeloFala[]
}
