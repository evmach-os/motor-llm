# A mesma lanterna nos três modelos 3D

Feito em 22/12/2026, numa RTX 3080 Ti. O objeto foi modelado no Blender, para haver um original com que comparar. Todas as
peças foram pedidas com 30 mil triângulos e a mesma semente (1). É um objeto só e uma semente só: outra peça pode se sair
diferente.

## O pedido, seguindo a recomendação de cada um

![Entradas](lanterna/entradas.png)

| Modelo | Foto usada |
|---|---|
| TripoSR | de frente, na altura do objeto (esquerda) |
| TRELLIS.2 512 e 1024 | em ângulo, um pouco de cima (direita) |

## Resultado

![Os três modelos](lanterna/modelos.png)

| | TripoSR | TRELLIS.2 512 | TRELLIS.2 1024 |
|---|---|---|---|
| Tempo | 9 s | 58 s | 3 min 57 s |
| A mais na placa, no pico | 0,3 GB | 2,0 GB | 4,7 GB |
| Forma | reconhecível, com quinas moles | reta e limpa | reta e limpa, com mais detalhe |
| Barras finas | grudadas no vidro | soltas, como no original | soltas, como no original |
| Fecho da frente | um calombo | virou um losango | certo, com o pino |
| Costas | certas | repetiu o fecho da frente | certas |
| Cores | as mais próximas do original | escuras; telhado quase preto | escuras; telhado azul, vidro amarelo |
| Textura | cor por vértice, borrada | imagem, com metal e rugosidade | imagem, com metal e rugosidade |

A foto certa importa. O mesmo TripoSR, com a foto tirada de cima, entrega a peça tombada:

![TripoSR pelo ângulo da foto](lanterna/triposr-angulo.png)

## Gerar no baixo e pedir ao alto que aperfeiçoe

O `trellis-cli` tem `--refine-mesh`: mantém o volume da malha enviada e refaz a superfície e a textura no 1024, guiado pela foto.

![Refinar](lanterna/refinar.png)

| Caminho | Tempo do refino | O que mudou |
|---|---|---|
| 512, depois 1024 | 6 min 26 s | o fecho e as cores melhoraram; a forma ficou a mesma |
| TripoSR, depois 1024 | 3 min 14 s | superfície lisa, fecho certo, cores vivas; as barras continuam grudadas e abriu uma fresta na base |
| 1024 direto | 3 min 57 s | |

**Refinar não economiza tempo:** serve para manter uma forma já escolhida. Ele não conserta o volume: o que saiu errado no baixo
continua errado.

## Mais de uma foto

O `trellis-cli` aceita até 12 fotos do mesmo objeto (`--view arquivo:ângulo`). O TripoSR aceita uma. Para o teste, a lanterna
ganhou um escudo vermelho só nas costas. No 512:

![Várias fotos](lanterna/varias-fotos.png)

| Fotos | Tempo | Costas |
|---|---|---|
| 1 (frente) | 66 s | inventadas: repetiu o fecho da frente |
| 2 (frente e costas) | 67 s | escudo com a forma certa, mas preto |
| 3 (frente, direita e costas) | 79 s | escudo vermelho e no lugar, mas com seis pontas em vez de cinco |
| 4 (os quatro lados) | 91 s | **trocou frente e costas** e deformou o escudo |

Mais fotos ajudam no verso, mas não garantem fidelidade. Não testamos outras sementes, fotos de verdade nem várias fotos no 1024.

## O que a tela do motor já faz

- Os três modelos, a partir de uma foto, com dicas de como prepará-la.
- **Aperfeiçoar no alto:** botão nas peças prontas feitas no TripoSR ou no TRELLIS.2 512.
- **Mais fotos do mesmo objeto:** costas, lado direito e lado esquerdo, no TRELLIS.2.

Os testes acima foram feitos direto no `trellis-cli`, antes de as duas opções entrarem na tela.
