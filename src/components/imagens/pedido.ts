// O que o formulário, a galeria e a tela de imagens dividem.
import type { ModeloImagem, ModoImagem, PedidoImagem, TarefaImagem } from '@/api/tipos'
import { num } from '@/lib/formato'

/** Uma imagem de entrada já lida: data URL e o tamanho em pixels. */
export interface Entrada {
  nome: string
  url: string
  largura: number
  altura: number
}

export const MODOS: { value: ModoImagem; label: string }[] = [
  { value: 'texto', label: 'Só texto' },
  { value: 'imagem', label: 'Partir de uma imagem' },
  { value: 'referencia', label: 'Editar ou juntar imagens' },
]

export const terminou = (t: TarefaImagem) => t.estado !== 'na_fila' && t.estado !== 'gerando'

export const fazModo = (m: ModeloImagem, modo: ModoImagem) => (modo === 'texto' ? m.texto : modo === 'imagem' ? m.forca : modo === 'referencia' && m.referencias > 0)

export function lerImagem(b: Blob, nome: string): Promise<Entrada> {
  return new Promise((ok, falha) => {
    const r = new FileReader()
    r.onerror = () => falha(new Error('leitura'))
    r.onload = () => {
      const url = String(r.result)
      const i = new Image()
      i.onload = () => ok({ nome, url, largura: i.naturalWidth, altura: i.naturalHeight })
      i.onerror = () => falha(new Error('imagem'))
      i.src = url
    }
    r.readAsDataURL(b)
  })
}

/** O tamanho com a proporção da imagem e mais ou menos a mesma área que o modelo prefere. */
export function tamanhoPara(e: Entrada, m: ModeloImagem): { largura: number; altura: number } {
  const escala = Math.sqrt((m.largura * m.altura) / (e.largura * e.altura))
  const lado = (v: number) => Math.min(2048, Math.max(256, Math.round((v * escala) / m.multiplo) * m.multiplo))
  return { largura: lado(e.largura), altura: lado(e.altura) }
}

/** O pedido em texto, para colar em outro lugar ou guardar. `n`: qual imagem do lote (muda a semente). */
export function textoDoPedido(p: PedidoImagem, nome: string, n = 0): string {
  return [
    p.positivo.trim(),
    p.negativo.trim() && `Negativo: ${p.negativo.trim()}`,
    [`Modelo: ${nome}`, `tamanho: ${p.largura}x${p.altura}`, `passos: ${p.passos}`, `guia: ${num(p.guia)}`, `semente: ${(p.semente ?? 0) + n}`, p.modo === 'imagem' && `força: ${num(p.forca, 2)}`].filter(Boolean).join(', '),
  ]
    .filter(Boolean)
    .join('\n')
}
