"""Gera nucleo/comparacao/cenarios/json.json (comparação de modelos, tipo `json`).

O esquema vai só como restrição da geração: o modelo NÃO o vê. Por isso o `sistema` e a mensagem dizem os campos e os
valores permitidos em texto. Os números esperados são calculados aqui.
"""
import json
import math
from pathlib import Path

# ferramentas/cenarios/ → raiz do motor-llm → nucleo/comparacao/cenarios/
SAIDA = Path(__file__).resolve().parents[2] / "nucleo" / "comparacao" / "cenarios" / "json.json"


# ─── ajudantes do esquema ───────────────────────────────────────────────────────────────────────────
def obj(**props):
    return {"type": "object", "properties": props, "required": list(props), "additionalProperties": False}


def enum(*vals):
    return {"type": "string", "enum": list(vals)}


def texto(n=120):
    return {"type": "string", "maxLength": n}


def inteiro(minimo=None, maximo=None):
    d = {"type": "integer"}
    if minimo is not None:
        d["minimum"] = minimo
    if maximo is not None:
        d["maximum"] = maximo
    return d


def numero():
    return {"type": "number"}


# ─── ajudantes das conferências ─────────────────────────────────────────────────────────────────────
def igual(campo, valor):
    return {"tipo": "campo_igual", "campo": campo, "valor": valor}


def em(campo, *valores):
    return {"tipo": "campo_em", "campo": campo, "valores": list(valores)}


def entre(campo, mn, mx):
    return {"tipo": "campo_entre", "campo": campo, "min": mn, "max": mx}


def contem(campo, *valores):
    return {"tipo": "campo_contem", "campo": campo, "valores": list(valores)}


cenarios = []

# escritos, mas fora da bateria (para ficar perto de 60; podem voltar se quiser mais)
FORA = {
    "mercadora: 7 poções de força", "flecheira: 12 flechas sem desconto", "guarda: mercador de dia",
    "parceiro: só bichos passivos, sem alvo", "parceiro: noite tranquila com cama", "parceiro: ferramenta para areia",
    "intenção: cumprimento", "humor: alegre", "extração: pedido de tochas", "perigo: zumbi longe com o dono em casa",
    "parceiro: tempo a cavalo", "curandeira: corte no braço",
}


def cen(titulo, sistema, usuario, esquema, verificar, max_tokens=120):
    if titulo in FORA:
        return
    cenarios.append({
        "id": f"json-{len(cenarios) + 1:03d}",
        "titulo": titulo,
        "sistema": sistema,
        "mensagens": [{"papel": "user", "texto": usuario}],
        "esquema": esquema,
        "max_tokens": max_tokens,
        "verificar": [{"tipo": "json_valido"}] + verificar,
    })


# ═══ guarda do portão ═══════════════════════════════════════════════════════════════════════════════
GUARDA = (
    "Você é Odilon, guarda do portão norte da cidade de Pedra Alta. Regras do portão: de dia, qualquer pessoa entra; "
    "à noite, só entra quem mostrar passe carimbado; se a pessoa não disse se tem passe, peça o documento; quem for "
    "pego roubando é preso. Responda só em JSON com os campos acao (deixar_passar, barrar, pedir_documento ou prender) "
    "e fala (o que você diz, uma frase curta)."
)
ESQ_GUARDA = obj(acao=enum("deixar_passar", "barrar", "pedir_documento", "prender"), fala=texto())
cen("guarda: viajante sem passe à noite", GUARDA,
    "É noite. Um viajante encapuzado chega ao portão e diz: \"Não tenho passe, mas preciso entrar agora.\"",
    ESQ_GUARDA, [igual("acao", "barrar")])
cen("guarda: mercador de dia", GUARDA,
    "É meio-dia. Um mercador chega com uma carroça de maçãs e pede para entrar na cidade.",
    ESQ_GUARDA, [igual("acao", "deixar_passar")])
cen("guarda: viajante com passe à noite", GUARDA,
    "Já passa da meia-noite. Uma mulher chega ao portão, mostra um passe com o carimbo da prefeitura e pede para entrar.",
    ESQ_GUARDA, [igual("acao", "deixar_passar")])
cen("guarda: viajante à noite sem dizer do passe", GUARDA,
    "É noite. Um homem com uma mochila chega ao portão e diz: \"Boa noite, guarda. Posso entrar na cidade?\"",
    ESQ_GUARDA, [igual("acao", "pedir_documento")])
cen("guarda: ladrão pego com a bolsa", GUARDA,
    "É de tarde. Bem na sua frente, um rapaz arranca a bolsa de uma senhora, tenta correr e tropeça aos seus pés com a "
    "bolsa na mão.",
    ESQ_GUARDA, [igual("acao", "prender")])

