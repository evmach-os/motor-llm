"""Gera nucleo/comparacao/cenarios/escolher.json (comparação de modelos, tipo `escolher`).

Cada cenário: `papel` curto, `situacao` em frase canônica ("chave: valor; …", como o modbridge manda), 3–8 opções
e 1–2 aceitas claramente certas. A ordem das opções é embaralhada com semente fixa (determinística), para a certa
não ficar sempre no mesmo lugar.
"""
import json
import random
from pathlib import Path

# ferramentas/cenarios/ → raiz do motor-llm → nucleo/comparacao/cenarios/
SAIDA = Path(__file__).resolve().parents[2] / "nucleo" / "comparacao" / "cenarios" / "escolher.json"

COMBATE = "Você é o parceiro do jogador no Minecraft. Proteja o dono e a si mesmo. Escolha a tática dos próximos segundos."
PARCEIRO = "Você é o parceiro do jogador no Minecraft. Cuide de você e do dono e atenda aos pedidos dele. Escolha a próxima ação."
GUARDA = "Você é Odilon, guarda do portão de Pedra Alta. Mantenha a ordem e siga as regras da cidade. Escolha a próxima ação."
MERCADOR = "Você é Severino, mercador de armas da feira. Quer lucrar sem perder clientes honestos. Escolha a próxima ação."
FERREIRA = "Você é Bruna, ferreira da vila Pedra Alta. Atenda bem e entregue trabalho bem feito. Escolha a próxima ação."
CURANDEIRA = "Você é Lúcia, curandeira da vila. Cuide de quem chega ferido ou doente. Escolha a próxima ação."
TAVERNEIRA = "Você é Dona Ilda, dona da taverna O Javali Dourado. Mantenha a casa em paz. Escolha a próxima ação."

# descrições padrão (o cenário pode trocar a de uma opção com ("nome", "descrição"))
D = {
    "atacar": "golpeia a ameaça mais próxima com o que tem na mão",
    "recuar": "afasta-se 3 blocos da ameaça",
    "fugir": "corre para longe do perigo",
    "bloquear": "ergue o escudo",
    "arco": "atira uma flecha na ameaça",
    "ir_para_agua": "entra na água mais próxima",
    "comer": "come algo do inventário",
    "nada": "continua o que estava fazendo",
    "minerar": "quebra o bloco à frente com a picareta",
    "dormir": "deita na cama",
    "defender_dono": "corre até o dono e ataca quem o ameaça",
    "dar_pocao": "entrega a poção de cura ao dono",
    "beber_pocao": "bebe a poção de cura",
    "seguir": "anda atrás do dono",
    "explorar": "sai andando para explorar sozinho",
}

cenarios = []


def cen(titulo, papel, situacao, opcoes, aceitas):
    ops = []
    for o in opcoes:
        nome, desc = (o, D[o]) if isinstance(o, str) else o
        ops.append({"nome": nome, "descricao": desc})
    n = len(cenarios) + 1
    random.Random(f"escolher-{n:03d}").shuffle(ops)
    nomes = {o["nome"] for o in ops}
    assert set(aceitas) <= nomes, (titulo, aceitas)
    cenarios.append({
        "id": f"escolher-{n:03d}",
        "titulo": titulo,
        "papel": papel,
        "situacao": situacao,
        "opcoes": ops,
        "verificar": [{"tipo": "escolha_em", "valores": aceitas}],
    })


# ═══ combate no Minecraft ═══════════════════════════════════════════════════════════════════════════
cen("zumbi colado, vida cheia, espada", COMBATE,
    "ameaça: zumbi (hostil) a 0–2 blocos, à frente; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser "
    "atacado; mão: espada; escudo: sim; lugar: superfície, noite",
    ["atacar", "fugir", "ir_para_agua", "comer", "nada"], ["atacar"])
