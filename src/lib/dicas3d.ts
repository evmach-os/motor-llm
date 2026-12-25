// As dicas da tela 3D (o mesmo de docs/3D.md). Os modelos locais partem de imagem: para eles, a dica é a imagem.
import type { Tipo3d } from '@/api/tipos'

/** Prompt para pedir a uma IA de imagens a foto de entrada. O trecho entre colchetes é o que muda. */
export const imagemPara = (deFrente: boolean) =>
  `[uma lanterna medieval de ferro com vidro âmbar e telhado verde], um objeto só, inteiro e centralizado, ${
    deFrente ? 'visto exatamente de frente, na altura do objeto' : 'visto em ângulo de três quartos, um pouco de cima, mostrando a frente, um lado e o topo'
  }, fundo branco liso, luz suave e uniforme, sem sombra no chão, sem texto, sem pessoas, render 3D nítido`

export const EXEMPLOS: Record<'texto' | 'textura', string[]> = {
  texto: [
    'Baú medieval de madeira escura, cintas de ferro com rebites, fechadura de latão na frente, tampa arredondada, estilo low-poly para jogo',
    'Lanterna de fantasia hexagonal, armação de ferro, vidro âmbar, telhado de cobre esverdeado, argola de couro no topo, estilo estilizado',
    'Machado de guerra de uma lâmina, aço gasto com entalhes, cabo de carvalho enrolado em couro, estilo realista',
  ],
  textura: ['Madeira de carvalho envelhecida, ferragens de ferro com ferrugem nas bordas, latão polido na fechadura', 'Pedra cinza com musgo nas frestas, superfície áspera e fosca'],
}

const IMAGEM = [
  'Um objeto só, inteiro na foto e ocupando quase todo o quadro. Nada cortado nem tampado.',
  'Fundo transparente (PNG) ou liso, com cor diferente da do objeto.',
  'Luz suave e uniforme: sombra e reflexo fortes viram parte da cor da peça.',
  'O que não aparece na foto é inventado pelo modelo, como as costas do objeto.',
]

/** `semTextura` = o modelo local que só pinta a malha (TripoSR). */
export function dicas(tipo: Tipo3d, local: boolean, semTextura: boolean, variasFotos: boolean): string[] {
  if (tipo === 'texto')
    return [
      'Escreva nesta ordem: o objeto, a forma, os materiais e cores, os detalhes e o estilo.',
      'Peça uma coisa só. Cena, chão, personagem segurando o item ou vários objetos saem misturados.',
      'Seja concreto: "cabo de carvalho enrolado em couro" funciona melhor que "bonito e detalhado".',
      'Diga o que quer, não o que não quer: "sem ferrugem" pode acabar trazendo ferrugem.',
      'Mude uma coisa por vez e gere primeiro sem "qualidade alta", que custa menos.',
    ]
  if (tipo === 'textura')
    return [
      local ? 'A imagem manda na pintura: use uma foto do mesmo objeto, ou de um bem parecido, com os materiais que você quer.' : 'Com imagem, ela vence o texto. Sem imagem, descreva cada material e onde ele fica.',
      'Fale do material e do estado dele (polido, gasto, enferrujado), não da forma: a forma vem do seu modelo.',
      ...(local ? ['A malha é refeita: guarde o arquivo original.'] : []),
    ]
  if (local && semTextura) return ['Foto exatamente de frente, na altura do objeto. Com foto de cima, a peça sai tombada.', ...IMAGEM, 'Formas cheias e simples saem melhor. Barras finas e grades tendem a grudar no que está atrás.']
  if (variasFotos)
    return [
      'Cada foto reta, na altura do objeto: frente, lado e costas, girando 90 graus de uma para a outra.',
      'O mesmo objeto em todas, com o mesmo tamanho no quadro, a mesma luz e o mesmo fundo.',
      ...IMAGEM.slice(0, 3),
      'Três fotos (frente, um lado e costas) foi o que deu melhor resultado. Mesmo assim, o detalhe das costas pode sair um pouco diferente.',
    ]
  return ['Foto em ângulo de três quartos, um pouco de cima: mostra a frente, um lado e o topo.', ...IMAGEM, ...(local ? ['Quanto maior e mais nítida a foto, melhor: o ideal é a partir de 1024 × 1024.'] : [])]
}
