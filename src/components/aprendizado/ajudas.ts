// Os textos de ajuda do nível 2 (Escolher) que aparecem em mais de uma tela: o menu Aprendizado e o modo
// Escolher da Conversa explicam os mesmos números do mesmo jeito.
import type { AjudaProps } from '@/components/ajuda'

export const AJUDA_MENU: AjudaProps = {
  titulo: 'Aprendizado',
  paraQueServe:
    'O nível 2 do motor (Escolher) escolhe uma ação numa lista — atacar, fugir, negociar… — sem escrever texto. Depois, o cliente (o jogo, pelo modbridge) diz como foi: uma recompensa positiva se deu certo, negativa se deu errado. O motor guarda essas experiências por modelo e por tarefa e passa a corrigir o palpite do modelo com elas. Este menu mostra o que cada tarefa já aprendeu.',
  comoConfigurar:
    'Não há o que ligar: as tarefas aparecem sozinhas quando o jogo (ou o modo Escolher da Conversa) pede escolhas e manda os resultados. Aqui você acompanha, zera, exporta e importa o aprendizado de cada tarefa.',
  exemplo:
    'O guarda do castelo começa atacando tudo o que se aproxima, porque é o que o modelo acha mais provável. Depois de algumas recompensas negativas por atacar mensageiros, a tarefa "guarda/portão" passa a negociar com eles — sem mudar nada no modelo.',
  atencao: 'O modelo em si nunca é alterado: o aprendizado é uma camada por cima dele, guardada em dados\\aprendizado.',
}

export const AJUDA_PALPITE_FINAL: AjudaProps = {
  titulo: 'Palpite do modelo × final',
  paraQueServe:
    'Cada opção tem duas barras. A cinza é o palpite do modelo: a chance que ele dá à opção só lendo a situação. A azul é a chance final, depois da correção aprendida com as recompensas. Onde as duas diferem, foi a experiência que mudou a escolha.',
  comoConfigurar:
    'Não se configura. A correção cresce com as experiências parecidas e tem limite, para o aprendizado não atropelar o modelo de uma vez. Opção nova começa só com o palpite.',
  exemplo:
    'O guarda vê um creeper: o modelo dá 60% para atacar. Depois de várias explosões (recompensa negativa), a final de atacar cai para 15% e a de fugir sobe.',
}

export const AJUDA_EXPERIENCIAS: AjudaProps = {
  titulo: 'Experiências',
  paraQueServe:
    'Experiência é uma decisão que voltou com o resultado final e foi executada: é delas que a tarefa aprende. As "parecidas" são as da mesma tarefa em situações que o modelo entende como parecidas com a de agora — só elas pesam na escolha.',
  comoConfigurar:
    'Não se configura: crescem com os resultados que o cliente manda (até 20 mil por tarefa). Para recomeçar, use Zerar; para levar a outro PC, Exportar e Importar.',
  exemplo: 'Com 0 parecidas, a escolha é só o palpite do modelo; com 30, o que deu certo em situações parecidas pesa bastante.',
  atencao:
    'O "parecido" vem do texto da situação e do papel. Mudar o jeito de escrever a situação faz as experiências antigas pesarem menos, e o aprendizado recomeça aos poucos.',
}

export const AJUDA_EXPLORACAO: AjudaProps = {
  titulo: 'Exploração',
  paraQueServe:
    'De vez em quando o motor escolhe uma opção que não é a melhor, para descobrir se ela rende mais. Sem isso, uma ação que o modelo subestima nunca seria testada. A decisão aparece marcada com "explorou", e a porcentagem é quantas das decisões recentes exploraram.',
  comoConfigurar:
    'Quem decide é o cliente, em cada pedido. Automática: cai com a experiência (até 20% no começo, 2% com bastante), só entre opções com pelo menos 10% de chance. Treino: 3× mais, inclusive opções com 3%. Desligada: nunca (para perigo crítico).',
  exemplo: 'Numa tarefa nova, cerca de 1 em cada 5 decisões explora; com muitas experiências parecidas, cerca de 1 em 50.',
  atencao: 'Exploração alta numa tarefa com muita experiência costuma indicar que o cliente está pedindo "treino".',
}

