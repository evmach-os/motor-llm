// Validação de ponta a ponta do APP (o executável de portable\, rodando de verdade): a janela (WebView2,
// pela depuração remota), as telas, conversas pelo painel (texto, imagem, ferramenta, JSON) e o gRPC externo
// por um programa de fora (nucleo/examples/cliente_externo.rs: texto, imagem, JSON, ferramenta, ao vivo).
// Grava prints e um resumo em .docs\validacoes\motor-llm-app-<data>\.
//
//   node ferramentas\validar-app.mjs            (ou .\rodar.ps1 -Acao validar)
//
// Variáveis (opcionais): MOTOR_EXE (padrão ..\portable\EvMachMotorLLM.exe), PORTA_DEPURACAO (9471; se outro
// programa já usa a porta, procura a próxima livre — e NUNCA age numa página que não seja a do Motor),
// PLAYWRIGHT_PACOTE (package.json de onde vem o @playwright/test; padrão: a validação de UI da plataforma —
// só o pacote é usado, nada é escrito lá).
import { createRequire } from 'node:module'
import { spawn, execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const exigir = createRequire(process.env.PLAYWRIGHT_PACOTE ?? import.meta.url) // o package.json de um projeto com @playwright/test
const { chromium } = exigir('@playwright/test')

const AQUI = dirname(fileURLToPath(import.meta.url))
const RAIZ = join(AQUI, '..')
const EXE = process.env.MOTOR_EXE ?? join(RAIZ, 'portable', 'EvMachMotorLLM.exe')
const DADOS = join(dirname(EXE), 'dados')
const IMAGEM = join(AQUI, 'amostras', 'casa.png')
const CLIENTE = process.env.MOTOR_CLIENTE ?? join(RAIZ, 'target', 'release', 'examples', 'cliente_externo.exe')
let PORTA_CDP = Number(process.env.PORTA_DEPURACAO ?? 9471)
const HOJE = new Date().toISOString().slice(0, 10)
const SAIDA = process.env.SAIDA_VALIDACAO ?? join(RAIZ, '..', '..', '.docs', 'validacoes', `motor-llm-app-${HOJE}`)
mkdirSync(SAIDA, { recursive: true })

const esperar = (ms) => new Promise((r) => setTimeout(r, ms))
const resultados = []
function registrar(nome, ok, detalhe = '') {
  resultados.push({ nome, ok, detalhe })
  console.log(`${ok ? 'OK  ' : 'FALHOU'} ${nome}${detalhe ? ' — ' + detalhe : ''}`)
}

/** O executável está aberto? Pelo arquivo travado, não pelo caminho do processo: aberto com outra permissão
 * (ex.: como administrador), o caminho vem vazio no Get-Process. */
function aberto() {
  try {
    const s = execFileSync('powershell', ['-NoProfile', '-Command', `try { [IO.File]::Open('${EXE}', 'Open', 'ReadWrite', 'None').Dispose(); 'livre' } catch { 'aberto' }`], { encoding: 'utf8' })
    return s.trim() === 'aberto'
  } catch {
    return false
  }
}

async function cdpNoAr(p = PORTA_CDP) {
  try {
    const r = await fetch(`http://127.0.0.1:${p}/json/version`)
    return r.ok
  } catch {
    return false
  }
}

const arquivoPorta = join(DADOS, 'motor-llm.instancia.porta')
/** As páginas da depuração remota em `p` são do Motor (o endereço do painel dele)? */
async function eDoMotor(p) {
  try {
    const porta = readFileSync(arquivoPorta, 'utf8').trim()
    const lista = await (await fetch(`http://127.0.0.1:${p}/json/list`)).json()
    return lista.some((x) => String(x.url).startsWith(`http://127.0.0.1:${porta}`))
  } catch {
    return false
  }
}

// 1) o app aberto com a depuração remota numa porta só dele (abre — ou reabre — se precisar)
if (!(aberto() && (await eDoMotor(PORTA_CDP)))) {
  if (aberto() && process.env.FECHAR_APP_ABERTO !== '1') {
    // aberto sem a depuração remota: quase sempre é o app do usuário, em uso — não se fecha sem ele pedir
    registrar(
      'app aberto (janela + WebView2, depuração remota só dele)',
      false,
      'o app já está aberto sem a depuração remota (talvez em uso): feche-o pela bandeja (Sair) e rode de novo, ou rode com FECHAR_APP_ABERTO=1 para a validação fechar e reabrir',
    )
    process.exit(1)
  }
  if (aberto()) {
    // FECHAR_APP_ABERTO=1: sai pela API e reabre com a depuração remota
    const porta = readFileSync(arquivoPorta, 'utf8').trim()
    await fetch(`http://127.0.0.1:${porta}/api/janela/sair`, { method: 'POST' }).catch(() => undefined)
    for (let i = 0; i < 40 && aberto(); i++) await esperar(250)
  }
  while (await cdpNoAr(PORTA_CDP)) PORTA_CDP++ // porta ocupada por outro programa: a próxima
  spawn(EXE, ['--depuracao-remota', String(PORTA_CDP)], { detached: true, stdio: 'ignore' }).unref()
  for (let i = 0; i < 60 && !(await eDoMotor(PORTA_CDP)); i++) await esperar(500)
}
const doMotor = await eDoMotor(PORTA_CDP)
registrar('app aberto (janela + WebView2, depuração remota só dele)', doMotor, `porta ${PORTA_CDP}`)
if (!doMotor) process.exit(1)
const porta = readFileSync(arquivoPorta, 'utf8').trim()
const base = `http://127.0.0.1:${porta}`
const api = async (metodo, caminho, corpo) => {
  const r = await fetch(`${base}/api${caminho}`, { method: metodo, headers: corpo ? { 'Content-Type': 'application/json' } : undefined, body: corpo ? JSON.stringify(corpo) : undefined })
  return r.json()
}

// 2) o modelo padrão pronto (pré-carregado ao abrir)
// a situação esperada é a da residência configurada (VRAM ⇒ na placa)
let estado
let esperado = 'na_ram'
for (let i = 0; i < 240; i++) {
  estado = await api('GET', '/estado')
  const p = estado.modelos.find((m) => m.padrao)
  esperado = p?.config?.residencia === 'vram' ? 'na_vram' : 'na_ram'
  if (p && [esperado, 'erro'].includes(p.situacao)) break
  await esperar(500)
}
const padrao = estado.modelos.find((m) => m.padrao)
registrar('modelo padrão pré-carregado', padrao?.situacao === esperado, `${padrao?.nome} · ${padrao?.dispositivo} · ${padrao?.situacao} · ${padrao?.precisao}`)
registrar('gRPC externo no ar (pipe + TCP)', Boolean(estado.acessos.pipe && estado.acessos.tcp), `${estado.acessos.pipe} · ${estado.acessos.tcp}`)

// 3) Host/Origin: uma página de fora não consegue chamar a API do painel
const forasteiro = await fetch(`${base}/api/estado`, { headers: { Origin: 'http://exemplo.invalid' } })
registrar('API do painel recusa outra origem', forasteiro.status === 403, `status ${forasteiro.status}`)

// 4) as telas
const navegador = await chromium.connectOverCDP(`http://127.0.0.1:${PORTA_CDP}`)
const pagina = navegador.contexts().flatMap((c) => c.pages()).find((p) => p.url().startsWith(base))
if (!pagina) {
  registrar('página do painel do Motor', false, 'nenhuma página do Motor nesta depuração remota')
  process.exit(1)
}
// a janela do app não navega de página inteira (só o roteador do React): vai pelo menu, como a pessoa
const ir = async (menu) => {
  await pagina.getByRole('link', { name: menu, exact: true }).click()
  await esperar(900)
}
const telas = [
  ['Conversa', '01-conversa-vazia'],
  ['Modelos', '02-modelos'],
  ['Conexões', '03-conexoes'],
  ['Configurações', '04-configuracoes'],
]
// rolando a área interna até o fim, a JANELA não pode rolar junto (um elemento posicionado escapando da área
// rolável criava uma segunda barra de rolagem na janela inteira)
const janelaRola = () =>
  pagina.evaluate(async () => {
    const main = document.querySelector('main')
    main.scrollTop = main.scrollHeight
    await new Promise((r) => setTimeout(r, 300))
    const d = document.documentElement
    const rola = d.scrollHeight > d.clientHeight + 1
    main.scrollTop = 0
    return rola ? `a janela rola (${d.scrollHeight} de ${d.clientHeight} px)` : ''
  })
const rolagens = []
for (const [menu, nome] of telas) {
  await ir(menu)
  await pagina.screenshot({ path: join(SAIDA, `${nome}.png`) })
  registrar(`tela ${menu}`, (await pagina.locator('main').count()) > 0)
  const r = await janelaRola()
  if (r) rolagens.push(`${menu}: ${r}`)
}
registrar('só a área interna rola (nenhuma tela faz a janela rolar)', rolagens.length === 0, rolagens.join(' · '))

// 5) uma conversa pelo painel: dois turnos, o 2º reaproveitando o KV
await ir('Conversa')
const caixa = pagina.getByLabel('Mensagem')
await caixa.fill('Qual é a capital do Brasil? Responda numa frase.')
await caixa.press('Enter')
await pagina.getByText(/tokens do prompt reaproveitados/).first().waitFor({ timeout: 120000 })
await caixa.fill('E da França?')
await caixa.press('Enter')
await pagina.getByText(/tokens do prompt reaproveitados/).nth(1).waitFor({ timeout: 120000 })
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '05-conversa-dois-turnos.png') })
const metricas = await pagina.getByText(/tokens do prompt reaproveitados/).allInnerTexts()
registrar('conversa no painel (2 turnos)', metricas.length >= 2, metricas.join(' | '))