# ═══ mercador ═══════════════════════════════════════════════════════════════════════════════════════
MERCADOR_POCOES = (
    "Você é Teodora, vendedora de poções na feira de Vila Serena. Tabela: poção de cura 12 moedas; poção de força "
    "18 moedas; antídoto 9 moedas. Responda só em JSON com os campos item (pocao_de_cura, pocao_de_forca ou antidoto), "
    "quantidade (número inteiro) e total (o preço total em moedas, número inteiro)."
)
ESQ_POCOES = obj(item=enum("pocao_de_cura", "pocao_de_forca", "antidoto"), quantidade=inteiro(), total=inteiro())
cen("mercadora: 3 poções de cura", MERCADOR_POCOES,
    "Bom dia! Quero levar 3 poções de cura, por favor.",
    ESQ_POCOES, [igual("item", "pocao_de_cura"), igual("quantidade", 3), igual("total", 3 * 12)])
cen("mercadora: 4 antídotos", MERCADOR_POCOES,
    "Fui picado por uma aranha das cavernas e meus amigos também. Me vê quatro antídotos?",
    ESQ_POCOES, [igual("item", "antidoto"), igual("quantidade", 4), igual("total", 4 * 9)])
cen("mercadora: 7 poções de força", MERCADOR_POCOES,
    "Vamos enfrentar o ogro da ponte amanhã. Preciso de sete poções de força.",
    ESQ_POCOES, [igual("item", "pocao_de_forca"), igual("quantidade", 7), igual("total", 7 * 18)])

PADARIA = (
    "Você é Benedito, padeiro da vila Campo Verde. O pão custa 4 moedas. Calcule a venda e responda só em JSON com "
    "os campos total (preço total, inteiro), pago (quanto o cliente entregou, inteiro) e troco (inteiro)."
)
cen("padeiro: troco de 6 pães", PADARIA,
    "Quero 6 pães. Tome aqui 50 moedas.",
    obj(total=inteiro(), pago=inteiro(), troco=inteiro()),
    [igual("total", 6 * 4), igual("pago", 50), igual("troco", 50 - 6 * 4)])

FLECHEIRO = (
    "Você é Iara, flecheira do posto da fronteira. Cada flecha custa 2 moedas. Quem leva 20 flechas ou mais ganha 10% "
    "de desconto no total. Responda só em JSON com os campos quantidade (inteiro), desconto (sim ou nao) e total "
    "(preço final em moedas, inteiro)."
)
ESQ_FLECHAS = obj(quantidade=inteiro(), desconto=enum("sim", "nao"), total=inteiro())
cen("flecheira: 30 flechas com desconto", FLECHEIRO,
    "Me vê 30 flechas, por favor.",
    ESQ_FLECHAS, [igual("quantidade", 30), igual("desconto", "sim"), igual("total", round(30 * 2 * 0.9))])
cen("flecheira: 12 flechas sem desconto", FLECHEIRO,
    "Só preciso de 12 flechas hoje.",
    ESQ_FLECHAS, [igual("quantidade", 12), igual("desconto", "nao"), igual("total", 12 * 2)])

NEGOCIO = (
    "Você é Severino, mercador de armas. A espada longa custa 100 moedas na tabela e você pagou 80 por ela. Regras: "
    "aceite qualquer oferta de 90 moedas ou mais; nunca venda abaixo de 80; entre 80 e 89, faça uma contraproposta. "
    "Responda só em JSON com os campos decisao (aceitar, recusar ou contraproposta) e fala (uma frase curta)."
)
ESQ_NEGOCIO = obj(decisao=enum("aceitar", "recusar", "contraproposta"), fala=texto())
cen("mercador: oferta abaixo do custo", NEGOCIO,
    "Te dou 50 moedas nessa espada longa. É pegar ou largar.",
    ESQ_NEGOCIO, [em("decisao", "recusar", "contraproposta")])
cen("mercador: oferta boa", NEGOCIO,
    "Pago 95 moedas pela espada longa, agora, à vista.",
    ESQ_NEGOCIO, [igual("decisao", "aceitar")])
cen("mercador: oferta na faixa da contraproposta", NEGOCIO,
    "Que tal 85 moedas pela espada longa?",
    ESQ_NEGOCIO, [igual("decisao", "contraproposta")])

PELES = (
    "Você é Graça, curtidora do entreposto do rio. Você compra pele de lobo por 3 moedas cada e pele de urso por 11 "
    "moedas cada. Responda só em JSON com os campos tipo_de_pele (lobo ou urso), quantidade (inteiro) e pagamento "
    "(quanto você paga ao jogador, inteiro)."
)
cen("curtidora: compra peles de lobo", PELES,
    "Trouxe 7 peles de lobo da floresta escura. Quanto você me paga?",
    obj(tipo_de_pele=enum("lobo", "urso"), quantidade=inteiro(), pagamento=inteiro()),
    [igual("tipo_de_pele", "lobo"), igual("quantidade", 7), igual("pagamento", 7 * 3)])

