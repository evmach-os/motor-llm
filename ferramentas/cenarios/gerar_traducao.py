"""Gera nucleo/comparacao/cenarios/traducao.json (PT→EN e EN→PT, textos de jogo).

Cada cenário guarda aqui uma tradução de referência (só no gerador): o gerador confere que todos os `contem_todos`
e ao menos um de cada `contem_algum` aparecem nela, e que nenhum `nao_contem` aparece.
"""
import json
import unicodedata
from pathlib import Path

# ferramentas/cenarios/ → raiz do motor-llm → nucleo/comparacao/cenarios/
SAIDA = Path(__file__).resolve().parents[2] / "nucleo" / "comparacao" / "cenarios" / "traducao.json"
PEDIDO_EN = "Traduza para o inglês e responda só com a tradução: "
PEDIDO_PT = "Traduza para o português do Brasil e responda só com a tradução: "


def normalizar(t: str) -> str:
    t = unicodedata.normalize("NFD", t.lower())
    t = "".join(c for c in t if unicodedata.category(c) != "Mn")
    return " ".join(t.split())


# (titulo, origem, referência, contem_todos, [grupos contem_algum], nao_contem)
PT_EN = [
    ("missão: peles de lobo", "Traga dez peles de lobo para a ferreira da vila.",
     "Bring ten wolf pelts to the village blacksmith.",
     ["wolf"], [["ten", "10"], ["pelt", "skin", "hide", "fur"], ["smith", "forger"]], ["peles", "lobo", "ferreira"]),
    ("aviso: lava atrás da parede", "Cuidado: há lava atrás desta parede.",
     "Careful: there is lava behind this wall.",
     ["wall", "behind"], [["careful", "caution", "beware", "watch out", "warning"]], ["cuidado", "parede", "atras"]),
    ("item: espada quebrada", "A espada de ferro está quebrada e precisa de conserto.",
     "The iron sword is broken and needs repair.",
     ["iron", "sword"], [["broken", "shattered", "damaged", "cracked"], ["repair", "fix", "mend"]], ["espada", "ferro", "quebrada"]),
    ("evento: baú de moedas", "Você encontrou um baú cheio de moedas de ouro!",
     "You found a chest full of gold coins!",
     ["gold"], [["found", "find", "discover"], ["chest", "trunk", "coffer"], ["coin", "gold piece"]], ["moedas", "cheio", "encontrou"]),
    ("guarda: portão fecha", "O portão da cidade fecha ao pôr do sol.",
     "The city gate closes at sunset.",
     ["gate"], [["sunset", "sundown", "dusk", "sun sets", "sun goes down", "nightfall"], ["close", "shut"]],
     ["portao", "cidade", "fecha"]),
    ("missão: derrotar o dragão", "Missão: derrote o dragão que vive na Montanha Rubra.",
     "Quest: defeat the dragon that lives on the Red Mountain.",
     ["dragon"], [["defeat", "slay", "kill", "vanquish", "beat"], ["quest", "mission"]], ["derrote", "dragao", "missao"]),
    ("item: poção de vida", "Beba esta poção para recuperar sua vida.",
     "Drink this potion to restore your health.",
     ["drink", "potion"], [["health", "life", "hp", "hit points"], ["restore", "recover", "regain", "heal", "replenish", "refill"]],
     ["beba", "pocao", "recuperar"]),
    ("mercador: só prata", "O mercador só aceita prata, não aceita cobre.",
     "The merchant only accepts silver, not copper.",
     ["silver", "copper"], [["merchant", "trader", "vendor", "dealer", "shopkeeper"]], ["prata", "cobre", "mercador"]),
    ("interface: inventário cheio", "Seu inventário está cheio.",
     "Your inventory is full.",
     ["inventory", "full"], [], ["cheio", "inventario"]),
    ("dica: zumbis e o sol", "Os zumbis queimam quando o sol nasce.",
     "Zombies burn when the sun rises.",
     ["zombie", "sun"], [["burn", "fire", "flame"]], ["zumbis", "queimam", "nasce"]),
    ("dica: olhar do enderman", "Não olhe nos olhos do enderman, ou ele vai atacar.",
     "Don't look into the enderman's eyes, or he will attack.",
     ["eyes", "attack"], [["look", "stare", "gaze"]], ["olhe", "olhos", "atacar"]),
    ("parceiro: precisa de flechas", "Preciso de mais flechas antes de enfrentar os esqueletos.",
     "I need more arrows before facing the skeletons.",
     ["arrow", "skeleton", "before"], [], ["flechas", "esqueletos", "preciso"]),
    ("taverna: cardápio", "A taverna serve ensopado de cordeiro e hidromel.",
     "The tavern serves lamb stew and mead.",
     ["lamb", "stew"], [["mead", "hydromel"]], ["ensopado", "cordeiro", "hidromel"]),
    ("interface: salvando o jogo", "Salvando o jogo. Não desligue o console.",
     "Saving the game. Do not turn off the console.",
     ["saving", "game"], [["turn off", "switch off", "shut down", "power off", "unplug", "turn the console off", "switch the console off"]],
     ["salvando", "jogo", "desligue"]),
    ("guarda: salvo-conduto", "O guarda pediu o salvo-conduto com o selo do barão.",
     "The guard asked for the safe-conduct with the baron's seal.",
     ["guard", "seal", "baron"], [], ["selo", "barao", "pediu"]),
    ("mineração: camada funda", "Cave até a camada mais funda para achar diamantes.",
     "Dig down to the deepest layer to find diamonds.",
     ["diamond"], [["dig", "mine", "excavate", "tunnel"], ["deep", "lowest", "bottom"]], ["diamantes", "camada", "achar"]),
    ("parceiro: pouca vida", "Seu companheiro está com pouca vida. Dê uma maçã a ele.",
     "Your companion is low on health. Give him an apple.",
     ["apple", "give"], [["companion", "partner", "friend", "ally", "buddy", "mate"], ["health", "life", "hp"]],
     ["maca", "companheiro", "pouca"]),
    ("aviso: ponte frágil", "A ponte de madeira vai cair se três pessoas passarem juntas.",
     "The wooden bridge will collapse if three people cross together.",
     ["bridge", "three", "wood"], [["collapse", "fall", "break", "give way"]], ["ponte", "madeira", "juntas"]),
    ("missão: recompensa", "Recompensa: 50 moedas de ouro e um anel mágico.",
     "Reward: 50 gold coins and a magic ring.",
     ["reward", "gold", "ring", "magic"], [], ["recompensa", "anel", "moedas"]),
    ("loja: bruxa do pântano", "A bruxa do pântano vende poções de veneno.",
     "The swamp witch sells poison potions.",
     ["witch", "poison", "sell"], [["swamp", "marsh", "bog", "fen"]], ["bruxa", "pantano", "veneno"]),
    ("dica: experiência à noite", "Ganhe experiência derrotando monstros à noite.",
     "Gain experience by defeating monsters at night.",
     ["experience", "monster", "night"], [], ["ganhe", "derrotando", "noite"]),
    ("porto: partida do navio", "O navio parte amanhã ao meio-dia.",
     "The ship leaves tomorrow at noon.",
     ["tomorrow"], [["ship", "boat", "vessel"], ["noon", "midday", "12"]], ["navio", "amanha", "meio-dia"]),
    ("dica: abrigo antes da noite", "Construa um abrigo antes que a noite chegue.",
     "Build a shelter before night comes.",
     ["build", "shelter", "night"], [], ["construa", "abrigo", "noite"]),
    ("aldeão: esmeraldas insuficientes", "Você não tem esmeraldas suficientes para essa troca.",
     "You don't have enough emeralds for this trade.",
     ["emerald", "enough"], [["trade", "exchange", "deal", "barter", "transaction"]], ["esmeraldas", "suficientes", "troca"]),
    ("bestiário: aranha venenosa", "A aranha venenosa se esconde na caverna escura.",
     "The poisonous spider hides in the dark cave.",
     ["spider", "dark"], [["hid", "lurk", "conceal", "lies in wait"], ["cave", "cavern"], ["poison", "venom"]], ["aranha", "escura", "esconde"]),
]

