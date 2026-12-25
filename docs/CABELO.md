# Cabelo em tiras, para jogo

Troca um cabelo de malha cheia (o que a modelagem 3D gera) por tiras com fios transparentes e ossos para balançar, a técnica usual de cabelo em jogos.

- **Onde:** tela Modelos 3D, botão **Cabelo em tiras** na peça pronta.
- **Precisa** do Blender 4.2 ou mais novo instalado. O motor o acha sozinho e o usa sem abrir janela; se não achar, aponte o `blender.exe` na tela Animação.
- **Roda** no processador, sem IA. Nas peças de teste, levou de 8 a 15 segundos.

## O caminho todo

1. Tela **Imagens**, **Separar cabelo**: faça as duas imagens, o personagem careca e só o cabelo.
2. **Virar 3D** em cada uma.
3. Na peça do cabelo, **Cabelo em tiras**.
4. No Blender, ajuste tamanho e posição do cabelo sobre a cabeça careca e prenda o osso `Cabelo_raiz` ao osso da cabeça do personagem.
5. Leve para o jogo (abaixo).

A peça precisa ser **só o cabelo**, em pé e de frente. O motor não confere isso: de outro objeto, saem tiras sem sentido.

## As versões

| | Detalhado | Leve |
|---|---|---|
| Triângulos, no máximo | 24.000 | 5.000 |
| Camadas de tiras | 3 | 2 |
| Textura | 2048 | 1024 |
| Ossos, no máximo | 8 grupos de 4, mais a raiz | 4 grupos de 3, mais a raiz |
| Para | personagem visto de perto | figurantes, computadores fracos |

Cabelo que não passa muito do queixo sai com um osso só, preso à cabeça.

## O que sai

- `modelo.glb` e `cabelo.fbx`: a malha, o esqueleto e as texturas.
- `textura-cor.png`: a cor, com os fios na transparência (alfa). `textura-normal.png`: o relevo dos fios.

## Como funciona

O script [`recursos/blender/cabelo.py`](../recursos/blender/cabelo.py) (GPL-3.0-or-later) separa a parte de fora da peça, acha a direção dos fios
pelos sulcos da malha (a gravidade só diz para que lado eles caem) e segue essa direção da raiz à ponta até cobrir tudo. Cada caminho vira uma tira.
Uma camada fechada por baixo evita que a cabeça apareça. Também roda sozinho:

```
blender -b --factory-startup -P cabelo.py -- --glb cabelo.glb --pasta saida --detalhe leve
```

## Levar para o jogo

Esta parte é feita fora do motor e **ainda não foi testada nos jogos**.

- **The Witcher 3:** importe o `.fbx` pelo REDkit e use um material de cabelo do jogo com as texturas.
- **Skyrim SE:** converta para NIF, com as texturas em DDS. Os ossos `Mecha_*` são os que o HDT-SMP pode simular; o XML da física é escrito à parte.

## Limites

- **Trança, coque e cacho fechado** costumam precisar de retoque: o caminho dos fios passa por baixo de outros e não dá para seguir.
- **Mechas de cores diferentes** se perdem: a cor varia da raiz à ponta, igual em todas as tiras.
- **Fios de verdade (HairWorks)** não são gerados.
- Testado com cabelos feitos por programa (liso, ondulado e curto). Falta testar com peças geradas de foto.