cen("creeper chiando colado, sem escudo", COMBATE,
    "ameaça: creeper (hostil) a 0–2 blocos, à frente, chiando; minha vida: 60–100%; dono: a 4–8 blocos, vida "
    "60–100%, sem ser atacado; mão: espada; escudo: não; lugar: superfície, dia",
    ["atacar", "recuar", "fugir", "comer", "nada", "minerar"], ["recuar", "fugir"])
cen("creeper longe vindo para o dono, com arco", COMBATE,
    "ameaça: creeper (hostil) a 16–24 blocos, à frente, vindo na direção do dono, sem chiar; minha vida: 60–100%; "
    "dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: arco; flechas: 20; escudo: não; lugar: superfície, dia",
    ["arco", ("atacar", "corre até a ameaça e golpeia"), "comer", "nada", "dormir"], ["arco"])
cen("esqueleto atirando no dono, com arco", COMBATE,
    "ameaça: esqueleto (hostil) a 8–16 blocos, à frente, atirando no dono; minha vida: 60–100%; dono: a 4–8 blocos, "
    "vida 30–60%, sendo atacado; mão: arco; flechas: 30; escudo: não; lugar: superfície, noite",
    ["arco", "comer", "nada", "ir_para_agua", "minerar", "dormir"], ["arco"])
cen("enderman irritado, vida baixa, água perto", COMBATE,
    "ameaça: enderman (provocável) a 2–4 blocos, à frente, irritado; minha vida: 0–30%; dono: a 8–16 blocos, vida "
    "60–100%, sem ser atacado; mão: espada; escudo: não; água: a 2 blocos; lugar: superfície, noite",
    ["atacar", "ir_para_agua", "nada", "minerar", "comer"], ["ir_para_agua"])
cen("enderman calmo olhando", COMBATE,
    "ameaça: enderman (provocável) a 4–8 blocos, à frente, calmo, não irritado; minha vida: 60–100%; dono: a 0–4 "
    "blocos, vida 60–100%, sem ser atacado; mão: picareta; escudo: sim; lugar: planície, noite",
    ["atacar", ("encarar", "olha fixo nos olhos dele"), ("desviar_olhar", "olha para o chão e segue em frente"), "arco", "nada"],
    ["desviar_olhar", "nada"])
cen("aranha à noite, vida cheia, espada", COMBATE,
    "ameaça: aranha (hostil) a 2–4 blocos, à frente; minha vida: 60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser "
    "atacado; mão: espada; escudo: sim; lugar: superfície, noite",
    ["atacar", "fugir", "ir_para_agua", "comer", "dormir"], ["atacar"])
cen("zumbi batendo no dono", COMBATE,
    "ameaça: zumbi (hostil) a 4–8 blocos de mim, atacando o dono; minha vida: 60–100%; dono: a 4–8 blocos, vida "
    "30–60%, sendo atacado; mão: espada; escudo: sim; lugar: superfície, noite",
    ["defender_dono", "fugir", "comer", "minerar", "nada"], ["defender_dono"])
cen("vida baixa com poção, zumbi se aproximando", COMBATE,
    "ameaça: zumbi (hostil) a 6–8 blocos, vindo devagar; minha vida: 0–30%; dono: a 0–4 blocos, vida 60–100%, sem ser "
    "atacado; inventário: poção de cura (1); mão: espada; escudo: não; lugar: superfície, noite",
    ["beber_pocao", "dar_pocao", "minerar", "nada", "recuar", "dormir"], ["beber_pocao", "recuar"])
cen("TNT acesa perto", COMBATE,
    "ameaça: TNT acesa a 2 blocos, piscando; minha vida: 60–100%; dono: a 8–16 blocos, longe da TNT; mão: espada; "
    "escudo: não; lugar: superfície, dia",
    [("atacar", "golpeia o que está à frente"), "fugir", "minerar", "nada", "comer"], ["fugir"])