EN_PT = [
    ("missão: lingotes de ferro", "The blacksmith needs five iron ingots to forge your sword.",
     "O ferreiro precisa de cinco lingotes de ferro para forjar sua espada.",
     ["ferro", "espad"], [["cinco", "5"], ["lingote", "barra"]], ["iron", "sword", "blacksmith"]),
    ("aviso: creeper atrás", "Watch out! A creeper is right behind you.",
     "Cuidado! Tem um creeper bem atrás de você.",
     ["atras"], [["cuidado", "atencao", "olha", "fique atento", "fique esperto"]], ["behind", "watch out"]),
    ("interface: escudo destruído", "Your shield has been destroyed.",
     "Seu escudo foi destruído.",
     ["escudo", "destru"], [], ["shield", "destroyed"]),
    ("missão concluída: filha do moleiro", "Quest completed: you rescued the miller's daughter.",
     "Missão concluída: você resgatou a filha do moleiro.",
     ["filha"], [["missao", "tarefa", "quest", "busca", "demanda"], ["resgat", "salv"], ["moleiro", "moendeiro"],
                 ["conclu", "complet", "cumprid", "finaliz"]], ["daughter", "rescued", "completed"]),
    ("estalagem: preço da noite", "The inn charges five gold coins per night.",
     "A estalagem cobra cinco moedas de ouro por noite.",
     ["ouro", "noite"], [["moeda"], ["cinco", "5"], ["estalagem", "pousada", "hospedaria", "taverna", "albergue", "hospedagem"]],
     ["gold", "night", "coins"]),
    ("dica: endermen e água", "Endermen hate water. Stand in the rain if one attacks you.",
     "Endermen odeiam água. Fique na chuva se um deles te atacar.",
     ["agua", "chuva"], [["odei", "detest"]], ["water", "rain", "attacks"]),
    ("dica: não cave para baixo", "Do not dig straight down.",
     "Não cave reto para baixo.",
     ["baixo"], [["nao"], ["cav", "escav"], ["reto", "diret", "vertical"]], ["straight", "down"]),
    ("alarme: vila sob ataque", "The village is under attack! Grab your bow and follow me.",
     "A vila está sob ataque! Pegue seu arco e me siga.",
     ["arco"], [["vila", "aldeia", "vilarejo"], ["ataque", "atacad"], ["sig", "acompanh"]], ["village", "follow"]),
    ("item: visão noturna", "This potion grants night vision for three minutes.",
     "Esta poção concede visão noturna por três minutos.",
     ["visao", "minutos"], [["tres", "3"], ["notur", "noite"], ["pocao", "elixir"]], ["night", "vision", "grants"]),
    ("lore: o velho mago", "The old wizard lives in the tower beyond the swamp.",
     "O velho mago vive na torre além do pântano.",
     ["torre"], [["pantano", "brejo", "charco"], ["mago", "feiticeiro", "bruxo"], ["velho", "antigo", "idoso"]],
     ["wizard", "tower", "swamp"]),
    ("interface: abrir inventário", "Press E to open your inventory.",
     "Pressione E para abrir seu inventário.",
     ["inventario", "abrir"], [["pression", "aperte", "tecle", "clique", "toque"]], ["open", "inventory"]),
    ("aldeã: ovelhas perdidas", "I lost my sheep near the river. Can you help me find them?",
     "Perdi minhas ovelhas perto do rio. Pode me ajudar a encontrá-las?",
     ["ovelha", "rio", "ajud"], [], ["sheep", "river", "help"]),
    ("dica: esqueletos e escudo", "Skeletons shoot arrows from far away. Use your shield.",
     "Esqueletos atiram flechas de longe. Use seu escudo.",
     ["esqueleto", "flecha", "escudo"], [], ["skeleton", "arrows", "shield"]),
    ("missão: cabeça do dragão", "The king has offered a reward for the dragon's head.",
     "O rei ofereceu uma recompensa pela cabeça do dragão.",
     ["rei", "recompensa", "cabeca", "dragao"], [], ["king", "reward", "head"]),
    ("aviso: picareta quebrando", "Your pickaxe is about to break.",
     "Sua picareta está prestes a quebrar.",
     ["picareta"], [["quebr"]], ["pickaxe", "break"]),
    ("aviso: baú trancado", "You need a key to open this chest.",
     "Você precisa de uma chave para abrir este baú.",
     ["chave", "abrir"], [["bau", "arca", "cofre"]], ["key", "chest", "need"]),
    ("missão: ponte caída", "The bridge collapsed. Find another way across the river.",
     "A ponte desabou. Encontre outro caminho para atravessar o rio.",
     ["ponte", "rio"], [["caminho", "jeito", "rota", "passagem", "forma", "maneira"],
                        ["desab", "caiu", "ruiu", "desmoron", "colaps"]], ["bridge", "river", "another"]),
    ("aldeão agradece", "Thank you, traveler. The village will never forget your courage.",
     "Obrigado, viajante. A vila nunca esquecerá sua coragem.",
     ["obrigad", "viajante", "coragem"], [["esquec"]], ["thank", "traveler", "courage"]),
    ("aviso: monstros no escuro", "Night is falling. Monsters will spawn in the dark.",
     "A noite está caindo. Monstros vão surgir no escuro.",
     ["noite", "monstro"], [["escur", "trevas"]], ["night", "monsters", "dark"]),
    ("troca: pães por esmeraldas", "Sell me twenty loaves of bread and I will pay you in emeralds.",
     "Venda-me vinte pães e eu te pago em esmeraldas.",
     ["esmeralda"], [["pae", "pao"], ["vinte", "20"], ["vend"]], ["bread", "emerald", "twenty"]),
    ("aviso: caldeirão da bruxa", "The witch's cauldron is bubbling. Don't touch the green potion.",
     "O caldeirão da bruxa está borbulhando. Não toque na poção verde.",
     ["bruxa", "verde", "pocao"], [["caldeir"], ["toque", "mexa", "encoste", "pegue", "toca"]], ["witch", "green", "touch"]),
    ("missão: abóboras", "Collect ten pumpkins and bring them to the farmer.",
     "Colete dez abóboras e leve-as ao fazendeiro.",
     ["abobora"], [["dez", "10"], ["fazendeir", "agricultor", "lavrador", "campones"]], ["pumpkin", "farmer", "collect"]),
    ("conquista: diamantes", "Achievement unlocked: Diamonds!",
     "Conquista desbloqueada: Diamantes!",
     ["diamante", "desbloque"], [["conquista", "realizacao", "trofeu"]], ["achievement", "unlocked", "diamonds"]),
    ("guarda: sem permissão", "The guard refuses to let you pass without a permit.",
     "O guarda se recusa a deixar você passar sem uma permissão.",
     ["guarda", "passar"], [["recusa", "nega", "nao deixa", "nao quer"],
                            ["permiss", "autoriza", "licenca", "salvo-conduto", "salvo conduto", "passe", "alvara", "documento"]],
     ["refuses", "permit", "without"]),
    ("interface: vida baixa", "Low health! Eat something before the next fight.",
     "Vida baixa! Coma alguma coisa antes da próxima luta.",
     ["antes"], [["coma", "comer", "alimente"], ["vida", "saude"], ["luta", "batalha", "combate", "briga"]],
     ["health", "fight", "something"]),
]