export const AJUDA_RECOMPENSA_MEDIA: AjudaProps = {
  titulo: 'Recompensa média recente',
  paraQueServe:
    'A média das recompensas finais das decisões recentes da tarefa. Positiva: as escolhas estão dando certo. Negativa: dando errado. Zero: nada aconteceu.',
  comoConfigurar:
    'Quem dá a recompensa é o cliente, pelas tabelas de impacto dele (o modbridge soma as partes: matou um hostil +3, levou dano −1…). No modo Escolher da Conversa você dá na mão.',
  exemplo: 'Depois de aprender que, ali, a água cura, a média sobe de −0,5 para +0,8 em poucos minutos.',
}

export const AJUDA_ABERTAS: AjudaProps = {
  titulo: 'Decisões abertas',
  paraQueServe:
    'Decisões que já foram tomadas mas ainda esperam o resultado final do cliente. Só viram experiência quando ele chega.',
  comoConfigurar: 'Não se configura. Sem resultado final em 10 minutos, a decisão expira e fecha sem aprender.',
  exemplo: 'O NPC escolheu fugir e ainda está correndo: a decisão fica aberta até o jogo dizer como terminou.',
  atencao: 'Muitas abertas por muito tempo indicam que o cliente não está mandando o resultado final.',
}

export const AJUDA_CURVA: AjudaProps = {
  titulo: 'Curva da recompensa',
  paraQueServe:
    'A recompensa média de cada minuto em que houve decisões aprendidas. Barras para cima: deu certo; para baixo da linha do zero: deu errado. Se a tarefa está aprendendo, as barras sobem com o tempo.',
  comoConfigurar: 'Não se configura. Passe o mouse numa barra para ver o minuto, a média e quantas decisões entraram nela.',
  exemplo: 'Na regra "aqui, água cura": os primeiros minutos ficam abaixo do zero; depois de algumas rodadas, a curva passa para cima.',
}

export const AJUDA_ESTADO: AjudaProps = {
  titulo: 'Estado da decisão',
  paraQueServe: 'Em que pé está cada decisão.',
  comoConfigurar:
    'Aberta: esperando o resultado final. Aprendida: voltou com o final e virou experiência. Ignorada: o cliente disse que não executou (não aprende). Expirada: 10 minutos sem resultado final (não aprende).',
  exemplo: 'O jogo cancelou a ação porque o NPC morreu antes: manda "não executada" e a decisão fica ignorada.',
}

export const AJUDA_ZERAR: AjudaProps = {
  titulo: 'Zerar a tarefa',
  paraQueServe: 'Apaga tudo o que a tarefa aprendeu neste modelo: as experiências e o registro das decisões.',
  comoConfigurar: 'Clique em Zerar e confirme. As próximas escolhas voltam a ser o palpite do modelo; os ajustes manuais continuam valendo (tire na aba Ajustes).',
  exemplo: 'Você mudou as regras do jogo (a água não cura mais) e quer que o NPC esqueça o que aprendeu.',
  atencao: 'O motor cria um ponto de restauração antes, logo abaixo; dos automáticos ficam os 10 mais novos. Para guardar por mais tempo, crie um ponto ou use Exportar.',
}

export const AJUDA_EXPORTAR: AjudaProps = {
  titulo: 'Exportar a tarefa',
  paraQueServe: 'Grava tudo o que a tarefa aprendeu neste modelo num arquivo só, para guardar uma cópia ou levar a outro PC.',
  comoConfigurar: 'Clique em Exportar. O arquivo vai para dados\\exportacoes, ao lado do programa; o botão "Abrir a pasta" mostra onde ficou.',
  exemplo: 'Antes de zerar, exporte; se o NPC piorar, importe de volta o arquivo.',
  atencao: 'O arquivo só serve para o MESMO modelo: as experiências são guardadas no jeito de "ver" dele.',
}