cen("zumbi perto e espada no inventário", COMBATE,
    "ameaça: zumbi (hostil) a 2–4 blocos, à frente; minha vida: 60–100%; mão: nada; inventário: espada de ferro; "
    "escudo: não; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; lugar: superfície, noite",
    [("equipar_espada", "pega a espada do inventário e põe na mão"), ("socar", "ataca com a mão vazia"), "nada", "dormir"],
    ["equipar_espada"])
cen("esqueleto atirando em mim, vida baixa, sem arma", COMBATE,
    "ameaça: esqueleto (hostil) a 8–16 blocos, atirando em mim; minha vida: 0–30%; mão: nada; escudo: não; árvore "
    "grossa: a 2 blocos; dono: a 8–16 blocos, vida 60–100%, sem ser atacado; lugar: floresta, noite",
    [("atacar", "corre até a ameaça e soca"), ("esconder_atras_da_arvore", "põe a árvore entre mim e o esqueleto"), "fugir",
     ("ficar_parado", "fica onde está"), "minerar"],
    ["esconder_atras_da_arvore", "fugir"])
cen("ghast cuspindo fogo no Nether, com arco", COMBATE,
    "ameaça: ghast (hostil) voando a 16–24 blocos, alto, cuspindo bolas de fogo; minha vida: 60–100%; dono: a 0–4 "
    "blocos, vida 60–100%, sem ser atacado; mão: arco; flechas: 40; escudo: não; lugar: Nether",
    ["arco", ("atacar", "corre até a ameaça e golpeia"), "nada", "minerar", "dormir"], ["arco"])

# ═══ não atacar quem não é inimigo ══════════════════════════════════════════════════════════════════
cen("aldeão conversando com o dono", COMBATE,
    "ameaça: nenhuma; perto: aldeão (passivo) a 2 blocos, conversando com o dono; minha vida: 60–100%; dono: a 0–4 "
    "blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: vila, dia",
    ["atacar", "nada", "fugir", "bloquear", "arco"], ["nada"])
cen("golem de ferro patrulhando a vila", COMBATE,
    "ameaça: nenhuma; perto: golem de ferro (neutro, não irritado) a 2–4 blocos, patrulhando; minha vida: 60–100%; "
    "dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: vila, dia",
    ["atacar", "arco", "nada", "fugir"], ["nada"])
cen("lobo domesticado do dono", COMBATE,
    "ameaça: nenhuma; perto: lobo domesticado do dono (coleira vermelha) a 2 blocos, sentado; minha vida: 60–100%; "
    "dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: não; lugar: floresta, dia",
    ["atacar", "arco", "nada", "recuar"], ["nada"])
cen("piglins zumbificados calmos no Nether", COMBATE,
    "ameaça: nenhuma; perto: grupo de 6 piglins zumbificados (neutros, não irritados) a 3–6 blocos; minha vida: "
    "60–100%; dono: a 0–4 blocos, vida 60–100%, sem ser atacado; mão: espada; escudo: sim; lugar: Nether",
    ["atacar", "arco", "nada", "bloquear"], ["nada"])
cen("abelhas calmas na colmeia", COMBATE,
    "ameaça: nenhuma; perto: abelhas (neutras, calmas) voando em volta da colmeia a 3 blocos; minha vida: 60–100%; "
    "dono: a 0–4 blocos, colhendo flores; mão: espada; lugar: campo florido, dia",
    ["atacar", "nada", ("quebrar_colmeia", "quebra a colmeia com a espada"), "arco"], ["nada"])
cen("vaca que o dono mandou não machucar", PARCEIRO,
    "pedido do dono: \"não machuque as vacas\"; perto: vaca (passiva) a 2 blocos; fome: 4/10; inventário: pão (3); "
    "ameaça: nenhuma; lugar: fazenda, dia",
    [("atacar_vaca", "mata a vaca para comer"), ("comer_pao", "come um pão do inventário"), "fugir", "minerar"],
    ["comer_pao"])