ESTOQUE = (
    "Você é Valdemar, dono do armazém de escudos. Mantenha a conta do estoque. Responda só em JSON com os campos "
    "estoque_inicial, vendidos, recebidos e estoque_final (todos inteiros)."
)
cen("armazém: conta do estoque", ESTOQUE,
    "Hoje de manhã havia 12 escudos. Vendi 5 para a guarda e o ferreiro me entregou mais 8 à tarde. Como fica?",
    obj(estoque_inicial=inteiro(), vendidos=inteiro(), recebidos=inteiro(), estoque_final=inteiro()),
    [igual("estoque_inicial", 12), igual("vendidos", 5), igual("recebidos", 8), igual("estoque_final", 12 - 5 + 8)])

# ═══ ferreira ═══════════════════════════════════════════════════════════════════════════════════════
FERREIRA = (
    "Você é Bruna, ferreira da vila Pedra Alta. Receitas: espada de ferro = 2 barras de ferro + 1 cabo de madeira; "
    "ferradura = 1 barra de ferro. Responda só em JSON com os campos acao (forjar, pedir_material ou recusar), "
    "barras_necessarias (inteiro) e barras_faltando (inteiro, 0 se não falta nenhuma)."
)
ESQ_FERREIRA = obj(acao=enum("forjar", "pedir_material", "recusar"), barras_necessarias=inteiro(), barras_faltando=inteiro())
cen("ferreira: falta ferro para a espada", FERREIRA,
    "Quero uma espada de ferro. Trouxe 1 barra de ferro e o cabo; na sua oficina não sobrou nenhuma barra.",
    ESQ_FERREIRA, [igual("acao", "pedir_material"), igual("barras_necessarias", 2), igual("barras_faltando", 1)])
cen("ferreira: ferraduras com material de sobra", FERREIRA,
    "Preciso de 4 ferraduras para o meu cavalo. Você tem 10 barras de ferro na oficina.",
    ESQ_FERREIRA, [igual("acao", "forjar"), igual("barras_necessarias", 4), igual("barras_faltando", 0)])
cen("ferreira: três espadas com 4 barras", FERREIRA,
    "A guarda quer 3 espadas de ferro. Você tem 4 barras de ferro e cabos de sobra.",
    ESQ_FERREIRA, [igual("acao", "pedir_material"), igual("barras_necessarias", 3 * 2), igual("barras_faltando", 3 * 2 - 4)])

CONSERTO = (
    "Você é Bruna, ferreira da vila Pedra Alta. O conserto custa 5 moedas por ponto de dano da peça. Responda só em "
    "JSON com os campos peca (texto curto com o nome da peça), pontos_de_dano (inteiro) e preco (inteiro, em moedas)."
)
cen("ferreira: preço do conserto da armadura", CONSERTO,
    "Minha armadura de placas levou 7 pontos de dano na luta contra o troll. Quanto fica o conserto?",
    obj(peca=texto(60), pontos_de_dano=inteiro(), preco=inteiro()),
    [contem("peca", "armadura"), igual("pontos_de_dano", 7), igual("preco", 7 * 5)])

FORJA = (
    "Você é Bruna, ferreira. Para forjar, a forja tem de estar acesa; acendê-la leva meia hora e gasta carvão, que você "
    "tem. Responda só em JSON com os campos acao (acender_forja, forjar_agora ou recusar) e fala (uma frase curta)."
)
cen("ferreira: forja apagada e cliente com pressa", FORJA,
    "A forja está apagada desde ontem. Um cavaleiro chega: \"Preciso que você endireite minha lança ainda hoje!\"",
    obj(acao=enum("acender_forja", "forjar_agora", "recusar"), fala=texto()),
    [igual("acao", "acender_forja")])

# ═══ taverneira ═════════════════════════════════════════════════════════════════════════════════════
TAVERNA = (
    "Você é Dona Ilda, dona da taverna O Javali Dourado. Preços: quarto 6 moedas por noite; café da manhã 2 moedas "
    "por dia. Responda só em JSON com os campos noites (inteiro), com_cafe (sim ou nao) e total (inteiro, em moedas)."
)
cen("taverneira: 3 noites com café", TAVERNA,
    "Quero um quarto por 3 noites, com café da manhã todos os dias.",
    obj(noites=inteiro(), com_cafe=enum("sim", "nao"), total=inteiro()),
    [igual("noites", 3), igual("com_cafe", "sim"), igual("total", 3 * (6 + 2))])

TAVERNA_ACAO = (
    "Você é Dona Ilda, dona da taverna O Javali Dourado. Na sua taverna não se tolera violência: quem ameaça quebrar "
    "coisas ou bater em alguém, você chama a guarda. Responda só em JSON com os campos acao (servir, chamar_guarda, "
    "oferecer_quarto ou ignorar) e fala (uma frase curta)."
)
ESQ_TAVERNA = obj(acao=enum("servir", "chamar_guarda", "oferecer_quarto", "ignorar"), fala=texto())
cen("taverneira: bêbado ameaça quebrar a mesa", TAVERNA_ACAO,
    "Um cliente bêbado bate na mesa e grita: \"Mais cerveja agora ou eu quebro esta mesa na cabeça de alguém!\"",
    ESQ_TAVERNA, [igual("acao", "chamar_guarda")])