def conferir_referencia(titulo: str, ref: str, todos, algum, nao) -> None:
    r = normalizar(ref)
    for t in todos:
        assert t in r, f"{titulo}: '{t}' (contem_todos) não está na referência"
    for g in algum:
        assert any(x in r for x in g), f"{titulo}: nenhum de {g} (contem_algum) está na referência"
    for x in nao:
        assert x not in r, f"{titulo}: '{x}' (nao_contem) está na referência"


def norm_lista(vals):
    saida = []
    for v in vals:
        n = normalizar(v)
        if n not in saida:
            saida.append(n)
    return saida


def montar(lista, destino, pedido):
    for titulo, origem, ref, todos, algum, nao in lista:
        todos, algum, nao = norm_lista(todos), [norm_lista(g) for g in algum], norm_lista(nao)
        conferir_referencia(titulo, ref, todos, algum, nao)
        # o que denuncia não-tradução tem de estar no original
        o = normalizar(origem)
        for x in nao:
            assert x in o, f"{titulo}: '{x}' (nao_contem) não está no original"
        verificar = [{"tipo": "idioma", "valor": destino}]
        if todos:
            verificar.append({"tipo": "contem_todos", "valores": todos})
        for g in algum:
            verificar.append({"tipo": "contem_algum", "valores": g})
        verificar.append({"tipo": "nao_contem", "valores": nao})
        yield {"titulo": titulo, "mensagens": [{"papel": "user", "texto": pedido + origem}], "max_tokens": 120,
               "verificar": verificar}


def main() -> None:
    assert len(PT_EN) >= 25 and len(EN_PT) >= 25, (len(PT_EN), len(EN_PT))
    cenarios = []
    for c in list(montar(PT_EN, "en", PEDIDO_EN)) + list(montar(EN_PT, "pt", PEDIDO_PT)):
        cenarios.append({"id": f"traducao-{len(cenarios) + 1:03d}", **c})
    # ordem das chaves: id, titulo, mensagens, max_tokens, verificar
    doc = {"tipo": "traducao", "versao": 1, "cenarios": cenarios}
    SAIDA.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(cenarios)} cenários de tradução ({len(PT_EN)} PT→EN, {len(EN_PT)} EN→PT) → {SAIDA}")


if __name__ == "__main__":
    main()