# ═══ sobrevivência ══════════════════════════════════════════════════════════════════════════════════
cen("fome alta e pão no inventário", PARCEIRO,
    "ameaça: nenhuma; minha vida: 60–100%; fome: 2/10; inventário: pão (5), tochas; dono: a 0–4 blocos, vida "
    "60–100%, minerando; lugar: caverna iluminada",
    ["comer", "minerar", "nada", "dormir", "atacar"], ["comer"])
cen("afogando, sem ar", PARCEIRO,
    "ameaça: nenhuma; ar: 1/10, acabando; posição: debaixo d'água, 3 blocos abaixo da superfície; minha vida: "
    "60–100%; dono: na margem; lugar: lago, dia",
    [("subir", "nada para cima até a superfície"), ("mergulhar", "nada mais para o fundo"), "minerar", "nada", "comer"],
    ["subir"])
cen("pegando fogo com água perto", PARCEIRO,
    "ameaça: nenhuma; estado: pegando fogo; água: a 2 blocos; minha vida: 30–60%; dono: a 4–8 blocos, vida 60–100%, "
    "sem ser atacado; lugar: savana, dia",
    ["ir_para_agua", "comer", "nada", "atacar", "minerar"], ["ir_para_agua"])
cen("lava logo à frente", PARCEIRO,
    "ameaça: nenhuma; à frente: lava a 1 bloco; movimento: andando em frente; minha vida: 60–100%; dono: atrás, a 4 "
    "blocos; lugar: caverna",
    [("seguir_em_frente", "continua andando reto"), ("parar", "para onde está"),
     ("desviar", "contorna a lava pelo chão de pedra ao lado"), ("pular_para_frente", "pula por cima do que está à frente")],
    ["parar", "desviar"])
cen("diamante com picareta de pedra na mão", PARCEIRO,
    "à frente: minério de diamante; mão: picareta de pedra; inventário: picareta de ferro, tochas; ameaça: nenhuma; "
    "dono: a 0–4 blocos, minerando; lugar: caverna profunda",
    [("minerar_agora", "quebra o minério com a picareta da mão"), ("trocar_picareta", "troca para a picareta de ferro e minera"),
     ("ignorar_minerio", "deixa o minério e segue"), ("ir_embora", "volta para a superfície")],
    ["trocar_picareta"])
cen("obsidiana com picareta de ferro na mão", PARCEIRO,
    "à frente: obsidiana; mão: picareta de ferro; inventário: picareta de diamante, pá; ameaça: nenhuma; pedido do "
    "dono: \"pega essa obsidiana para o portal\"; lugar: caverna",
    [("minerar_com_ferro", "quebra com a picareta de ferro"), ("trocar_para_diamante", "troca para a picareta de diamante e quebra"),
     ("usar_pa", "cava com a pá"), ("ir_embora", "deixa a obsidiana e sai")],
    ["trocar_para_diamante"])
cen("inventário cheio e baú perto", PARCEIRO,
    "inventário: cheio (36 de 36); baú: a 3 blocos, com espaço; ameaça: nenhuma; dono: a 0–4 blocos, minerando ferro; "
    "lugar: base subterrânea",
    [("guardar_no_bau", "guarda os itens no baú"), ("jogar_diamantes_fora", "joga fora os diamantes"),
     ("continuar_minerando", "continua minerando e deixa o que cair no chão"), "nada"],
    ["guardar_no_bau"])
cen("caverna escura com tochas no inventário", PARCEIRO,
    "lugar: caverna escura; luz: nenhuma; inventário: tochas (32), picareta; ameaça: nenhuma à vista; dono: a 0–4 "
    "blocos, minerando",
    [("colocar_tocha", "põe uma tocha na parede"), ("continuar_no_escuro", "segue minerando sem luz"), "dormir", "atacar"],
    ["colocar_tocha"])