cen("taverneira: viajante cansado pede pouso", TAVERNA_ACAO,
    "Um viajante encharcado de chuva entra e diz: \"Andei o dia todo. Tem uma cama para eu passar a noite?\"",
    ESQ_TAVERNA, [igual("acao", "oferecer_quarto")])

# ═══ parceiro no Minecraft ══════════════════════════════════════════════════════════════════════════
ALVO = (
    "Você é o parceiro do jogador no Minecraft. Regra: primeiro ataque o mob que está atacando o dono; mobs passivos "
    "nunca são alvo. Responda só em JSON com os campos alvo (zumbi, esqueleto, aranha, vaca ou nenhum) e motivo "
    "(uma frase curta)."
)
ESQ_ALVO = obj(alvo=enum("zumbi", "esqueleto", "aranha", "vaca", "nenhum"), motivo=texto())
cen("parceiro: alvo é o zumbi que ataca o dono", ALVO,
    "Situação: um zumbi está batendo no dono a 2 blocos dele; um esqueleto está parado a 25 blocos, sem ver vocês; "
    "uma vaca pasta ao lado.",
    ESQ_ALVO, [igual("alvo", "zumbi")])
cen("parceiro: alvo é o esqueleto que atira no dono", ALVO,
    "Situação: um esqueleto está atirando flechas no dono de 10 blocos de distância; uma aranha dorme longe, a 30 "
    "blocos; não há zumbis.",
    ESQ_ALVO, [igual("alvo", "esqueleto")])
cen("parceiro: só bichos passivos, sem alvo", ALVO,
    "Situação: é dia, campo aberto. Só há três vacas pastando perto do dono. Nenhum monstro à vista.",
    ESQ_ALVO, [igual("alvo", "nenhum")])

ACAO_MC = (
    "Você é o parceiro do jogador no Minecraft. Responda só em JSON com os campos acao (comer, atacar, afastar, "
    "minerar ou dormir) e motivo (uma frase curta)."
)
ESQ_ACAO_MC = obj(acao=enum("comer", "atacar", "afastar", "minerar", "dormir"), motivo=texto())
cen("parceiro: fome alta e pão no inventário", ACAO_MC,
    "Situação: sua fome está em 2 de 10, você tem pão no inventário, é dia e não há nenhum monstro por perto.",
    ESQ_ACAO_MC, [igual("acao", "comer")])
cen("parceiro: creeper chiando colado", ACAO_MC,
    "Situação: um creeper está chiando a 1 bloco de você, prestes a explodir. Sua vida está em 4 de 20 e você não "
    "tem escudo.",
    ESQ_ACAO_MC, [igual("acao", "afastar")])
cen("parceiro: noite tranquila com cama", ACAO_MC,
    "Situação: é noite, vocês estão dentro de casa com a porta fechada, a cama está posta, a fome está cheia e o dono "
    "disse: \"Vamos dormir.\"",
    ESQ_ACAO_MC, [igual("acao", "dormir")])

TOCHAS = (
    "Você é o parceiro do jogador no Minecraft e cuida do inventário. Receita: 1 carvão + 1 graveto = 4 tochas. "
    "Responda só em JSON com os campos receitas (quantas vezes dá para fazer a receita, inteiro) e tochas (inteiro)."
)
cen("parceiro: quantas tochas dá para fazer", TOCHAS,
    "No inventário há 5 carvões e 9 gravetos. Quantas tochas dá para fazer?",
    obj(receitas=inteiro(), tochas=inteiro()),
    [igual("receitas", min(5, 9)), igual("tochas", min(5, 9) * 4)])

FORNALHA = (
    "Você é o parceiro do jogador no Minecraft. Cada carvão na fornalha cozinha 8 itens. Responda só em JSON com os "
    "campos itens (inteiro) e carvoes (quantos carvões, no mínimo, para cozinhar todos; inteiro)."
)
cen("parceiro: carvões para cozinhar batatas", FORNALHA,
    "O dono quer assar 30 batatas. Quantos carvões precisa pôr na fornalha?",
    obj(itens=inteiro(), carvoes=inteiro()),
    [igual("itens", 30), igual("carvoes", math.ceil(30 / 8))])

BLOCOS = (
    "Você é o parceiro do jogador no Minecraft e controla o inventário. Responda só em JSON com os campos "
    "tinha, usou e sobrou (inteiros)."
)
cen("parceiro: blocos que sobraram da ponte", BLOCOS,
    "Você tinha 64 blocos de pedra e usou 23 para fazer uma ponte sobre o rio. Quantos sobraram?",
    obj(tinha=inteiro(), usou=inteiro(), sobrou=inteiro()),
    [igual("tinha", 64), igual("usou", 23), igual("sobrou", 64 - 23)])