export const AJUDA_IMPORTAR: AjudaProps = {
  titulo: 'Importar para a tarefa',
  paraQueServe: 'Troca o aprendizado desta tarefa pelo de um arquivo exportado antes (deste PC ou de outro).',
  comoConfigurar: 'Clique em Importar, escolha o arquivo e confirme. Só vale arquivo exportado do mesmo modelo; senão o motor recusa e explica.',
  exemplo: 'Você treinou o guarda num PC e quer o mesmo comportamento no PC do servidor do jogo.',
  atencao: 'Substitui tudo o que a tarefa tinha aprendido aqui. O motor cria um ponto de restauração antes.',
}

export const AJUDA_PASTA: AjudaProps = {
  titulo: 'Pasta do aprendizado',
  paraQueServe: 'Abre no Explorador a pasta onde o motor guarda o aprendizado: uma pasta por modelo, com uma por tarefa dentro.',
  comoConfigurar: 'Clique para abrir. Não mexa nos arquivos com o programa aberto; para copiar ou levar a outro PC, prefira Exportar e Importar.',
  exemplo: 'dados\\aprendizado\\gemma-4-e4b-it\\guarda\\portao\\',
}

export const AJUDA_VALOR: AjudaProps = {
  titulo: 'Valor aprendido',
  paraQueServe:
    'Quanto a experiência diz a favor (+) ou contra (−) uma opção numa situação. Não é um peso treinado: o motor não guarda pesos. A cada decisão ele procura as experiências parecidas e faz a conta na hora.',
  comoConfigurar:
    'Valor = 2 × a recompensa média das experiências parecidas ÷ o desvio-padrão das recompensas da tarefa, limitado a ±6. Quanto mais parecida a situação, mais a experiência pesa (semelhança elevada à quarta). Zero = nem bom nem ruim.',
  exemplo: 'Atacar perto da água rendeu −3 em média, com desvio 2: o valor é −3. Com 9 experiências parecidas, ele responde por 75% da nota (9 ÷ 12); o palpite do modelo, pelos outros 25%.',
  atencao: '“Sem dados” é diferente de zero: a opção nunca foi tentada em situação parecida, e a nota dela é só o palpite do modelo.',
}

export const AJUDA_AJUSTES: AjudaProps = {
  titulo: 'Ajustes manuais',
  paraQueServe: 'Corrigir o motor à mão: dar um empurrão numa opção, fixar a nota dela, obrigar ou proibir a escolha, ou limitar a exploração.',
  comoConfigurar:
    'Somar: +2 deixa a opção bem mais provável, −2 bem menos, e o aprendizado segue por baixo. Travar: a nota passa a ser aquele valor (0 = igual à favorita do modelo). Forçar e proibir valem sempre que a opção estiver na lista.',
  exemplo: 'O parceiro insiste em fugir? Some −1,5 a “fugir” e veja a aba Agora. Não gostou: “voltar ao aprendido” devolve o valor de antes.',
  atencao: 'Vale em todas as situações da tarefa, para todos os programas. Não dá para proibir todas as opções de uma lista; se o programa mandar só proibidas, a proibição não é aplicada naquela decisão, e ela registra isso.',
}

export const AJUDA_SUGESTOES: AjudaProps = {
  titulo: 'Sugestões do motor',
  paraQueServe: 'Apontar o que os números gravados mostram e que talvez mereça um ajuste seu.',
  comoConfigurar: 'Leia o motivo e os números. Aceitar cria um ajuste manual (aba Ajustes), que dá para tirar; recusar esconde a sugestão até haver pelo menos 20 experiências novas sobre o mesmo assunto.',
  exemplo: '“atacar” foi escolhida 40 vezes, com recompensa média −2,1 e 95% das últimas negativas: o motor sugere somar −2 à nota dela.',
  atencao: 'São contas simples sobre as experiências, sem modelo de linguagem: não sabem por que algo deu errado. Você decide.',
}
