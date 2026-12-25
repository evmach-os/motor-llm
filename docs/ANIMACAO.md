# Animação: do vídeo de uma pessoa para o seu personagem

> Escrito em **23/12/2026**. **Nada disto rodou ainda com os modelos de verdade nem dentro do Blender:** foi conferido só por
> compilação. As licenças foram lidas nas páginas oficiais, mas isto não é parecer jurídico.

Tudo roda neste computador: o vídeo não sai dele. O modelo padrão é livre e roda no processador; o GEM-X é opcional e pede uma placa NVIDIA.

## Usar

1. Baixe um modelo em **Modelos**.
2. Em **Animação**, escolha o vídeo e o trecho (de 0,5 s a 2 min) e, se houver mais gente, clique no meio do corpo de quem seguir.
3. **Extrair o movimento**. A prévia mostra o esqueleto; a confiança baixa avisa que a pessoa apareceu cortada, longe ou escondida.
4. **Levar ao Blender**: abre o Blender com o personagem animado, grava um arquivo **novo** (`.blend`, `.glb` ou `.fbx`) ou
   guarda o add-on. O arquivo original nunca é gravado pelo motor.

Rende mais com a câmera parada, o corpo inteiro na imagem e boa luz. O programa supõe a câmera parada: se ela anda, a pessoa também
"anda" na animação (use **No lugar**).

## Modelos

| Modelo | Licença | Lê | Dedos | Pés presos no chão | Download | Memória (estimada) |
|---|---|---|---|---|---|---|
| **BlazePose (MediaPipe)**, o padrão | Apache-2.0 | 33 pontos do corpo | não | por uma regra simples | 31 MB | 0,6 GB de RAM, sem placa |
| **GEM-X completo** | NVIDIA, SAM e DINOv3 | os pontos e a forma do corpo, em cada quadro | sim | sim | 8,2 GB | 4,8 GB da placa |
| **GEM-X leve** | NVIDIA e DINOv3 | só os pontos do corpo | sim | não: os pés podem escorregar | 4,0 GB | 4,6 GB da placa |

**O que o BlazePose faz pior que o GEM-X:** não acompanha os dedos; a profundidade e o caminho da pessoa são estimados pelo tamanho dela
na imagem e erram mais, sobretudo quando ela anda para perto ou para longe da câmera; perde qualidade com o corpo cortado, escondido, de
costas, deitado ou a mais de 4 metros. A trava dos pés falha em escadas e em passos arrastados. Em troca, o código e os pesos são livres.

### GEM-X (opcional)

O programa que o roda (`movimento.exe`, que tem partes do sam3d.cpp sob a SAM License e a DINOv3 License) não faz parte do motor: é outro
programa, no `movimento.zip` que vem ao lado do `.exe`, com as licenças dentro. O motor só o instala, e só baixa os modelos, depois do
aceite, com o SHA-256 conferido. Sem o `movimento.zip` na pasta, a tela Modelos avisa que ele não está disponível. Sites oficiais:
[GEM-X, da NVIDIA](https://huggingface.co/nvidia/GEM-X), [SAM 3D Body](https://github.com/facebookresearch/sam-3d-body) e
[DINOv3](https://ai.meta.com/resources/models-and-libraries/dinov3-license), da Meta.

O leve usa três dos seis arquivos do completo: passar de um para o outro só baixa a diferença. Um modelo de cada vez fica na placa: a memória volta ao fim de cada etapa.

**Licenças do GEM-X**, aceitas na tela antes de baixar: *Licensed by NVIDIA Corporation under the NVIDIA Open Model License*; DINOv3 License; SAM
License (só o completo); MHR e YOLOX, Apache-2.0. Permitem uso comercial, com proibições (militar, nuclear, espionagem, sanções).

## Os arquivos

Em `dados\movimento\tarefas\<id>`:

- **`movimento.glb`**: só o esqueleto (33 juntas no BlazePose, 77 no GEM-X, com os mesmos nomes, do padrão SOMA) e a animação, em metros, Y para cima, de frente para +Z.
- **`movimento.bvh`**: o mesmo, em centímetros, para outros programas.
- **`capa.jpg`**: o primeiro quadro do trecho.

## No personagem

[`recursos/blender/movimento.py`](../recursos/blender/movimento.py) (GPL-3.0-or-later, Blender 4.2 a 5.3) grava uma ação nova no esqueleto
que o personagem já tem. Reconhece SOMA, Rigify, Mixamo, MPFB2/Unreal, Skyrim e nomes com `.L`/`.R`; o que o nome não resolve sai pela
hierarquia. Compensa a pose de descanso e a altura, sem esticar ossos. A malha, os ossos e as ações anteriores não mudam. Também por linha
de comando:

```
blender -b personagem.blend -P movimento.py -- --glb movimento.glb --saida animado.blend
```

Num arquivo com vários esqueletos, diga qual em **nome do esqueleto** (`--armadura`).

## Por dentro

```
BlazePose  vídeo ─► achar e seguir a pessoa ─► 33 pontos ─► giros por osso, suavização e pés ─► GLB, BVH
GEM-X      vídeo ─► detectar (YOLOX) ─► seguir a pessoa ─► pontos (ViTPose) ─► corpo (SAM 3D Body) ─► movimento (GEM-X) ─► GLB, BVH
```

O BlazePose roda dentro do motor, em Rust ([`nucleo/src/movimento/rede.rs`](../nucleo/src/movimento/rede.rs)), sem DLL nem dependência nova:
as duas redes dele usam só doze operações. O pacote e a licença são os
[publicados pela Google](https://huggingface.co/litert-community/MediaPipe-PoseLandmarker-Heavy) (Apache-2.0, também no
[cartão do modelo](https://storage.googleapis.com/mediapipe-assets/Model%20Card%20BlazePose%20GHUM%203D.pdf)).

O vídeo é lido a 30 quadros por segundo, a cadência do modelo; a pedida sai no fim, por interpolação. O GEM-X trabalha em janelas de 120
quadros com 30 em comum. O programa dele é o [gem-x.cpp](https://github.com/localai-org/gem-x.cpp) (Apache-2.0) com um executável nosso
([`ferramentas/movimento`](../ferramentas/movimento)); `ferramentas/compilar-movimento.ps1` o refaz do mesmo commit, em `ferramentas/dist`. Para outros
programas, o contrato v9: `ModelosMovimento`, `ExtrairMovimento`, `TarefasMovimento`, `CancelarMovimento` e `ArquivoMovimento`.

## O que falta verificar

A qualidade, o tempo e a memória dos três modelos com vídeos de verdade; placas de 6 GB; o add-on em cada versão do Blender e tipo de esqueleto; trechos
perto de 2 minutos.