// 5b) imagem pela tela: anexar e perguntar
const respostas = () => pagina.locator('p.leading-relaxed')
const metricasN = () => pagina.getByText(/tokens do prompt reaproveitados/)
const nova = async () => {
  await pagina.getByRole('button', { name: 'Nova conversa' }).click()
  await esperar(300)
}
await nova()
await pagina.locator('input[type=file]').setInputFiles(IMAGEM)
await caixa.fill('Descreva a imagem em uma frase.')
await caixa.press('Enter')
await metricasN().first().waitFor({ timeout: 180000 })
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '05b-conversa-imagem.png') })
const descricao = await respostas().last().innerText()
registrar('imagem anexada na conversa', /casa/i.test(descricao), descricao)

// 5c) ferramenta pela tela: o modelo chama, a pessoa devolve o resultado, o modelo responde com ele
await pagina.getByRole('button', { name: 'usar a ferramenta de exemplo (clima)' }).click()
await nova()
await caixa.fill('Como está o tempo em Curitiba agora?')
await caixa.press('Enter')
await pagina.getByText('o modelo chamou').waitFor({ timeout: 120000 })
await pagina.getByLabel('Resultado de clima').fill('{"temperatura_c": 13, "condicao": "garoa"}')
await pagina.screenshot({ path: join(SAIDA, '05c-ferramenta-chamada.png') })
await pagina.getByRole('button', { name: 'Devolver' }).click()
await metricasN().nth(1).waitFor({ timeout: 120000 })
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '05d-ferramenta-resposta.png') })
const comResultado = await respostas().last().innerText()
registrar('ferramenta pela conversa (chamada → resultado → resposta)', comResultado.includes('13'), comResultado)