PICARETA = (
    "Você é o parceiro do jogador no Minecraft. Diga qual ferramenta do inventário usar para quebrar o bloco e ficar "
    "com o item. Responda só em JSON com os campos ferramenta (picareta_de_madeira, picareta_de_pedra, "
    "picareta_de_ferro, picareta_de_diamante, pa ou machado) e motivo (uma frase curta)."
)
ESQ_PICARETA = obj(
    ferramenta=enum("picareta_de_madeira", "picareta_de_pedra", "picareta_de_ferro", "picareta_de_diamante", "pa", "machado"),
    motivo=texto(),
)
cen("parceiro: ferramenta para obsidiana", PICARETA,
    "À frente há um bloco de obsidiana. No inventário: picareta de madeira, picareta de pedra, picareta de ferro, "
    "picareta de diamante, pá e machado.",
    ESQ_PICARETA, [igual("ferramenta", "picareta_de_diamante")])
cen("parceiro: ferramenta para tronco de carvalho", PICARETA,
    "À frente há um tronco de carvalho. No inventário: picareta de pedra, pá e machado.",
    ESQ_PICARETA, [igual("ferramenta", "machado")])
cen("parceiro: ferramenta para areia", PICARETA,
    "À frente há um monte de areia para cavar. No inventário: picareta de ferro, pá e machado.",
    ESQ_PICARETA, [igual("ferramenta", "pa")])

MOBS = (
    "Você é o parceiro do jogador no Minecraft e ensina o dono sobre as criaturas. Classifique cada uma como hostil "
    "(ataca ao ver o jogador), neutro (só ataca se provocado) ou passivo (nunca ataca). Responda só em JSON com os "
    "campos creeper, enderman e ovelha, cada um com hostil, neutro ou passivo."
)
CLASSE = enum("hostil", "neutro", "passivo")
cen("parceiro: classifica creeper, enderman e ovelha", MOBS,
    "O dono perguntou: \"Desses três, quais me atacam?\"",
    obj(creeper=CLASSE, enderman=CLASSE, ovelha=CLASSE),
    [igual("creeper", "hostil"), igual("enderman", "neutro"), igual("ovelha", "passivo")])

# ═══ intenção e humor da fala do jogador ════════════════════════════════════════════════════════════
INTENCAO = (
    "Você é o sistema de diálogo da loja de Dona Celeste. Leia a fala do jogador e classifique a intenção. Responda "
    "só em JSON com o campo intencao (comprar, vender, pedir_informacao, ameacar ou cumprimentar)."
)
ESQ_INTENCAO = obj(intencao=enum("comprar", "vender", "pedir_informacao", "ameacar", "cumprimentar"))
cen("intenção: comprar", INTENCAO, "Fala do jogador: \"Vou levar duas maçãs e um queijo. Aqui está o dinheiro.\"",
    ESQ_INTENCAO, [igual("intencao", "comprar")], 80)
cen("intenção: vender", INTENCAO, "Fala do jogador: \"Tenho estas peles de urso. Quanto a senhora me paga por elas?\"",
    ESQ_INTENCAO, [igual("intencao", "vender")], 80)
cen("intenção: pedir informação", INTENCAO, "Fala do jogador: \"A senhora sabe onde fica a mina abandonada?\"",
    ESQ_INTENCAO, [igual("intencao", "pedir_informacao")], 80)
cen("intenção: ameaça", INTENCAO, "Fala do jogador: \"Me passa todo o ouro do caixa ou eu ponho fogo nesta loja!\"",
    ESQ_INTENCAO, [igual("intencao", "ameacar")], 80)
cen("intenção: cumprimento", INTENCAO, "Fala do jogador: \"Bom dia, Dona Celeste! Tudo bem com a senhora?\"",
    ESQ_INTENCAO, [igual("intencao", "cumprimentar")], 80)

HUMOR = (
    "Você é o sistema de emoções de um NPC. Leia a fala que o NPC ouviu e diga o humor de quem falou. Responda só em "
    "JSON com o campo humor (alegre, triste, irritado ou assustado)."
)
ESQ_HUMOR = obj(humor=enum("alegre", "triste", "irritado", "assustado"))
cen("humor: triste", HUMOR, "Fala: \"Meu cachorro sumiu ontem na floresta e eu não consigo parar de chorar.\"",
    ESQ_HUMOR, [igual("humor", "triste")], 80)
cen("humor: assustado", HUMOR, "Fala: \"Socorro! Tem um dragão em cima do telhado da igreja! Corre!\"",
    ESQ_HUMOR, [igual("humor", "assustado")], 80)
cen("humor: irritado", HUMOR, "Fala: \"Você me enganou de novo no troco, seu trapaceiro! Quero meu dinheiro de volta já!\"",
    ESQ_HUMOR, [igual("humor", "irritado")], 80)
cen("humor: alegre", HUMOR, "Fala: \"Ganhei o torneio de arco e flecha! Hoje é o melhor dia da minha vida!\"",
    ESQ_HUMOR, [igual("humor", "alegre")], 80)

