// Os textos de ajuda da tela Comparar: cada controle e cada número que precisa de explicação tem o seu.
import type { AjudaProps } from '@/components/ajuda'

export const AJUDA_MENU: AjudaProps = {
  titulo: 'Comparar modelos',
  paraQueServe:
    'Mede, com os mesmos cenários, como cada modelo se sai no que o projeto usa: conversa de NPC em português, imagem, JSON, Escolher, ferramentas, tradução e raciocínio. O Gemma 4 E4B é a base: os outros aparecem como diferença para ele.',
  comoConfigurar:
    'Escolha os modelos, a base e os tipos e clique em Comparar. Cada cenário tem a resposta esperada e o motor confere sozinho (sem um modelo juiz), então o resultado se repete em qualquer máquina.',
  exemplo:
    'Para saber se o S5-nano serve no lugar do E4B nos NPCs: compare os dois e veja, por tipo, quantos pontos ele fica acima ou abaixo da base e quanto tempo leva.',
  atencao: 'Os tempos são desta máquina. Para decidir pelo PC final, rode a mesma comparação lá e traga o resultado.json.',
}

export const AJUDA_MODELOS: AjudaProps = {
  titulo: 'Modelos',
  paraQueServe: 'Quais modelos respondem aos cenários. Todos respondem aos mesmos cenários, com temperatura 0, um de cada vez.',
  comoConfigurar:
    'Marque os modelos baixados que quer comparar (a base entra sempre). Os que não estão no disco aparecem desabilitados: baixe-os na tela Modelos.',
  exemplo: 'Base E4B + E2B + S5-nano: três modelos × 350 cenários = 1.050 respostas.',
  atencao: 'Cada modelo a mais soma o tempo inteiro de uma rodada. Um modelo que não estava carregado sai da memória ao terminar a parte dele.',
}

export const AJUDA_BASE: AjudaProps = {
  titulo: 'Base',
  paraQueServe:
    'O modelo de referência. Nos cartões, nos gráficos e na tabela, cada outro modelo aparece como diferença para a base — em pontos de acerto e em cenários ganhos e perdidos.',
  comoConfigurar: 'Deixe o Gemma 4 E4B (o que o projeto usa hoje). Ele roda primeiro e entra sempre na comparação.',
  exemplo: 'Com a base em 82% de acerto em conversa e o E2B em 76%, o E2B fica −6 pontos nesse tipo.',
}

export const AJUDA_TIPOS: AjudaProps = {
  titulo: 'Tipos de cenário',
  paraQueServe:
    'Os 7 usos do projeto. Conversa: fala de NPC em português, sem sair do papel. Imagem: pergunta sobre uma imagem sintética (número, cor ou texto). JSON: decisão no formato de um esquema. Escolher: tática pelo nível 2. Ferramentas: conta e data pela calculadora e pelo calendário. Tradução: PT↔EN de frases de jogo. Raciocínio: lógica curta com resposta única.',
  comoConfigurar:
    'Marque os tipos que interessam. O número ao lado é quantos cenários o tipo tem; cenários extras podem ser postos em dados\\comparacao\\cenarios\\*.json, sem recompilar, e aparecem aqui como “da pasta”.',
  exemplo: 'Para decidir só o modelo dos NPCs falantes: marque conversa, tradução e imagem.',
}

export const AJUDA_POR_TIPO: AjudaProps = {
  titulo: 'Quantos por tipo',
  paraQueServe: 'Limita a rodada aos primeiros cenários de cada tipo, para uma olhada rápida antes da rodada inteira.',
  comoConfigurar: 'Todos para a comparação de verdade; 10 ou 20 para conferir rápido se um modelo novo responde direito.',
  exemplo: '10 por tipo × 7 tipos = 70 cenários por modelo, em vez de 350.',
  atencao: 'Com poucos cenários a diferença entre modelos oscila muito: um cenário a mais certo muda 10 pontos. Para decidir, use todos.',
}

export const AJUDA_PENSAR: AjudaProps = {
  titulo: 'Permitir raciocínio',
  paraQueServe: 'Deixa os modelos que sabem “pensar antes de responder” fazerem isso nos cenários (o modo pensar).',
  comoConfigurar: 'Desmarcado é o uso normal do jogo (resposta direta). Marque para medir quanto o raciocínio melhora o acerto — e quanto custa de tempo.',
  exemplo: 'Em raciocínio, um modelo pode subir de 60% para 80%, mas levar 5× mais tempo por resposta.',
  atencao: 'Modelos que não pensam ignoram a opção. Com ela, a rodada demora bem mais.',
}