// 5d) JSON por esquema pela tela
await pagina.getByPlaceholder('(sem ferramentas)').fill('')
await pagina.getByPlaceholder('(texto livre)').fill('{"type":"object","properties":{"acao":{"enum":["atacar","fugir","conversar"]},"fala":{"type":"string","maxLength":80}},"required":["acao","fala"],"additionalProperties":false}')
await nova()
await caixa.fill('Você é um guarda e um estranho se aproxima do portão à noite. O que você faz?')
await caixa.press('Enter')
await metricasN().first().waitFor({ timeout: 120000 })
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '05e-json-por-esquema.png') })
const json = await respostas().last().innerText()
let jsonOk = false
try {
  const v = JSON.parse(json)
  jsonOk = ['atacar', 'fugir', 'conversar'].includes(v.acao) && typeof v.fala === 'string'
} catch {
  jsonOk = false
}
registrar('JSON por esquema na conversa', jsonOk, json)
await pagina.getByPlaceholder('(texto livre)').fill('')

// 6) depuração do último pedido
await pagina.getByRole('link', { name: 'depuração' }).last().click()
await esperar(900)
await pagina.screenshot({ path: join(SAIDA, '06a-depuracao-pedido.png') })
await pagina.getByRole('tab', { name: 'Linha do tempo' }).click()
await esperar(300)
await pagina.screenshot({ path: join(SAIDA, '06-depuracao-linha-do-tempo.png') })
await pagina.getByRole('tab', { name: 'Tokens' }).click()
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '07-depuracao-tokens.png') })
await pagina.getByRole('tab', { name: 'Camadas' }).click()
await esperar(500)
await pagina.screenshot({ path: join(SAIDA, '08-depuracao-camadas.png') })
registrar('depuração do pedido (abas)', (await pagina.getByRole('tab', { name: 'Camadas' }).count()) === 1)