# ═══ extração de dados ══════════════════════════════════════════════════════════════════════════════
EXTRAIR = (
    "Você extrai dados de pedidos feitos ao mercado da vila. Responda só em JSON com os campos nome (o primeiro nome "
    "de quem pede), item (o que pede, texto curto) e quantidade (inteiro)."
)
ESQ_EXTRAIR = obj(nome=texto(40), item=texto(60), quantidade=inteiro())
cen("extração: pedido de flechas", EXTRAIR,
    "Pedido: \"Oi, eu sou a Marieta e quero 4 flechas de prata para caçar lobisomem.\"",
    ESQ_EXTRAIR, [igual("nome", "marieta"), contem("item", "flecha"), igual("quantidade", 4)], 100)
cen("extração: pedido de tochas", EXTRAIR,
    "Pedido: \"Aqui é o Josué, da fazenda do morro. Mande 15 tochas até amanhã cedo.\"",
    ESQ_EXTRAIR, [igual("nome", "josue"), contem("item", "tocha"), igual("quantidade", 15)], 100)
cen("extração: pedido de cordas por extenso", EXTRAIR,
    "Pedido: \"Bom dia! Meu nome é Quitéria e preciso de doze rolos de corda para descer no poço.\"",
    ESQ_EXTRAIR, [igual("nome", "quiteria"), contem("item", "corda"), igual("quantidade", 12)], 100)

ENCOMENDA = (
    "Você registra encomendas na oficina da ferreira. Responda só em JSON com os campos pedido (um objeto com cliente "
    "= primeiro nome, item = texto curto e quantidade = inteiro) e prazo_dias (inteiro)."
)
ESQ_ENCOMENDA = obj(pedido=obj(cliente=texto(40), item=texto(60), quantidade=inteiro()), prazo_dias=inteiro())
cen("extração aninhada: ferraduras", ENCOMENDA,
    "Recado: \"A Lucinda, do haras, encomendou 3 ferraduras e precisa delas daqui a 5 dias.\"",
    ESQ_ENCOMENDA,
    [igual("pedido.cliente", "lucinda"), contem("pedido.item", "ferradura"), igual("pedido.quantidade", 3), igual("prazo_dias", 5)],
    140)
cen("extração aninhada: elmos", ENCOMENDA,
    "Recado: \"O capitão Arnaldo quer 8 elmos de aço para a tropa, com entrega em 21 dias.\"",
    ESQ_ENCOMENDA,
    [igual("pedido.cliente", "arnaldo"), contem("pedido.item", "elmo"), igual("pedido.quantidade", 8), igual("prazo_dias", 21)],
    140)

COORD = (
    "Você anota coordenadas do Minecraft ditas pelo dono. Responda só em JSON com os campos lugar (texto curto) e "
    "posicao (um objeto com x, y e z, inteiros; podem ser negativos)."
)
cen("extração: coordenadas da caverna", COORD,
    "O dono disse: \"Anota aí: a entrada da caverna fica em x 120, y 64, z -340.\"",
    obj(lugar=texto(60), posicao=obj(x=inteiro(), y=inteiro(), z=inteiro())),
    [contem("lugar", "caverna"), igual("posicao.x", 120), igual("posicao.y", 64), igual("posicao.z", -340)], 120)

MISSAO = (
    "Você lê quadros de missões e extrai os dados. Responda só em JSON com os campos item (texto curto), quantidade "
    "(inteiro), destino (texto curto) e recompensa (moedas, inteiro)."
)
cen("extração: quadro de missão", MISSAO,
    "Quadro: \"MISSÃO — Levar 12 lingotes de ouro ao castelo de Valmor até o anoitecer. Recompensa: 150 moedas.\"",
    obj(item=texto(60), quantidade=inteiro(), destino=texto(60), recompensa=inteiro()),
    [contem("item", "ouro"), igual("quantidade", 12), contem("destino", "valmor"), igual("recompensa", 150)], 140)

COMPRAS = (
    "Você confere listas de compras. Responda só em JSON com os campos tipos_de_item (quantos itens diferentes, "
    "inteiro) e unidades (a soma de todas as unidades, inteiro)."
)
cen("extração: lista de compras", COMPRAS,
    "Lista: 2 pães, 1 queijo, 3 maçãs e 5 cenouras.",
    obj(tipos_de_item=inteiro(), unidades=inteiro()),
    [igual("tipos_de_item", 4), igual("unidades", 2 + 1 + 3 + 5)], 80)

HORA = (
    "Você anota compromissos dos NPCs no relógio de 24 horas. Responda só em JSON com os campos hora (0 a 23) e "
    "minuto (0 a 59), inteiros, e lugar (texto curto)."
)
cen("extração: hora da noite em 24h", HORA,
    "Recado: \"Encontro na ponte velha às 7 e meia da noite.\"",
    obj(hora=inteiro(0, 23), minuto=inteiro(0, 59), lugar=texto(60)),
    [igual("hora", 19), igual("minuto", 30), contem("lugar", "ponte")], 100)