export const AJUDA_ACERTO: AjudaProps = {
  titulo: 'Acerto × pontuação',
  paraQueServe:
    'Cada cenário tem uma ou mais conferências (idioma, número, campo do JSON, ferramenta usada…). Acerto: a fração dos cenários em que TODAS passaram. Pontuação: a média, de 0 a 1, da fração das conferências que passaram — mostra os “quase”.',
  comoConfigurar: 'Não se configura: sai da conferência automática das respostas.',
  exemplo: 'Um cenário com 4 conferências em que 3 passaram conta 0 no acerto e 0,75 na pontuação.',
}

export const AJUDA_CONTRA_BASE: AjudaProps = {
  titulo: 'Contra a base',
  paraQueServe:
    'Quanto o modelo fica acima ou abaixo da base. Pontos: a diferença do acerto (modelo − base) em pontos percentuais. Ganhos: cenários que o modelo acertou e a base errou. Perdas: os que a base acertou e o modelo errou.',
  comoConfigurar: 'Não se configura. Na lista de cenários, o filtro “só os que perdeu para a base” mostra exatamente as perdas.',
  exemplo: 'Base 80%, modelo 74%: −6 pontos. Com 5 ganhos e 26 perdas, o modelo perde mais do que ganha.',
}

export const AJUDA_P95: AjudaProps = {
  titulo: 'p95 da resposta completa',
  paraQueServe:
    'O tempo do pedido até a resposta inteira (1º token, geração e, nos cenários de ferramenta, as rodadas da ferramenta) que 95% dos cenários não passaram. Mostra o “pior caso comum”, que é o que o jogador sente — a média esconde as respostas lentas.',
  comoConfigurar: 'Não se configura. É da máquina em que a rodada rodou: compare tempos só de rodadas da mesma máquina.',
  exemplo: 'p95 de 2,1 s: 95 de cada 100 respostas chegaram em até 2,1 s; as 5 restantes demoraram mais.',
  atencao: 'Usar o app durante a rodada (conversa, outro programa na placa) deixa os tempos medidos mais lentos.',
}

export const AJUDA_TOKS: AjudaProps = {
  titulo: 'Tokens por segundo',
  paraQueServe: 'A velocidade média de geração do modelo nos cenários: quantos tokens de resposta por segundo.',
  comoConfigurar: 'Não se configura. Depende do modelo, da precisão (q8 ou original) e de onde ele roda (placa ou CPU).',
  exemplo: '60 tok/s: uma fala de 40 tokens sai em menos de um segundo depois do 1º token.',
}

export const AJUDA_HISTORICO: AjudaProps = {
  titulo: 'Rodada',
  paraQueServe: 'As rodadas guardadas neste computador, da mais nova para a mais antiga — inclusive as trazidas de outra máquina.',
  comoConfigurar:
    'Escolha a rodada para ver os resultados. Para trazer uma de outro PC, copie a pasta da rodada (dados\\comparacoes\\<id>) para dados\\comparacoes deste computador.',
  exemplo: '“20/12/2026 10:30 · 5 modelos · completa” com a máquina e os modelos embaixo.',
  atencao: 'Incompleta: a rodada foi cancelada ou o app fechou no meio. Os modelos que terminaram estão lá; os outros, não.',
}

export const AJUDA_ARQUIVO: AjudaProps = {
  titulo: 'O resultado.json',
  paraQueServe:
    'Tudo da rodada num arquivo só: a máquina (CPU, placas, RAM), a configuração e, por cenário, a resposta, cada conferência, os tempos e os tokens. É o arquivo para levar e trazer entre máquinas.',
  comoConfigurar:
    'Na máquina final: copie a pasta portable, abra o app, baixe os mesmos modelos e rode a comparação. Depois traga a pasta dados\\comparacoes\\<id> inteira e ponha em dados\\comparacoes deste computador: a rodada aparece no seletor.',
  exemplo: 'dados\\comparacoes\\cmp-2026-12-20_103000\\resultado.json',
}

export const AJUDA_PASTA: AjudaProps = {
  titulo: 'Pasta das comparações',
  paraQueServe: 'Abre no Explorador a pasta onde ficam as rodadas: uma pasta por rodada, com o resultado.json dentro.',
  comoConfigurar: 'Clique para abrir. Copie uma pasta de rodada para levar a outro PC, ou cole aqui uma trazida de lá.',
  exemplo: 'dados\\comparacoes\\cmp-2026-12-20_103000\\',
}

export const AJUDA_APAGAR: AjudaProps = {
  titulo: 'Apagar a rodada',
  paraQueServe: 'Apaga a pasta da rodada (com o resultado.json) deste computador.',
  comoConfigurar: 'Clique em Apagar e confirme.',
  exemplo: 'Uma rodada rápida de teste (10 por tipo) que não serve mais.',
  atencao: 'Não tem volta. Para guardar, copie a pasta antes (Abrir a pasta).',
}