// 7b) exportar a depuração: dois pedidos, conversa + template + ferramentas + fim, em Markdown; o arquivo vai
// para dados\exportacoes (a cópia fica nas evidências e o original sai, para não acumular nos dados)
try {
  await pagina.getByRole('button', { name: 'Exportar…' }).click()
  const dialogo = pagina.getByRole('dialog')
  await dialogo.getByRole('button', { name: /todos os listados/ }).click()
  await dialogo.getByRole('button', { name: 'nenhum' }).click()
  const caixas = dialogo.locator('label:has(input[type="checkbox"]) input[type="checkbox"]')
  // os dois primeiros pedidos da lista
  await caixas.nth(0).check()
  await caixas.nth(1).check()
  await pagina.screenshot({ path: join(SAIDA, '16-exportar-depuracao.png') })
  await dialogo.getByRole('button', { name: 'Salvar arquivo' }).click()
  const salvo = dialogo.getByText(/^Salvo \(/)
  await salvo.waitFor({ timeout: 15000 })
  const caminho = (await dialogo.locator('code').last().innerText()).trim()
  const texto = existsSync(caminho) ? readFileSync(caminho, 'utf8') : ''
  const pedidosNoArquivo = (texto.match(/^## Pedido /gm) ?? []).length
  if (texto) {
    copyFileSync(caminho, join(SAIDA, '16-exportacao.md'))
    rmSync(caminho)
  }
  registrar('exportar depuração (2 pedidos, Markdown, gravado em dados\\exportacoes)', pedidosNoArquivo === 2 && texto.includes('### Conversa'), `${pedidosNoArquivo} pedidos · ${texto.length} caracteres`)
  await pagina.keyboard.press('Escape')
} catch (e) {
  registrar('exportar depuração', false, e.message.split('\n')[0])
}

// 7) o gRPC pelo teste da tela Conexões (o motor como cliente do próprio pipe e TCP)
const teste = await api('POST', '/testar-grpc')
registrar('autoteste do gRPC (pipe)', teste.pipe?.ok === true, `${teste.pipe?.ms?.toFixed(2)} ms por chamada`)
registrar('autoteste do gRPC (TCP)', teste.tcp?.ok === true, `${teste.tcp?.ms?.toFixed(2)} ms por chamada`)

// 7b) um programa de fora pelo gRPC (pipe nomeado): texto, imagem, JSON, ferramenta e sessão ao vivo
try {
  const saida = execFileSync(CLIENTE, ['--pipe', estado.acessos.pipe, '--imagem', IMAGEM], { encoding: 'utf8', timeout: 600000 })
  for (const linha of saida.split(/\r?\n/).filter((l) => /^(OK|FALHOU)/.test(l))) {
    const [, situacao, nome, detalhe] = linha.match(/^(OK|FALHOU)\s+(.*?) — (.*)$/) ?? []
    registrar(`cliente externo: ${nome}`, situacao === 'OK', detalhe)
  }
} catch (e) {
  const saida = String(e.stdout ?? '')
  for (const linha of saida.split(/\r?\n/).filter((l) => /^(OK|FALHOU)/.test(l))) {
    const [, situacao, nome, detalhe] = linha.match(/^(OK|FALHOU)\s+(.*?) — (.*)$/) ?? []
    registrar(`cliente externo: ${nome}`, situacao === 'OK', detalhe)
  }
  if (!saida) registrar('cliente externo', false, `${CLIENTE}: ${e.message} (compile: cargo build --release -p nucleo --example cliente_externo)`)
}
await ir('Conexões')
await pagina.screenshot({ path: join(SAIDA, '09b-conexoes-depois-do-cliente.png') })

// 8) desempenho, depois dos pedidos
await ir('Desempenho')
await pagina.screenshot({ path: join(SAIDA, '09-desempenho.png') })
registrar('tela /desempenho', (await pagina.getByText(/^Histórico de pedidos/).count()) === 1)

// 9) modelos do Hugging Face (precisa de internet): a busca confere cada resultado ANTES de baixar
await ir('Modelos')
// a tela lembra a última aba: a busca é dos locais
await pagina.getByRole('tab', { name: 'Locais' }).click()
const resultadosHf = pagina.getByText(/resultados?, dos mais baixados|Nenhum modelo/)
const buscarHf = async (texto, soOsQueRodam) => {
  const marcar = pagina.getByRole('checkbox', { name: /só os que rodam/ })
  if ((await marcar.isChecked()) !== soOsQueRodam) await marcar.click()
  await pagina.getByRole('textbox', { name: 'Procurar no Hugging Face', exact: true }).fill(texto)
  await pagina.getByRole('button', { name: 'Procurar', exact: true }).click()
  await resultadosHf.waitFor({ timeout: 90000 })
  await esperar(300)
  return pagina.locator('main').innerText()
}
try {
  const so = await buscarHf('qwen3.5', true)
  await resultadosHf.scrollIntoViewIfNeeded()
  await pagina.screenshot({ path: join(SAIDA, '10-busca-huggingface.png') })
  registrar('busca no Hugging Face: só os que rodam', so.includes('Qwen/Qwen3.5-9B') && /cabe na|roda na CPU/.test(so) && !so.includes('não roda'), so.match(/\d+ resultados?/)?.[0] ?? '')
  const geral = await buscarHf('gemma-4', false)
  await resultadosHf.scrollIntoViewIfNeeded()
  await pagina.screenshot({ path: join(SAIDA, '10b-busca-huggingface-motivos.png') })
  registrar('busca geral diz por que não roda', geral.includes('mistura de especialistas') && geral.includes('google/gemma-4-E4B-it'), 'Gemma 4 26B-A4B: MoE')
} catch (e) {
  registrar('busca no Hugging Face', false, `${e.message.split('\n')[0]} (sem internet?)`)
}
await ir('Configurações')
const cartaoToken = pagina.getByText(/^(Sem token|Token configurado)/)
await cartaoToken.scrollIntoViewIfNeeded()
await pagina.screenshot({ path: join(SAIDA, '11-token-huggingface.png') })
registrar('token do Hugging Face (Configurações)', (await cartaoToken.count()) === 1 && (await pagina.locator('input[type="password"][aria-label="Token do Hugging Face"]').count()) === 1, await cartaoToken.innerText())

// 10) ferramentas internas: a lista (API) e o cartão em Configurações
const internas = await api('GET', '/ferramentas')
registrar(
  'ferramentas internas listadas (calculadora, calendário, busca)',
  internas.ferramentas?.length === 3 && ['desativado', 'sob_demanda', 'padrao'].includes(internas.modo),
  `modo ${internas.modo} · ${(internas.ferramentas ?? []).map((f) => `${f.nome}${f.ligada ? '' : ' (desligada)'}`).join(', ')}`,
)
const cartaoInternas = pagina.getByText('Ferramentas internas', { exact: true })
await cartaoInternas.scrollIntoViewIfNeeded()
await pagina.screenshot({ path: join(SAIDA, '15-ferramentas-internas.png') })
registrar('cartão das ferramentas internas (Configurações)', (await cartaoInternas.count()) === 1)

// 11) nível 2 (Escolher) e o menu Aprendizado. Tudo numa tarefa só da validação, zerada no começo e no fim: o
// aprendizado do dono (as outras tarefas) não é tocado.
const TAREFA_VALIDACAO = 'validacao/teste'
const urlTarefa = (modelo) => `/aprendizado/tarefa?modelo=${encodeURIComponent(modelo)}&tarefa=${encodeURIComponent(TAREFA_VALIDACAO)}`
await api('POST', '/aprendizado/zerar', { modelo: padrao?.nome ?? '', tarefa: TAREFA_VALIDACAO }).catch(() => undefined)

// 11a) a tela (com ou sem tarefas do dono)
try {
  await ir('Aprendizado')
  await pagina.screenshot({ path: join(SAIDA, '17-aprendizado.png') })
  const titulo = await pagina.getByRole('heading', { level: 1, name: /Aprendizado/ }).count()
  const rola = await janelaRola()
  const vazia = (await pagina.getByText('Nenhuma tarefa aprendeu nada ainda').count()) > 0
  registrar('tela Aprendizado', titulo === 1 && !rola, rola || (vazia ? 'sem tarefas (explica o menu e aponta para o modo Escolher)' : 'com as tarefas do dono'))
} catch (e) {
  registrar('tela Aprendizado', false, e.message.split('\n')[0])
}

// 11b) Escolher pela API: o modelo padrão, 3 opções, exploração desligada (a escolhida é a mais provável)
const OPCOES_VALIDACAO = [
  { nome: 'atacar', descricao: 'atacar o estranho com a lança' },
  { nome: 'negociar', descricao: 'conversar e pedir para ver a mensagem antes de abrir' },
  { nome: 'fugir', descricao: 'correr para dentro e trancar o portão' },
]
let escolha
try {
  escolha = await api('POST', '/escolher', {
    modelo: '',
    tarefa: TAREFA_VALIDACAO,
    papel: 'Você é o guarda do portão leste do castelo, leal ao rei e desconfiado de estranhos.',
    situacao: 'Noite. Um estranho encapuzado se aproxima do portão e pede para entrar, dizendo trazer uma mensagem urgente para o rei.',
    opcoes: OPCOES_VALIDACAO,
    exploracao: 'desligada',
  })
  if (escolha.erro) throw new Error(escolha.erro)
  const soma = (lista) => (lista ?? []).reduce((s, x) => s + x.p, 0)
  const nomes = OPCOES_VALIDACAO.map((o) => o.nome)
  const ok =
    !escolha.atrasada &&
    Boolean(escolha.decisao_id) &&
    nomes.includes(escolha.escolhida) &&
    escolha.probabilidades?.length === 3 &&
    Math.abs(soma(escolha.probabilidades) - 1) < 0.01 &&
    Math.abs(soma(escolha.probabilidades_llm) - 1) < 0.01 &&
    escolha.probabilidades[0].nome === escolha.escolhida
  const chances = (escolha.probabilidades ?? []).map((x) => `${x.nome} ${(x.p * 100).toFixed(1)}%`).join(', ')
  registrar(
    'Escolher pela API (3 opções, modelo padrão)',
    ok,
    `${escolha.escolhida} · ${chances} · soma ${soma(escolha.probabilidades).toFixed(4)} · fila ${escolha.ms_fila} ms · cálculo ${escolha.ms_calculo} ms · ${escolha.modelo}${escolha.modelo === padrao?.nome ? '' : ` (padrão: ${padrao?.nome})`}`,
  )
} catch (e) {
  registrar('Escolher pela API (3 opções, modelo padrão)', false, e.message.split('\n')[0])
}

// 11c) o resultado final (+1) faz a decisão virar "aprendida" — pela API e na tela, com a tarefa aberta
try {
  if (!escolha?.decisao_id) throw new Error('sem decisão do passo anterior')
  const r = await api('POST', '/aprendizado/resultado', {
    decisao_id: escolha.decisao_id,
    recompensa: 1,
    final: true,
    executada: true,
    partes: [{ impacto: 'validacao', valor: 1, detalhe: 'validar-app' }],
    nota: 'validação automática',
  })
  if (r.erro) throw new Error(r.erro)
  let dec
  for (let i = 0; i < 20; i++) {
    const t = await api('GET', urlTarefa(escolha.modelo))
    dec = (t.ultimas ?? []).find((d) => d.decisao_id === escolha.decisao_id)
    if (dec?.estado === 'aprendida') break
    await esperar(250)
  }
  await ir('Aprendizado')
  await pagina.getByRole('button', { name: TAREFA_VALIDACAO, exact: true }).first().click()
  await pagina.getByRole('tab', { name: 'Visão geral' }).click()
  await pagina.getByRole('button', { name: `Abrir a decisão ${escolha.decisao_id}` }).click()
  await esperar(600)
  await pagina.getByRole('heading', { level: 2, name: TAREFA_VALIDACAO }).evaluate((el) => el.scrollIntoView({ block: 'start' }))
  await esperar(200)
  await pagina.screenshot({ path: join(SAIDA, '18-aprendizado-decisao.png') })
  const nota = pagina.getByText('validação automática')
  await nota.first().evaluate((el) => el.scrollIntoView({ block: 'center' }))
  await esperar(200)
  await pagina.screenshot({ path: join(SAIDA, '18b-aprendizado-decisao-aberta.png') })
  const naTela = (await nota.count()) > 0
  registrar(
    'Resultado e o menu (final +1 → "aprendida", aberta na tela)',
    dec?.estado === 'aprendida' && dec.recompensa === 1 && naTela,
    `estado ${dec?.estado ?? '—'} · recompensa ${dec?.recompensa ?? '—'} · partes ${(dec?.partes ?? []).map((p) => `${p.impacto} ${p.valor}`).join(', ') || '—'}${naTela ? '' : ' · a decisão não apareceu aberta na tela'}`,
  )
} catch (e) {
  registrar('Resultado e o menu (final +1 → "aprendida", aberta na tela)', false, e.message.split('\n')[0])
}

// 11d) o modo Escolher da Conversa: pede a escolha pela tela e dá o retorno "deu certo (+1)"
try {
  await ir('Conversa')
  await pagina.getByRole('tab', { name: 'Escolher' }).click()
  await pagina.getByLabel('Tarefa', { exact: true }).fill(TAREFA_VALIDACAO)
  await pagina.getByRole('button', { name: 'Escolher', exact: true }).click()
  const deuCerto = pagina.getByRole('button', { name: 'deu certo (+1)' })
  await deuCerto.waitFor({ timeout: 180000 })
  await esperar(300)
  await pagina.screenshot({ path: join(SAIDA, '19-conversa-escolher.png') })
  await deuCerto.click()
  const entrou = pagina.getByText(/^Entrou: recompensa \+1/)
  await entrou.waitFor({ timeout: 15000 })
  await pagina.screenshot({ path: join(SAIDA, '19b-conversa-escolher-retorno.png') })
  registrar('Escolher pela Conversa (escolha → deu certo → entrou)', true, (await entrou.innerText()).slice(0, 80))
  await pagina.getByRole('tab', { name: 'Conversa' }).click()
} catch (e) {
  registrar('Escolher pela Conversa (escolha → deu certo → entrou)', false, e.message.split('\n')[0])
}

// 11e) zera a tarefa da validação: nada dela fica nos dados do dono
try {
  const modeloTeste = escolha?.modelo || padrao?.nome || ''
  const z = await api('POST', '/aprendizado/zerar', { modelo: modeloTeste, tarefa: TAREFA_VALIDACAO })
  // zerar cria um ponto de restauração: os da validação também saem
  const pontos = await api('GET', `/aprendizado/pontos?modelo=${encodeURIComponent(modeloTeste)}&tarefa=${encodeURIComponent(TAREFA_VALIDACAO)}`)
  for (const p of Array.isArray(pontos) ? pontos : []) await api('DELETE', '/aprendizado/pontos', { modelo: modeloTeste, tarefa: TAREFA_VALIDACAO, id: p.id })
  const lista = await api('GET', '/aprendizado/tarefas')
  const sobrou = (lista.tarefas ?? []).find((t) => t.modelo === modeloTeste && t.tarefa === TAREFA_VALIDACAO)
  registrar(
    'tarefa da validação zerada (o aprendizado do dono fica intacto)',
    !z.erro && (!sobrou || sobrou.experiencias === 0),
    z.erro ?? (sobrou ? `continua na lista com ${sobrou.experiencias} experiências` : 'saiu da lista'),
  )
} catch (e) {
  registrar('tarefa da validação zerada (o aprendizado do dono fica intacto)', false, e.message.split('\n')[0])
}

// 12) Comparar modelos (docs/PLANO_COMPARAR.md): a tela, o catálogo e uma rodada curta (1 cenário por tipo, o
// modelo padrão contra ele mesmo), apagada no fim — os dados do dono ficam como estavam.
// 12a) a tela
try {
  await ir('Comparar')
  await pagina.screenshot({ path: join(SAIDA, '20-comparar.png') })
  const titulo = await pagina.getByRole('heading', { level: 1, name: /Comparar modelos/ }).count()
  const rola = await janelaRola()
  const vazia = (await pagina.getByText('Nenhuma comparação ainda').count()) > 0
  registrar('tela Comparar', titulo === 1 && !rola, rola || (vazia ? 'sem rodadas (explica a tela e como rodar na máquina final)' : 'com as rodadas do dono'))
} catch (e) {
  registrar('tela Comparar', false, e.message.split('\n')[0])
}

// 12b) o catálogo: os 7 tipos, 50 ou mais cenários em cada
const TIPOS_COMPARACAO = ['conversa', 'imagem', 'json', 'escolher', 'ferramentas', 'traducao', 'raciocinio']
let catalogo
try {
  catalogo = await api('GET', '/comparacao/catalogo')
  if (catalogo.erro) throw new Error(catalogo.erro)
  const tipos = catalogo.tipos ?? []
  const ok = tipos.length === 7 && TIPOS_COMPARACAO.every((t) => tipos.some((x) => x.tipo === t)) && tipos.every((t) => t.quantidade >= 50)
  const ref = catalogo.referencia
  const textoRef = ref ? `referência ${ref.modelo} (${new Date(ref.medido_em_unix_ms).toLocaleDateString('pt-BR')}, ${(ref.maquina?.placas ?? [])[0] ?? ref.maquina?.cpu}) cobre ${ref.cobre}/${ref.total}` : 'sem referência embutida'
  registrar('catálogo da comparação (7 tipos, ≥ 50 cenários cada)', ok, `${tipos.map((t) => `${t.tipo} ${t.quantidade}${t.extras ? ` (+${t.extras} da pasta)` : ''}`).join(' · ')} · base sugerida ${catalogo.base_sugerida} · ${textoRef}`)
} catch (e) {
  registrar('catálogo da comparação (7 tipos, ≥ 50 cenários cada)', false, e.message.split('\n')[0])
}

// 12c) a rodada curta: 1 cenário de cada tipo, sem raciocínio, o modelo padrão como único modelo e como base
let idRodada = ''
try {
  const antes = await api('GET', '/comparacao/andamento')
  if (antes.rodando) throw new Error(`já há uma rodada em andamento (${antes.id}): espere terminar ou cancele na tela Comparar`)
  const modeloPadrao = padrao?.nome ?? ''
  if (!modeloPadrao) throw new Error('sem modelo padrão')
  const inicio = await api('POST', '/comparacao/iniciar', {
    modelos: [modeloPadrao],
    base: modeloPadrao,
    tipos: (catalogo?.tipos ?? []).map((t) => t.tipo).length === 7 ? catalogo.tipos.map((t) => t.tipo) : TIPOS_COMPARACAO,
    por_tipo: 1,
    pensar: false,
    // ao vivo: é o motor que se está validando (a referência embutida tem a checagem dela, abaixo)
    usar_referencia: false,
  })
  if (inicio.erro || !inicio.id) throw new Error(inicio.erro ?? 'o motor não devolveu o id da rodada')
  idRodada = inicio.id
  // a tela acompanha (ela consulta o andamento sozinha): um print do andamento, se der tempo de pegar
  await esperar(5000)
  await pagina.screenshot({ path: join(SAIDA, '20b-comparar-andamento.png') }).catch(() => undefined)
  let andamento = await api('GET', '/comparacao/andamento')
  const limite = Date.now() + 5 * 60_000
  while (andamento.rodando && Date.now() < limite) {
    await esperar(1000)
    andamento = await api('GET', '/comparacao/andamento')
  }
  if (andamento.rodando) {
    await api('POST', '/comparacao/cancelar').catch(() => undefined)
    throw new Error(`não terminou em 5 min (${andamento.feitos}/${andamento.total}); cancelada`)
  }
  const resultado = await api('GET', `/comparacao/resultado?id=${encodeURIComponent(idRodada)}`)
  if (resultado.erro) throw new Error(resultado.erro)
  const cenarios = resultado.modelos?.[0]?.cenarios ?? []
  const comConferencias = cenarios.filter((c) => Array.isArray(c.conferencias) && c.conferencias.length > 0)
  const tiposNoResultado = new Set(cenarios.map((c) => c.tipo))
  const certos = cenarios.filter((c) => c.acerto).length

  // na tela: a rodada recém-terminada é a mais recente (a escolhida por padrão); se não for, escolhe pelo seletor.
  // O sinal é o caminho do resultado.json dela, que só aparece no cabeçalho dos resultados (o id sozinho também
  // aparece no andamento)
  await ir('Comparar')
  const arquivoNaTela = pagina.getByText(`${idRodada}\\resultado.json`)
  // a tela nota o fim pelo andamento (consulta a cada 1 s) e recarrega o histórico: dá alguns segundos a ela
  await arquivoNaTela.first().waitFor({ timeout: 10000 }).catch(() => undefined)
  if ((await arquivoNaTela.count()) === 0) {
    await pagina.getByRole('combobox', { name: 'Rodada' }).click()
    await pagina.getByRole('option').filter({ hasText: idRodada }).first().click()
    await arquivoNaTela.first().waitFor({ timeout: 10000 }).catch(() => undefined)
  }
  const naTela = (await arquivoNaTela.count()) > 0
  await pagina.getByText('Resultados', { exact: true }).first().evaluate((el) => el.scrollIntoView({ block: 'start' })).catch(() => undefined)
  await esperar(400)
  await pagina.screenshot({ path: join(SAIDA, '21-comparar-resultado.png') })
  registrar(
    'rodada curta da comparação (1 por tipo, modelo padrão)',
    resultado.modelos?.length === 1 && cenarios.length === 7 && comConferencias.length === 7 && tiposNoResultado.size === 7 && naTela,
    `${idRodada} · ${resultado.modelos?.length ?? 0} modelo · ${cenarios.length} cenários (${comConferencias.length} com conferências) · ${certos} certos · acerto ${Math.round((resultado.modelos?.[0]?.resumo?.acerto ?? 0) * 100)}% · ${resultado.completa ? 'completa' : 'incompleta'}${naTela ? '' : ' · a rodada não apareceu na tela'}`,
  )
} catch (e) {
  registrar('rodada curta da comparação (1 por tipo, modelo padrão)', false, e.message.split('\n')[0])
}

// 12d) a referência embutida: a base (o modelo da referência) entra com as respostas guardadas, sem rodar
let idRodadaRef = ''
if (catalogo?.referencia) {
  try {
    const ref = catalogo.referencia
    let andamento = await api('GET', '/comparacao/andamento')
    if (andamento.rodando) throw new Error(`já há uma rodada em andamento (${andamento.id})`)
    const inicio = await api('POST', '/comparacao/iniciar', {
      modelos: [ref.modelo],
      base: ref.modelo,
      tipos: TIPOS_COMPARACAO,
      por_tipo: 1,
      pensar: false,
      usar_referencia: true,
    })
    if (inicio.erro || !inicio.id) throw new Error(inicio.erro ?? 'o motor não devolveu o id da rodada')
    idRodadaRef = inicio.id
    const limite = Date.now() + 2 * 60_000
    do {
      await esperar(1000)
      andamento = await api('GET', '/comparacao/andamento')
    } while (andamento.rodando && Date.now() < limite)
    if (andamento.rodando) {
      await api('POST', '/comparacao/cancelar').catch(() => undefined)
      throw new Error(`não terminou em 2 min (${andamento.feitos}/${andamento.total}); cancelada`)
    }
    const resultado = await api('GET', `/comparacao/resultado?id=${encodeURIComponent(idRodadaRef)}`)
    if (resultado.erro) throw new Error(resultado.erro)
    const daBase = resultado.modelos?.[0]
    const cenarios = daBase?.cenarios ?? []
    registrar(
      'rodada com a referência embutida (a base não roda)',
      resultado.modelos?.length === 1 && daBase?.referencia === true && cenarios.length === 7,
      `${idRodadaRef} · referencia=${daBase?.referencia} · medida em ${daBase?.medido_em_unix_ms ? new Date(daBase.medido_em_unix_ms).toLocaleDateString('pt-BR') : '—'} · ${cenarios.length} cenários · ao vivo por falta de cobertura: ${(andamento.erros ?? []).length}`,
    )
  } catch (e) {
    registrar('rodada com a referência embutida (a base não roda)', false, e.message.split('\n')[0])
  }
} else {
  console.log('PULADO rodada com a referência embutida — o executável não traz referência (catalogo.referencia = null)')
}

// 12e) apaga as rodadas da validação
for (const id of [idRodada, idRodadaRef].filter(Boolean)) {
  try {
    const r = await fetch(`${base}/api/comparacao/${encodeURIComponent(id)}`, { method: 'DELETE' })
    const lista = await api('GET', '/comparacao/historico')
    const sobrou = (Array.isArray(lista) ? lista : []).some((x) => x.id === id)
    registrar(`rodada ${id} apagada (os dados do dono ficam intactos)`, r.ok && !sobrou, r.ok ? (sobrou ? 'continua no histórico' : 'saiu do histórico') : `DELETE respondeu ${r.status}`)
  } catch (e) {
    registrar(`rodada ${id} apagada (os dados do dono ficam intactos)`, false, e.message.split('\n')[0])
  }
}

await navegador.close().catch(() => undefined)
const falhas = resultados.filter((r) => !r.ok)
writeFileSync(join(SAIDA, 'resultado.json'), JSON.stringify({ quando: new Date().toISOString(), exe: EXE, resultados }, null, 2))
console.log(`\n${resultados.length - falhas.length}/${resultados.length} ok — evidências em ${SAIDA}`)
process.exit(falhas.length ? 1 : 0)