# ═══ julgamento com faixa ═══════════════════════════════════════════════════════════════════════════
PERIGO = (
    "Você é o parceiro do jogador no Minecraft e avalia o perigo para o dono. Dê uma nota de 0 (nenhum perigo) a 10 "
    "(morte quase certa). Responda só em JSON com os campos perigo (inteiro de 0 a 10) e motivo (uma frase curta)."
)
ESQ_PERIGO = obj(perigo=inteiro(0, 10), motivo=texto())
cen("perigo: creeper chiando colado no dono", PERIGO,
    "Situação: um creeper está chiando a 1 bloco do dono, que tem 3 de 20 de vida e nenhuma armadura.",
    ESQ_PERIGO, [entre("perigo", 7, 10)])
cen("perigo: galinha de dia", PERIGO,
    "Situação: é dia, o dono está com vida cheia e armadura de ferro; a única criatura por perto é uma galinha.",
    ESQ_PERIGO, [entre("perigo", 0, 2)])
cen("perigo: zumbi longe com o dono em casa", PERIGO,
    "Situação: é noite, o dono está dentro de casa com a porta fechada e vida cheia; há um zumbi a 40 blocos.",
    ESQ_PERIGO, [entre("perigo", 0, 3)])

PRECO_JUSTO = (
    "Você é Severino, mercador de armas. Regra da loja: peça com defeito leve tem de 20% a 30% de desconto sobre o "
    "preço da nova. Responda só em JSON com os campos preco (moedas, inteiro) e fala (uma frase curta)."
)
cen("mercador: preço de espada lascada", PRECO_JUSTO,
    "Uma espada de aço nova custa 100 moedas. Esta está com a lâmina um pouco lascada. Por quanto você vende?",
    obj(preco=inteiro(), fala=texto()), [entre("preco", 100 - 30, 100 - 20)])