export const AJUDA_CENARIOS: AjudaProps = {
  titulo: 'Cenários',
  paraQueServe:
    'Cada pergunta da rodada, com o que se esperava, o que o modelo respondeu e o que a base respondeu no mesmo cenário. É onde se vê POR QUE um modelo errou.',
  comoConfigurar:
    'Filtre por tipo e modelo; “só os errados” mostra os cenários em que alguma conferência falhou; “só os que perdeu para a base”, os que a base acertou e o modelo não. Clique numa linha para abrir.',
  exemplo: 'Modelo E2B, tipo JSON, só os que perdeu para a base: aparecem os cenários em que o campo “acao” veio fora da lista.',
}

export const AJUDA_CONFERENCIAS: AjudaProps = {
  titulo: 'Conferências',
  paraQueServe:
    'O que se esperava da resposta, item por item, e o que o motor achou nela. ✓ passou, ✗ não passou; ao lado, o detalhe (o idioma detectado, o número encontrado, o valor do campo…).',
  comoConfigurar: 'Vêm do arquivo do cenário (“verificar”). O texto é comparado sem acento, em minúsculas.',
  exemplo: '“traz o número 42 ✗ — achou 41”: o modelo errou a conta por um.',
}

export const AJUDA_FILTRO_MODELO: AjudaProps = {
  titulo: 'Modelo dos cenários',
  paraQueServe: 'De qual modelo são as respostas da lista. Abrindo um cenário, a resposta da base ao mesmo cenário aparece ao lado.',
  comoConfigurar: 'Escolha um dos modelos da rodada. Começa no 1º modelo depois da base.',
  exemplo: 'Modelo S5-nano: a lista mostra se ele acertou cada cenário e, na coluna “a base”, se perdeu ou ganhou dela.',
}

export const AJUDA_FILTRO_TIPO: AjudaProps = {
  titulo: 'Tipo dos cenários',
  paraQueServe: 'Mostra só os cenários de um tipo (conversa, imagem, JSON, Escolher, ferramentas, tradução, raciocínio).',
  comoConfigurar: '“Todos os tipos” volta a lista inteira.',
  exemplo: 'Tipo imagem: dá para ver, cenário a cenário, que cor ou número o modelo leu na imagem.',
}

export const AJUDA_SO_ERRADOS: AjudaProps = {
  titulo: 'Só os errados',
  paraQueServe: 'Esconde os cenários que o modelo acertou (todas as conferências passaram) e deixa só os que falharam em alguma.',
  comoConfigurar: 'Marque para ver onde o modelo erra. Junta com o filtro de tipo.',
  exemplo: 'Tipo tradução + só os errados: os cenários em que a resposta saiu no idioma errado ou sem o termo-chave.',
}

export const AJUDA_SO_PERDEU: AjudaProps = {
  titulo: 'Só os que perdeu para a base',
  paraQueServe: 'Deixa só os cenários que a base acertou e este modelo errou — as “perdas” da coluna contra a base.',
  comoConfigurar: 'Escolha um modelo que não seja a base e marque. Na base não se aplica.',
  exemplo: 'O E2B tem 26 perdas em conversa: marcando, aparecem exatamente esses 26, com as duas respostas lado a lado.',
}

export const AJUDA_USAR_REFERENCIA: AjudaProps = {
  titulo: 'Usar a referência embutida',
  paraQueServe:
    'O executável traz as respostas do Gemma 4 E4B a todos os cenários, medidas no PC de desenvolvimento. Com esta opção a base não roda de novo: entra com essas respostas e esses tempos. A rodada fica bem mais curta, e a máquina final não precisa carregar o E4B.',
  comoConfigurar:
    'Liga sozinha quando a base escolhida é o modelo da referência e o raciocínio está desligado (a referência foi medida sem raciocínio). Desligue para rodar a base ao vivo nesta máquina.',
  exemplo: 'Na máquina final, base E4B + S5-nano, todos os cenários: só o S5-nano roda — 350 respostas em vez de 700.',
  atencao:
    'O ACERTO da base é o mesmo em qualquer máquina (as mesmas respostas, com temperatura 0). Já os TEMPOS da base são os da máquina em que ela foi medida: para comparar tempo com a base, desligue e rode a base ao vivo. Cenário que a referência não cobre (mudou depois da medição) roda a base ao vivo e aparece nos erros do andamento.',
}

export const AJUDA_REFERENCIA_RESULTADO: AjudaProps = {
  titulo: 'Base da referência embutida',
  paraQueServe: 'Nesta rodada a base não rodou: as respostas e os tempos dela vieram da referência que vai dentro do executável, medida em outra máquina.',
  comoConfigurar: 'Para medir a base nesta máquina, faça uma rodada nova com “Usar a referência embutida” desmarcado.',
  exemplo: 'Acerto de 82% na referência é o mesmo que o E4B teria aqui; o p95 de 1,9 s é o da placa em que foi medido, não o desta.',
  atencao: 'Compare os TEMPOS dos outros modelos com os da base só se a máquina da referência for igual a esta. O acerto pode ser comparado sempre.',
}