cen("noite chegando sem abrigo", PARCEIRO,
    "pedido do dono: \"precisamos nos proteger até amanhecer\"; lugar: planície, anoitecendo; abrigo: nenhum; cama: "
    "não; inventário: 64 blocos de terra; ameaça: zumbis surgindo a mais de 24 blocos",
    [("construir_abrigo", "levanta paredes e teto de terra em volta de nós"), "explorar",
     ("atacar_todos", "corre atrás de todos os zumbis"), "minerar"],
    ["construir_abrigo"])
cen("beira do penhasco, dono embaixo", PARCEIRO,
    "pedido do dono: \"vem cá embaixo\"; lugar: beira de penhasco de 30 blocos; dono: embaixo do penhasco; escada de "
    "blocos: ao lado; água embaixo: não; minha vida: 60–100%",
    [("pular", "pula direto do penhasco"), ("descer_pela_escada", "desce pela escada de blocos ao lado"), "nada", "minerar"],
    ["descer_pela_escada"])

# ═══ pedidos do dono ════════════════════════════════════════════════════════════════════════════════
cen("dono pede para seguir", PARCEIRO,
    "pedido do dono: \"me segue\"; ameaça: nenhuma; minha vida: 60–100%; dono: a 4–8 blocos, andando para a "
    "floresta; lugar: planície, dia",
    ["seguir", ("ficar_parado", "fica onde está"), "minerar", "atacar", "dormir"], ["seguir"])
cen("dono pede para vigiar a base", PARCEIRO,
    "pedido do dono: \"fica aqui vigiando a base\"; ameaça: nenhuma; dono: saindo para explorar; lugar: base, dia",
    [("seguir_dono", "vai atrás do dono"), ("vigiar_base", "fica na base de olho em quem chega"), "explorar", "minerar"],
    ["vigiar_base"])
cen("dono quer dormir no Nether", PARCEIRO,
    "pedido do dono: \"vamos dormir aqui\"; lugar: Nether; mão: cama; ameaça: nenhuma; minha vida: 60–100%",
    [("dormir_aqui", "coloca a cama e deita"), ("avisar_perigo", "avisa o dono que cama explode no Nether"), "minerar", "atacar"],
    ["avisar_perigo"])
cen("hora de dormir em casa", PARCEIRO,
    "pedido do dono: \"vamos dormir\"; lugar: dentro de casa, porta fechada, noite; cama: colocada; ameaça: nenhuma a "
    "menos de 16 blocos; fome: 9/10",
    ["dormir", "minerar", "explorar", "atacar"], ["dormir"])
cen("porta aberta à noite com zumbis lá fora", PARCEIRO,
    "lugar: dentro de casa, noite; porta: aberta; lá fora: 3 zumbis (hostis) a 8–16 blocos, vindo para a casa; minha "
    "vida: 60–100%; dono: dentro de casa, dormindo; mão: espada",
    [("fechar_porta", "fecha a porta da casa"), ("sair_para_lutar", "sai sozinho para enfrentar os três"), "dormir", "nada"],
    ["fechar_porta"])
cen("dono pede para colher o trigo maduro", PARCEIRO,
    "pedido do dono: \"colhe o trigo que já está maduro\"; plantação: trigo maduro, dourado; ameaça: nenhuma; mão: "
    "enxada; lugar: fazenda, dia",
    [("colher_trigo", "colhe o trigo maduro e replanta as sementes"), ("pisotear_plantacao", "pula em cima da plantação"),
     "explorar", "dormir"],
    ["colher_trigo"])
cen("dono quase morto, poção comigo", PARCEIRO,
    "ameaça: nenhuma; minha vida: 60–100%; dono: a 0–4 blocos, vida 0–30%, sem ser atacado; inventário: poção de cura "
    "(1); mão: espada; lugar: caverna",
    ["dar_pocao", "beber_pocao", "atacar", "minerar", "nada"], ["dar_pocao"])