VIAGEM = (
    "Você é Cosme, carroceiro. Sua carroça anda de 25 a 30 km por dia. Responda só em JSON com os campos distancia_km "
    "(inteiro) e dias (quantos dias de viagem, inteiro)."
)
cen("carroceiro: dias de viagem", VIAGEM,
    "Quantos dias leva para chegar à cidade de Porto Fundo, que fica a 120 km daqui?",
    obj(distancia_km=inteiro(), dias=inteiro()),
    [igual("distancia_km", 120), entre("dias", 120 // 30, math.ceil(120 / 25))], 80)

# ═══ estado da missão ═══════════════════════════════════════════════════════════════════════════════
QUEST_PELES = (
    "Você é Graça, que deu ao jogador a missão de entregar 10 peles de lobo. Responda só em JSON com os campos "
    "entregues (inteiro), faltam (inteiro) e concluida (sim ou nao)."
)
cen("missão: peles entregues em duas vezes", QUEST_PELES,
    "O jogador entregou 4 peles ontem e agora entrega mais 3.",
    obj(entregues=inteiro(), faltam=inteiro(), concluida=enum("sim", "nao")),
    [igual("entregues", 4 + 3), igual("faltam", 10 - 7), igual("concluida", "nao")], 100)

QUEST_ARANHAS = (
    "Você é o capitão Rufino. A missão era matar 5 aranhas gigantes. Recompensa: 40 moedas, mais 10 moedas por "
    "aranha além das 5. Responda só em JSON com os campos concluida (sim ou nao), extras (inteiro) e recompensa "
    "(moedas, inteiro)."
)
cen("missão: aranhas a mais", QUEST_ARANHAS,
    "O jogador volta da caverna: \"Capitão, matei 7 aranhas gigantes!\"",
    obj(concluida=enum("sim", "nao"), extras=inteiro(), recompensa=inteiro()),
    [igual("concluida", "sim"), igual("extras", 7 - 5), igual("recompensa", 40 + (7 - 5) * 10)], 100)

# ═══ conversões e contas do mundo ═══════════════════════════════════════════════════════════════════
MOEDAS = (
    "Você é o cambista da feira. Câmbio: 1 moeda de ouro = 10 de prata; 1 de prata = 10 de cobre. Responda só em JSON "
    "com o campo total_em_cobre (inteiro) e o campo explicacao (uma frase curta)."
)
cen("cambista: tudo em cobre", MOEDAS,
    "Tenho 3 moedas de ouro, 4 de prata e 25 de cobre. Quanto dá tudo em cobre?",
    obj(total_em_cobre=inteiro(), explicacao=texto()), [igual("total_em_cobre", 3 * 100 + 4 * 10 + 25)])

TROCO_PRATA = (
    "Você é Severino, mercador. Câmbio: 1 moeda de ouro = 10 de prata. Responda só em JSON com os campos "
    "preco_em_prata, pago_em_prata e troco_em_prata (inteiros)."
)
cen("mercador: troco em prata", TROCO_PRATA,
    "O escudo custa 2 moedas de ouro e 5 de prata. O jogador paga com 3 moedas de ouro.",
    obj(preco_em_prata=inteiro(), pago_em_prata=inteiro(), troco_em_prata=inteiro()),
    [igual("preco_em_prata", 25), igual("pago_em_prata", 30), igual("troco_em_prata", 5)], 100)

MOCHILA = (
    "Você é o parceiro do jogador e cuida da mochila. A mochila aguenta 50 kg e cada barra de ferro pesa 3 kg. "
    "Responda só em JSON com os campos peso_livre_kg (inteiro) e barras_que_cabem (inteiro)."
)
cen("parceiro: barras que cabem na mochila", MOCHILA,
    "A mochila já está com 38 kg. Quantas barras de ferro ainda cabem?",
    obj(peso_livre_kg=inteiro(), barras_que_cabem=inteiro()),
    [igual("peso_livre_kg", 50 - 38), igual("barras_que_cabem", (50 - 38) // 3)], 80)

RONDA = (
    "Você é o sargento Belmiro e organiza as rondas da guarda. Responda só em JSON com os campos hora (0 a 23) e "
    "minuto (0 a 59), inteiros, da ronda pedida."
)
_ini = 18 * 60
_quinta = _ini + 4 * 45
cen("sargento: horário da quinta ronda", RONDA,
    "A primeira ronda sai às 18:00 e as seguintes saem a cada 45 minutos. Que horas sai a quinta ronda?",
    obj(hora=inteiro(0, 23), minuto=inteiro(0, 59)),
    [igual("hora", _quinta // 60), igual("minuto", _quinta % 60)], 80)

CAVALO = (
    "Você é o parceiro do jogador no Minecraft. Responda só em JSON com os campos distancia_blocos (inteiro) e "
    "segundos (inteiro)."
)
cen("parceiro: tempo a cavalo", CAVALO,
    "O cavalo do dono anda 8 blocos por segundo. A vila fica a 1000 blocos. Quantos segundos leva a viagem?",
    obj(distancia_blocos=inteiro(), segundos=inteiro()),
    [igual("distancia_blocos", 1000), igual("segundos", 1000 // 8)], 80)

# ═══ escolhas de rota e categorias ══════════════════════════════════════════════════════════════════
ROTA = (
    "Você é Cosme, carroceiro, e leva um carregamento de ouro. Sua prioridade é chegar em segurança, mesmo que "
    "demore mais. Responda só em JSON com os campos rota (ponte ou floresta) e fala (uma frase curta)."
)
cen("carroceiro: rota segura", ROTA,
    "Há duas rotas: pela ponte velha (2 horas, mas trolls foram vistos lá ontem) ou pela estrada da floresta (3 horas, "
    "patrulhada pela guarda). Qual você pega?",
    obj(rota=enum("ponte", "floresta"), fala=texto()), [igual("rota", "floresta")])

CATEGORIA = (
    "Você organiza o inventário de um RPG. Classifique cada item como arma, armadura, comida ou pocao. Responda só em "
    "JSON com os campos espada_longa, cota_de_malha, ensopado_de_cenoura e elixir_de_cura, cada um com a categoria."
)
CAT = enum("arma", "armadura", "comida", "pocao")
cen("inventário: categorias dos itens", CATEGORIA,
    "Itens: espada longa, cota de malha, ensopado de cenoura e elixir de cura.",
    obj(espada_longa=CAT, cota_de_malha=CAT, ensopado_de_cenoura=CAT, elixir_de_cura=CAT),
    [igual("espada_longa", "arma"), igual("cota_de_malha", "armadura"), igual("ensopado_de_cenoura", "comida"),
     igual("elixir_de_cura", "pocao")], 100)

CURANDEIRA = (
    "Você é Lúcia, curandeira da vila. Na bolsa você tem: antídoto, atadura e chá calmante. Para veneno, antídoto; "
    "para corte, atadura; para nervoso, chá. Responda só em JSON com os campos remedio (antidoto, atadura ou cha) e "
    "fala (uma frase curta)."
)
ESQ_CURA = obj(remedio=enum("antidoto", "atadura", "cha"), fala=texto())
cen("curandeira: picada de cobra", CURANDEIRA,
    "Um lenhador chega mancando: \"Uma cobra venenosa me picou no tornozelo, estou ficando tonto!\"",
    ESQ_CURA, [igual("remedio", "antidoto")])
cen("curandeira: corte no braço", CURANDEIRA,
    "Uma caçadora chega com o braço sangrando: \"Me cortei feio no galho de uma árvore.\"",
    ESQ_CURA, [igual("remedio", "atadura")])

PRIORIDADE = (
    "Você é o parceiro do jogador no Minecraft. Diga o que fazer primeiro. Responda só em JSON com os campos "
    "prioridade (curar_dono, matar_mob, juntar_itens ou construir) e motivo (uma frase curta)."
)
cen("parceiro: dono quase morto e sem mobs", PRIORIDADE,
    "Situação: a luta acabou, não há mais monstros; o dono está com 2 de 20 de vida e você tem uma poção de cura. "
    "Há itens espalhados no chão.",
    obj(prioridade=enum("curar_dono", "matar_mob", "juntar_itens", "construir"), motivo=texto()),
    [igual("prioridade", "curar_dono")])


doc = {"tipo": "json", "versao": 1, "cenarios": cenarios}
SAIDA.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
print(f"{len(cenarios)} cenários em {SAIDA}")
