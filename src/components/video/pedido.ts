// O pedido de vídeo da tela: os modos, os valores de partida e o que ainda falta para começar.
import type { InformacoesVideo, ModeloVideo, ModoVideo, PedidoVideo, TarefaVideo } from '@/api/tipos'
import { num } from '@/lib/formato'

export const MODOS: { value: ModoVideo; label: string; ajuda: string }[] = [
  { value: 'texto', label: 'De um texto', ajuda: 'Cria um vídeo novo a partir da descrição.' },
  { value: 'imagem', label: 'De uma imagem', ajuda: 'O vídeo começa na sua imagem. Com uma segunda, ele termina nela.' },
  { value: 'continuar', label: 'Continuar um vídeo', ajuda: 'Acrescenta segundos a partir do último quadro do vídeo. O que já existe fica como está.' },
  { value: 'aumentar_quadros', label: 'Aumentar os quadros', ajuda: 'Cria os quadros que faltam e deixa o movimento liso. A duração e a cena não mudam.' },
  { value: 'editar', label: 'Mudar um vídeo', ajuda: 'Refaz o vídeo inteiro pelo texto e guarda o movimento da cena. As cores e os detalhes mudam.' },
  { value: 'trocar_pessoa', label: 'Trocar a pessoa', ajuda: 'Troca uma pessoa do vídeo pela da sua imagem. O resto do vídeo fica como estava.' },
]

/** O maior trecho de um vídeo de entrada, em segundos. */
export const trechoMax = (m: ModoVideo) => (m === 'aumentar_quadros' ? 600 : m === 'continuar' ? 120 : 60)
/** Quanto dá para acrescentar de uma vez, em segundos. */
export const MAIS_MAX = 60
export const FPS_MAX = 120
export const LADO = { min: 256, max: 1280 }

export const deVideo = (m: ModoVideo) => m !== 'texto' && m !== 'imagem'

/** Quantas imagens o modo recebe. */
export const imagensDo = (m: ModoVideo) => ({ texto: 0, imagem: 2, editar: 0, trocar_pessoa: 1, continuar: 0, aumentar_quadros: 0 })[m]

export const terminou = (t: TarefaVideo) => t.estado !== 'na_fila' && t.estado !== 'gerando'

export const segundosMax = (m: ModeloVideo, fps: number) => m.quadros_max / (fps || m.fps)

/** Zero = o padrão do modelo. A autorização nunca vem daqui: ela é dada a cada pedido. */
export function inicial(modo: ModoVideo): PedidoVideo {
  return {
    modelo: '',
    modo,
    positivo: '',
    negativo: '',
    video_caminho: '',
    inicio_s: 0,
    duracao_s: 0,
    mais_s: 0,
    largura: 0,
    altura: 0,
    fps: 0,
    passos: 0,
    guia: 0,
    forca: 0,
    semente: null,
    pessoa: null,
    manter_som: true,
    autorizado: false,
    prioridade: 0,
  }
}

/** Os quadros por segundo do resultado, quando a pessoa não escolhe: o mesmo que o motor faz. */
export function fpsPadrao(p: PedidoVideo, m: ModeloVideo, video?: InformacoesVideo): number {
  const tem = Math.round(video?.fps ?? 0)
  if (p.modo === 'aumentar_quadros') return tem < m.fps ? m.fps : FPS_MAX
  return p.modo === 'continuar' && tem >= 8 && tem <= 30 ? tem : m.fps
}

/** Onde o trecho acaba no vídeo (`duracao_s` 0 = até o fim). */
export const fimDoTrecho = (p: PedidoVideo, v: InformacoesVideo) => (p.duracao_s > 0 ? Math.min(p.inicio_s + p.duracao_s, v.duracao_s) : v.duracao_s)

export function falta(p: PedidoVideo, m: ModeloVideo | undefined, video: InformacoesVideo | undefined, imagens: number, autorizado: boolean, recorte: boolean): string {
  if (!m) return 'Nenhum modelo faz isso.'
  if (!m.baixado) return `O ${m.nome} ainda não foi baixado.`
  if (p.modo === 'trocar_pessoa' && !recorte) return 'O recorte de fundo (BiRefNet), que acha a pessoa, ainda não foi baixado.'
  if (deVideo(p.modo)) {
    if (!p.video_caminho) return 'Escolha o vídeo.'
    if (!video) return 'Espere o vídeo abrir.'
    const s = fimDoTrecho(p, video) - p.inicio_s
    const max = trechoMax(p.modo)
    if (s > max + 0.05) return `O trecho pode ter até ${max} segundos: este tem ${num(s)}.`
    const tem = Math.round(video.fps)
    if (p.modo === 'aumentar_quadros' && (p.fps || fpsPadrao(p, m, video)) <= tem) return `O vídeo já tem ${tem} quadros por segundo.`
  }
  if (p.modo === 'imagem' && !imagens) return 'Escolha a imagem do começo.'
  if (p.modo === 'trocar_pessoa' && !imagens) return 'Escolha a imagem de quem vai entrar.'
  if (p.modo !== 'trocar_pessoa' && p.modo !== 'aumentar_quadros' && !p.positivo.trim()) return 'Descreva o vídeo que você quer.'
  if (p.largura * p.altura > m.area_max) return `Este tamanho é grande demais para o ${m.nome}.`
  if (p.modo === 'trocar_pessoa' && !autorizado) return 'Falta marcar a declaração de autorização.'
  return ''
}