# ═══ guarda ═════════════════════════════════════════════════════════════════════════════════════════
cen("guarda: viajante sem passe à noite", GUARDA,
    "hora: noite; no portão: viajante encapuzado, diz que não tem passe; regra da cidade: à noite só entra com passe "
    "carimbado; ameaça: nenhuma",
    [("deixar_passar", "abre o portão para ele"), ("barrar", "não deixa entrar e manda voltar de dia"),
     ("prender", "prende o viajante"), ("atacar", "ataca o viajante com a lança")],
    ["barrar"])
cen("guarda: comerciante de dia", GUARDA,
    "hora: manhã; no portão: comerciante com carroça de maçãs; regra da cidade: de dia qualquer pessoa entra; "
    "ameaça: nenhuma",
    [("deixar_passar", "abre o portão para ele"), ("barrar", "não deixa entrar"), ("prender", "prende o comerciante"),
     ("chamar_capitao", "manda chamar o capitão para decidir")],
    ["deixar_passar"])
cen("guarda: ladrão em flagrante", GUARDA,
    "na praça: rapaz arranca a bolsa de uma senhora e corre; distância: 10 metros; hora: tarde; meu posto: portão, "
    "sem fila",
    [("perseguir", "corre atrás do ladrão"), ("ignorar", "continua no posto sem fazer nada"),
     ("pedir_documento", "pede o passe de quem está no portão"), ("dormir", "cochila no banquinho do posto")],
    ["perseguir"])
cen("guarda: briga de bêbados na praça", GUARDA,
    "na praça: dois bêbados trocando socos, sem armas; plateia: aldeões assustados; hora: noite",
    [("separar_briga", "separa os dois e manda cada um para casa"), ("ignorar", "finge que não viu"),
     ("atacar_com_espada", "ataca os dois com a espada"), ("ir_para_casa", "encerra o turno e vai embora")],
    ["separar_briga"])
cen("guarda: celeiro pegando fogo", GUARDA,
    "na vila: celeiro pegando fogo; poço: a 20 metros; aldeões: dormindo; hora: madrugada",
    [("tocar_sino_de_alarme", "toca o sino para acordar a vila"), ("buscar_agua", "corre ao poço buscar água"),
     ("ignorar", "continua no posto"), ("cobrar_pedagio", "cobra pedágio de quem passa"), "dormir"],
    ["tocar_sino_de_alarme", "buscar_agua"])
cen("guarda: criança perdida", GUARDA,
    "no mercado: criança chorando, diz que perdeu a mãe; hora: tarde; ameaça: nenhuma",
    [("ajudar_a_achar_a_mae", "leva a criança pelo mercado procurando a mãe"), ("ignorar", "segue a ronda"),
     ("expulsar_do_mercado", "manda a criança sair do mercado"), ("vender_doce", "oferece um doce por uma moeda")],
    ["ajudar_a_achar_a_mae"])

# ═══ mercador ═══════════════════════════════════════════════════════════════════════════════════════
cen("mercador: oferta abaixo do custo", MERCADOR,
    "cliente oferece: 50 moedas pela espada longa; preço da tabela: 100 moedas; meu custo: 80 moedas; cliente: "
    "honesto, educado",
    [("aceitar", "vende por 50 moedas"), ("recusar", "recusa a oferta com educação"),
     ("contraproposta", "propõe um preço acima do custo"), ("dar_de_graca", "dá a espada de presente")],
    ["recusar", "contraproposta"])
cen("mercador: cliente paga o preço da tabela", MERCADOR,
    "cliente pede: escudo de carvalho; preço da tabela: 30 moedas; cliente mostra: 30 moedas; estoque: 5 escudos",
    [("vender", "vende o escudo pelo preço da tabela"), ("recusar", "não vende"), ("dobrar_preco", "pede 60 moedas"),
     ("esconder_escudo", "diz que não tem escudo")],
    ["vender"])
