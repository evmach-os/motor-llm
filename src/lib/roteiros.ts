// O guia de gravação e o roteiro de cada emoção (o mesmo de docs/VOZ.md). Fala do dia a dia, 8 a 11 segundos.

export const GUIA = [
  'Celular ou microfone a uns 20 cm da boca, num quarto silencioso e sem eco. Sem música e sem filtro.',
  'De 8 a 11 segundos por emoção (no mínimo 5): duas ou três frases diferentes (não repita a mesma), sempre na mesma distância e no mesmo volume.',
  'Atue de verdade, como numa conversa. A voz vai copiar o jeito que você falar.',
  'Uma pessoa só. Prefira WAV em 44,1 ou 48 kHz.',
]

export const ROTEIROS: Record<string, string> = {
  neutra: 'Eu passei no mercado antes de vir pra cá. Você prefere café ou chá? Se quiser, a gente come alguma coisa e depois resolve o resto.',
  alegre: 'Você não vai acreditar, deu tudo certo! Eles gostaram tanto que já chamaram a gente de novo. Vamos comemorar hoje, eu faço questão!',
  sussurro: 'Fala baixo, que eles estão dormindo aqui do lado. Pega a chave em cima da mesa e vem devagar. Lá fora eu te conto tudo.',
  raiva: 'Eu já te falei mil vezes pra não mexer nas minhas coisas! Você nunca escuta o que eu digo. Agora sai daqui e me deixa em paz!',
  medo: 'Tem alguém lá fora, eu ouvi a porta mexer. Não acende a luz, por favor. Fica aqui comigo e não faz barulho nenhum.',
  triste: 'Eu fiquei esperando até tarde, mas ninguém apareceu. Acho que eles esqueceram de mim. Tudo bem, eu só queria ter me despedido.',
  surpresa: 'Espera, como assim você já chegou? Eu achei que era só na semana que vem! Olha só pra você, nem dá pra acreditar!',
}

/** Sugestões para os campos da importação: escolher ou digitar outra coisa. */
export const LICENCAS = [
  'Minha voz',
  'Com autorização da pessoa que gravou',
  'CC0 (domínio público)',
  'CC BY 4.0 (exige crédito)',
  'CC BY-SA 4.0 (exige crédito)',
  'CC BY-NC 4.0 (exige crédito, sem uso comercial)',
]
export const ORIGENS = ['Gravada por mim', 'Gravada por [nome da pessoa]', 'emoUERJ, UERJ: https://zenodo.org/records/5427549']

export const PACOTES = [
  {
    nome: 'emoUERJ',
    url: 'https://zenodo.org/records/5427549',
    licenca: 'CC BY 4.0',
    resumo: '8 atores brasileiros, 4 emoções (alegria, raiva, tristeza e neutra), 377 áudios, 100 MB. Exige crédito.',
  },
]
