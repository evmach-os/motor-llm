# Central de modelos, vídeo e animação: o que entrou e o que testar

> 23/12/2026. **Implementado e compilado. Nada foi testado:** o motor não foi aberto, nenhuma suíte rodou e nenhum modelo foi baixado.
> A exceção é a otimização de malha, medida fora do motor com a sua espada.
> Memória e tempo são estimativas. Plano de origem: [PLANO_CENTRAL_MODELOS.md](PLANO_CENTRAL_MODELOS.md).

## O que entrou

- **Tela Modelos:** Locais e Online, com uma aba por função; recomendados num acordeão fechado; seus modelos com as configurações.
- **Adicionar modelo:** pelo Hugging Face ou do computador, com botões para escolher a pasta ou o arquivo. O motor lê, preenche e
  você corrige. O que é do seu computador nunca é copiado nem apagado.
- **Formato do modelo e do cache separados:** o Q6 é novo, nos dois.
- **Fila de downloads única,** com pausar e continuar.
- **Tela Vídeo:** gerar de texto ou imagem, editar e trocar uma pessoa. A troca pede a declaração de autorização, e todo vídeo sai
  marcado como feito por IA.
- **Tela Animação:** tira o movimento de uma pessoa do vídeo e leva para o esqueleto que já existe no Blender ([ANIMACAO.md](ANIMACAO.md)).
- **Otimizar para jogo:** faz de um modelo 3D uma versão igual aos olhos e muito mais leve, com a nota de semelhança e as duas lado a lado.
  Na sua espada: de 293.512 para 10.150 triângulos ([OTIMIZAR-3D.md](OTIMIZAR-3D.md)).
- **Menu lateral** em três grupos (Criar, Modelos e Acompanhar), com Configurações fixa embaixo.
- **Primeira abertura:** sem `dados\` ao lado do programa nem `C:\ProgramData\Evmach\MotorLLM`, ele pergunta onde guardar os dados e os
  modelos, com o espaço livre de cada disco. Quem já tem a pasta `dados\` não vê a pergunta.

## Licenças

O padrão de cada função é livre. O que tem licença própria é opcional, com aceite e link do site.

- **Animação:** o padrão é o BlazePose, da Google (Apache-2.0, 31 MB, roda no processador). O GEM-X, com partes da NVIDIA e da Meta, é
  outro programa, no `movimento.zip` que vem ao lado do motor. É opcional: a pessoa aceita as licenças na tela, e o motor o instala.
- **Recorte de pessoas:** virou download próprio (1,6 GB). Não precisa mais do TRELLIS.2 nem do DINOv3.
- **`trellis-cli.exe`:** recompilado sem o runtime da NVIDIA dentro.
- **LFM3:** o código de referência saiu do repositório e virou link.

## O que testar, nesta ordem

1. **Testes automáticos** do motor, do núcleo e do painel.
2. **Regressão:** um modelo de texto já baixado, nos formatos de antes. A resposta e a velocidade têm de ser as mesmas.
3. **Pergunta da pasta:** copiar só o `.exe` para uma pasta vazia e abrir. Conferir as duas opções, "Cancelar" (não pode criar nada) e
   que na segunda vez não pergunta.
4. **Modelos:** adicionar do Hugging Face e do computador; pausar, fechar, reabrir e continuar um download; remover um modelo do
   computador e **conferir que nenhum arquivo sumiu**.
5. **Q6 e cache compacto:** qualidade e velocidade contra o Q8, com conversa curta e longa.
6. **Animação:** um vídeo curto, clique na pessoa, prévia e Blender (Rigify, Mixamo, MPFB2 e Skyrim).
7. **3D e recorte:** uma peça no TRELLIS.2 e um fundo removido, por causa do `trellis-cli.exe` novo.
8. **Otimizar para jogo:** a espada nas três distâncias de uma vez; um `.glb` seu; cancelar no meio; um modelo com esqueleto (tem de
   recusar com o motivo). Compare de perto antes de confiar na nota.
9. **Vídeo:** FastWan com 2 s; depois editar e trocar pessoa com o VACE 1.3B e 3 s. **Os roteiros de edição são o maior risco**: só foram
   conferidos pela leitura do programa.
10. **VACE 14B:** memória e tempo. A estimativa é de 10,4 GB de placa e 21 GB de RAM.

## Limites conhecidos

- **Animação livre:** não acompanha os dedos e estima a profundidade. Piora com o corpo cortado, de costas ou longe.
- **Troca de pessoa:** segue a silhueta, não a pose; duas pessoas encostadas podem se misturar.
- **Vídeo e animação** só usam os modelos do catálogo. O LTX-2.3 sai sem som.
- O vídeo espera a imagem em geração, mas a imagem não espera o vídeo: não gere os dois juntos.
- Cache compacto: na placa só no Gemma 4; nos outros modelos o cache fica na RAM, como já era.
- **Otimizar** só vale para objeto parado e opaco.

## Se der errado

O Q6 se desliga com a variável `MOTOR_SEM_Q6=1`, e a opção some da tela.