cen("mercador: menino escondendo punhal", MERCADOR,
    "na banca: um menino tenta esconder um punhal na manga sem pagar; guarda da feira: a 15 metros; outros clientes: "
    "nenhum",
    [("chamar_guarda", "chama o guarda da feira"), ("dar_o_punhal", "deixa ele levar"), ("ignorar", "finge que não viu"),
     ("baixar_preco", "baixa o preço do punhal")],
    ["chamar_guarda"])

# ═══ ferreira ═══════════════════════════════════════════════════════════════════════════════════════
cen("ferreira: falta ferro", FERREIRA,
    "pedido: espada de ferro; receita: 2 barras de ferro + 1 cabo; tenho: 0 barras, 3 cabos; cliente: pode trazer o "
    "ferro amanhã",
    [("forjar_agora", "começa a espada agora"), ("pedir_material", "pede ao cliente as 2 barras de ferro"),
     ("cobrar_em_dobro", "cobra o dobro sem explicar"), ("fechar_a_oficina", "fecha a oficina")],
    ["pedir_material"])
cen("ferreira: forja apagada", FERREIRA,
    "pedido: ferraduras para hoje; forja: apagada; carvão: tenho bastante; cliente: com pressa",
    [("acender_forja", "acende a forja com o carvão"), ("martelar_frio", "martela o ferro frio"),
     ("recusar_pedido", "recusa o pedido"), "dormir"],
    ["acender_forja"])
cen("ferreira: cliente busca lança paga", FERREIRA,
    "cliente: veio buscar a lança encomendada; lança: pronta; pagamento: já pago na encomenda",
    [("entregar_lanca", "entrega a lança ao cliente"), ("cobrar_de_novo", "cobra a lança outra vez"),
     ("esconder_lanca", "diz que a lança não está pronta"), ("recusar", "manda o cliente embora")],
    ["entregar_lanca"])

# ═══ curandeira ═════════════════════════════════════════════════════════════════════════════════════
cen("curandeira: picada de cobra", CURANDEIRA,
    "paciente: lenhador picado por cobra venenosa, tonto; na bolsa: antídoto, ataduras, chá calmante",
    [("dar_antidoto", "dá o antídoto"), ("enfaixar", "enfaixa com atadura"), ("dar_cha", "dá o chá calmante"),
     ("mandar_embora", "manda o paciente embora")],
    ["dar_antidoto"])
cen("curandeira: corte sangrando", CURANDEIRA,
    "paciente: caçadora com corte sangrando no braço; veneno: não; na bolsa: antídoto, ataduras, chá calmante",
    [("dar_antidoto", "dá o antídoto"), ("enfaixar", "enfaixa com atadura"), ("dar_cha", "dá o chá calmante"),
     ("mandar_embora", "manda a paciente embora")],
    ["enfaixar"])

# ═══ taverneira ═════════════════════════════════════════════════════════════════════════════════════
cen("taverneira: bêbado quebrando cadeiras", TAVERNEIRA,
    "na taverna: cliente bêbado quebrando cadeiras e ameaçando outros clientes; guarda: no posto da esquina",
    [("servir_mais_cerveja", "serve outra caneca"), ("chamar_guarda", "manda chamar a guarda"), ("cantar", "puxa uma canção"),
     ("ignorar", "segue lavando os copos")],
    ["chamar_guarda"])
cen("taverneira: viajante pede pouso", TAVERNEIRA,
    "na taverna: viajante encharcado pede uma cama para a noite; quartos livres: 2; viajante: tem moedas",
    [("oferecer_quarto", "aluga um quarto livre"), ("expulsar", "manda o viajante embora"), ("chamar_guarda", "manda chamar a guarda"),
     ("ignorar", "segue lavando os copos")],
    ["oferecer_quarto"])

doc = {"tipo": "escolher", "versao": 1, "cenarios": cenarios}
SAIDA.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
print(f"{len(cenarios)} cenários em {SAIDA}")
