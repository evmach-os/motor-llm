# Tela Modelos: testar, pré-carregar e onde fica

O cartão de cada modelo baixado tem **Testar** e **Remover**, e os que ficam na memória têm também **Carregar na memória** e os
ajustes abaixo. Os de texto e visão têm ainda placa, formato do modelo e formato do cache.

## Testar

Faz algo pequeno pelo mesmo caminho de um pedido comum, confere se saiu e mostra o tempo, sem contar a fila. Um teste por vez.

| Função | O que o teste faz | O que ele confere |
|---|---|---|
| Voz | fala uma frase com a voz padrão (precisa haver uma voz criada) | mais de 1 s de áudio, e não silêncio |
| Transcrição | transcreve uma frase dita pela voz do Windows, em português ou inglês | uma palavra da frase no texto |
| Imagem | uma imagem de 768 × 768; o BiRefNet tira o fundo de uma caneca | que a imagem saiu |
| Vídeo | uns 17 quadros em 480 × 288; os que editam partem de um vídeo feito na hora | que o vídeo saiu |
| 3D | uma caneca com textura | que a malha tem triângulos |
| Animação | 1 s de vídeo de uma pessoa que não existe | quadros, e confiança de 30% ou mais |
| Música e efeito | o som mais curto que o modelo aceita, a partir de 3 s | que o som saiu |

- "Funcionou" quer dizer que o modelo roda e gera neste computador, não que a qualidade é boa: a miniatura serve para olhar.
- O teste não aparece na galeria nem nas listas, e a tarefa é apagada no fim. Ficam o último resultado e a miniatura, em
  `dados\testes`.
- Se a voz, a transcrição, a imagem ou o vídeo tinha outro modelo carregado, ele volta depois. **Parar o teste** mantém o
  resultado anterior.
- Sem voz instalada no Windows, a transcrição roda com um tom, e o resultado avisa que o texto não foi conferido.

## Pré-carregar ao abrir o app

Para texto, voz, transcrição, imagem e vídeo. Os de texto vão primeiro; os outros, um de cada vez. Fora do texto, só um por
função, e só um entre imagem e vídeo, que dividem a mesma vaga: marcar um desmarca o outro. O marcado não sai por ficar parado.

3D, animação e som não têm essa opção: o programa deles abre e fecha a cada pedido.

## Onde fica

Automático, VRAM ou RAM, para imagem e vídeo. As regras estão em [IMAGENS.md](IMAGENS.md). A voz fica sempre na placa quando há
uma, e a transcrição sempre no processador.
