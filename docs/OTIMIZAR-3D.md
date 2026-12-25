# Otimizar para jogo

Pega um modelo 3D pronto e faz outro, igual aos olhos, com muito menos triângulos. O original não muda.

- **Onde:** tela Modelos 3D, botão **Otimizar para jogo** na peça, ou a aba de mesmo nome para um `.glb` seu.
- **Roda** no processador deste computador, sem IA e sem baixar nada. Na espada abaixo, até um minuto por versão; com 99,9%, de 2 a 3 minutos.

## Como funciona

1. **Reduz a malha**, guardando o contorno e as quinas.
2. **Grava o detalhe nas texturas**: o relevo que saiu da malha vira um mapa de relevo (*normal map*), e a cor, o metal e a rugosidade são
   refeitos para a malha nova.
3. **Confere e ajusta**: compara com o original e repete, até achar a menor malha que ainda passa na nota pedida.

## A nota

O motor fotografa as duas peças de 26 ângulos, com a mesma luz e do tamanho em que o objeto aparece no uso escolhido, e compara:

| Medida | O que diz |
|---|---|
| **Igual à original** | quanto a imagem ficou igual: cor, brilho e sombra. É esta que decide |
| **Contorno** | quanto a silhueta ficou igual |
| **O que mais saiu do lugar** | a maior distância entre as duas superfícies, em relação ao tamanho do objeto |

A nota é do motor, com uma luz própria. No jogo ou no Blender a luz é outra: por isso a tela mostra as duas lado a lado, girando juntas.

## Os usos

| Uso | Para quê | Tamanho na tela | Textura, no máximo |
|---|---|---|---|
| **Perto** | arma na mão, item examinado | 960 px | 2048 |
| **Normal** | objetos do cenário | 480 px | 1024 |
| **Longe** | muitos ao fundo | 120 px | 512 |

## Medido numa espada do TRELLIS.2

O original tem 293.512 triângulos, texturas de 2048 e 19,9 MB.

| Pedido | Triângulos | Vezes menos | Igual | Arquivo |
|---|---|---|---|---|
| Perto, 99,5% | 10.150 | 29 | 99,57% | 5,3 MB |
| Normal, 99,5% | 5.350 | 55 | 99,50% | 2,0 MB |
| Longe, 99,5% | 3.382 | 87 | 99,51% | 0,7 MB |
| Normal, 99,9% | 29.008 | 10 | 99,90% | 2,8 MB |
| Perto, 99,9% | 59.749 (no teto) | 5 | 99,86%, não alcançou | 7,2 MB |

![A original, perto e normal, num close do Blender](imagens/otimizar-espada.jpg)

O close acima é bem mais perto do que o jogo mostra. Nele, a versão **Perto** tem riscos finos em algumas quinas, e a **Normal** já mostra
marcas no pomo e no rebite.

**Por que o padrão é 99,5%:** os 99,9% custam de 5 a 6 vezes mais triângulos por uma diferença difícil de ver, e na versão Perto nem o teto de
60 mil chega lá. Eles continuam na lista, para uma peça especial.

## Limites

- Só objetos **parados e opacos**. Com esqueleto, animação, deformação ou transparência, a tarefa termina dizendo o motivo.
- Vários materiais viram um só, com uma textura só.
- O resultado tem no máximo 60 mil triângulos (ou três quartos do original, o que for menor). Se nem assim chegar na nota, entrega esse
  e avisa.
- Cada versão guarda também uma cópia do original, para a comparação. Apagar a tarefa apaga as duas.

## Para quem programa

- `malha/` faz tudo (`malha::otimizar`), com meshoptimizer, xatlas e MikkTSpace.
- Painel: `POST /api/3d/tarefas/{id}/otimizar {uso, semelhanca}`, ou `POST /api/3d/tarefas` com `tipo: "otimizar"` e a `malha`.
- Contrato: `Otimizar3d`, `Tarefa3d.pode_otimizar` e `Tarefa3d.otimizacao`.
- Medir um arquivo sem abrir o motor:
  `cargo run --release -p malha --example otimizar -- modelo.glb saida.glb perto 99.5`
