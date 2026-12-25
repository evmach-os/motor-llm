// As abas da tela Modelos: o que cada uma mostra e quais funções do motor entram nela.
import type { Baixavel, Funcao, Habilidade, UsoComercial } from '@/api/tipos'

export const ABAS = ['texto', 'visao', 'audicao', 'imagem', 'audio', '3d', 'video', 'animacao'] as const
export type Aba = (typeof ABAS)[number]

export const NOME_FUNCAO: Record<Funcao, string> = {
  texto: 'Texto',
  transcricao: 'Fala para texto',
  voz: 'Voz',
  '3d': 'Modelagem 3D',
  imagem: 'Imagem',
  musica: 'Música',
  efeito: 'Efeitos sonoros',
  video: 'Vídeo',
  movimento: 'Animação',
}

export const NOME_HABILIDADE: Record<Habilidade, string> = {
  texto: 'texto',
  visao: 'visão',
  audicao: 'audição',
  voz: 'voz',
  '3d': '3D',
  imagem: 'imagem',
  musica: 'música',
  efeito: 'efeito sonoro',
  video: 'vídeo',
  movimento: 'animação',
  video_edicao: 'editar vídeo',
  video_troca: 'trocar a pessoa do vídeo',
  video_quadros: 'aumentar os quadros do vídeo',
}

/** `funcoes`: de quem é o padrão mostrado; `habilidades`: um modelo com qualquer uma delas aparece aqui. */
export const TEXTO_ABA: Record<Aba, { nome: string; explica: string; funcoes: Funcao[]; habilidades: Habilidade[] }> = {
  texto: { nome: 'Texto', explica: 'Conversam, escrevem, traduzem e decidem.', funcoes: ['texto'], habilidades: ['texto'] },
  visao: { nome: 'Visão', explica: 'Entendem uma imagem ou os quadros de um vídeo. São modelos de texto que também veem.', funcoes: ['texto'], habilidades: ['visao'] },
  audicao: { nome: 'Audição', explica: 'Transformam em texto o que se fala no microfone ou no jogo.', funcoes: ['transcricao'], habilidades: ['audicao'] },
  imagem: { nome: 'Imagem', explica: 'Criam ou mudam imagens.', funcoes: ['imagem'], habilidades: ['imagem'] },
  audio: { nome: 'Áudio', explica: 'Falam, compõem música e fazem efeitos sonoros.', funcoes: ['voz', 'musica', 'efeito'], habilidades: ['voz', 'musica', 'efeito'] },
  '3d': { nome: 'Modelagem 3D', explica: 'Transformam uma imagem num modelo 3D.', funcoes: ['3d'], habilidades: ['3d'] },
  video: { nome: 'Vídeo', explica: 'Criam ou mudam vídeos.', funcoes: ['video'], habilidades: ['video', 'video_edicao', 'video_troca', 'video_quadros'] },
  animacao: { nome: 'Animação', explica: 'Tiram o movimento de uma pessoa num vídeo e o levam para um personagem.', funcoes: ['movimento'], habilidades: ['movimento'] },
}

export const USO_COMERCIAL: Record<UsoComercial, { texto: string; classe: string }> = {
  livre: { texto: 'uso comercial livre', classe: 'border-success/30 bg-success-muted text-success' },
  com_limite: { texto: 'uso comercial com limite', classe: 'border-warning text-warning' },
  proibido: { texto: 'uso comercial proibido', classe: 'border-destructive/40 text-destructive' },
  desconhecido: { texto: 'licença a conferir', classe: 'border-warning text-warning' },
}

/** O nome de um formato, para a pessoa. */
export const NOME_FORMATO: Record<string, string> = { original: 'bf16', bf16: 'bf16', f16: 'f16', f32: 'f32', q8: 'Q8', q6: 'Q6 (experimental)', q5: 'Q5', q4: 'Q4' }

export const nomeDoFormato = (f: string) => NOME_FORMATO[f] ?? f

export const chaveDe = (b: Pick<Baixavel, 'funcao' | 'id'>) => `${b.funcao}/${b.id}`

/** O motor ainda roda estes, mas não os sugere a quem não tem: só aparecem baixados, no meio do download ou em uso. */
const FORA_DAS_SUGESTOES = ['pony-v6-xl']

export const sugerido = (id: string) => !FORA_DAS_SUGESTOES.includes(id)

export const andando = (b: Baixavel) => ['na_fila', 'baixando', 'conferindo'].includes(b.estado)

/** Baixando, na fila, ou parado no meio: aparece em "Baixando agora". */
export const noMeio = (b: Baixavel) => b.estado !== 'pronto' && (andando(b) || b.pausado || (b.origem !== 'local' && ['erro', 'cancelado'].includes(b.estado)))
