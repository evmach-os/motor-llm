// Os modelos do EvMach Motor LLM no chat do VS Code (API pública `languageModelChatProviders`). O motor faz o trabalho; aqui
// só se traduz o pedido e a resposta.
'use strict'
const http = require('node:http')
const vscode = require('vscode')
const { mensagens, ferramentas, pedeResumo, paraContar } = require('./conversao.js')

const CADA_MS = 15000
const TOKENS_DA_IMAGEM = 560
const MAX_CONTAGENS = 5000

const cfg = () => vscode.workspace.getConfiguration('motorLlm')

/** Um pedido ao motor. Sem prazo na conversa: ler um projeto grande pode levar minutos. */
function pedir(caminho, corpo, { prazo = 0, token } = {}) {
  return new Promise((ok, falhar) => {
    const url = new URL(caminho, cfg().get('endereco') || 'http://127.0.0.1:47951')
    const dados = corpo === undefined ? undefined : Buffer.from(JSON.stringify(corpo))
    const req = http.request(url, { method: dados ? 'POST' : 'GET', headers: dados ? { 'content-type': 'application/json', 'content-length': dados.length } : {} }, (res) => {
      if (res.statusCode === 200) return ok(res)
      res.setEncoding('utf8')
      let t = ''
      res.on('data', (d) => (t += d))
      res.on('end', () => {
        let m = t
        try {
          m = JSON.parse(t).error.message
        } catch {
          // não é o JSON do motor: vale o texto
        }
        falhar(new Error(m || `o motor respondeu ${res.statusCode}`))
      })
    })
    req.on('error', (e) => falhar(e.code === 'ECONNREFUSED' ? new Error('O EvMach Motor LLM não está aberto (ou a API está desligada em Configurações).') : e))
    if (prazo) req.setTimeout(prazo, () => req.destroy(new Error('o motor não respondeu a tempo')))
    // fechar a conexão cancela a geração no motor
    const cancelar = token?.onCancellationRequested(() => req.destroy(new Error('cancelado')))
    req.on('close', () => cancelar?.dispose())
    req.end(dados)
  })
}

async function pedirJson(caminho, corpo, prazo) {
  let t = ''
  for await (const d of (await pedir(caminho, corpo, { prazo })).setEncoding('utf8')) t += d
  return JSON.parse(t)
}

/** Os `data:` de um fluxo SSE. */
async function* eventos(res) {
  let resto = ''
  for await (const d of res.setEncoding('utf8')) {
    const linhas = (resto + d).split('\n')
    resto = linhas.pop()
    for (const l of linhas) if (l.startsWith('data:')) yield l.slice(5).trim()
  }
}

class Provedor {
  constructor() {
    this.mudou = new vscode.EventEmitter()
    this.onDidChangeLanguageModelChatInformation = this.mudou.event
    this.visto = ''
    this.contagens = new Map()
    this.fila = []
  }

  async modelos() {
    try {
      return (await pedirJson('/v1/models', undefined, 10000)).data
    } catch {
      return []
    }
  }

  /** Um modelo baixado, trocado ou uma janela nova aparece no seletor sem reabrir o VS Code. */
  async conferir() {
    const agora = JSON.stringify(await this.modelos())
    if (agora !== this.visto) {
      this.visto = agora
      this.mudou.fire()
    }
  }

  async provideLanguageModelChatInformation() {
    const lista = await this.modelos()
    this.visto = JSON.stringify(lista)
    const mil = (n) => `${Math.round(n / 1024)}k`
    return lista.map((m) => {
      const x = m.motor
      const janela = x.janela || 32768
      return {
        id: m.id,
        name: m.id.replace(/^.*\//, ''),
        family: m.id,
        version: '1',
        detail: `${x.online ? 'online' : 'local'} · ${mil(janela)}`,
        tooltip: `Contexto: ${mil(janela)}${x.contexto_max > janela ? ` (o modelo aceita ${mil(x.contexto_max)}; a memória livre dá para ${mil(janela)})` : ''}${x.padrao ? ' · o modelo padrão do motor' : ''}`,
        // o limite de entrada e o da resposta somam a janela
        maxInputTokens: janela - x.max_resposta,
        maxOutputTokens: x.max_resposta,
        capabilities: { imageInput: x.imagem, toolCalling: x.ferramentas },
      }
    })
  }

  async provideLanguageModelChatResponse(modelo, msgs, opcoes, progresso, token) {
    const messages = mensagens(msgs, vscode)
    const corpo = {
      model: modelo.id,
      messages,
      stream: true,
      stream_options: { include_usage: true },
      motor: { resumo: pedeResumo(messages) },
    }
    if (opcoes.tools?.length) {
      corpo.tools = ferramentas(opcoes.tools)
      if (opcoes.toolMode === vscode.LanguageModelChatToolMode.Required) corpo.tool_choice = 'required'
    }
    for (const k of ['temperature', 'top_p', 'max_tokens', 'response_format']) if (opcoes.modelOptions?.[k] != null) corpo[k] = opcoes.modelOptions[k]
    if (cfg().get('pensar')) corpo.reasoning_effort = 'medium'
    let acabou = false
    try {
      for await (const d of eventos(await pedir('/v1/chat/completions', corpo, { token }))) {
        if (d === '[DONE]') {
          acabou = true
          break
        }
        const e = JSON.parse(d)
        if (e.error) throw new Error(e.error.message)
        if (e.usage) progresso.report(new vscode.LanguageModelDataPart(Buffer.from(JSON.stringify(e.usage)), 'usage'))
        const delta = e.choices[0]?.delta
        if (delta?.reasoning_content && vscode.LanguageModelThinkingPart) progresso.report(new vscode.LanguageModelThinkingPart(delta.reasoning_content))
        if (delta?.content) progresso.report(new vscode.LanguageModelTextPart(delta.content))
        for (const c of delta?.tool_calls ?? []) {
          let args = {}
          try {
            args = JSON.parse(c.function.arguments || '{}')
          } catch {
            // a ferramenta recusa e o modelo tenta de novo
          }
          progresso.report(new vscode.LanguageModelToolCallPart(c.id, c.function.name, args))
        }
      }
    } catch (e) {
      if (token.isCancellationRequested) return
      throw e
    }
    if (!acabou && !token.isCancellationRequested) throw new Error('A conexão com o motor caiu no meio da resposta.')
  }

  /** O VS Code conta parte por parte: os textos que chegam juntos vão num pedido só. */
  async provideTokenCount(modelo, x) {
    const { texto, imagens } = paraContar(x, vscode)
    const fixo = imagens * TOKENS_DA_IMAGEM
    if (!texto) return fixo
    const chave = `${modelo.id}\n${texto}`
    let n = this.contagens.get(chave)
    if (n === undefined) {
      n = new Promise((ok) => {
        this.fila.push({ modelo: modelo.id, texto, ok })
        if (this.fila.length === 1) setTimeout(() => void this.contar(), 2)
      })
      if (this.contagens.size >= MAX_CONTAGENS) this.contagens.clear()
      this.contagens.set(chave, n)
    }
    return fixo + (await n)
  }

  async contar() {
    const fila = this.fila
    this.fila = []
    for (const modelo of new Set(fila.map((f) => f.modelo))) {
      const v = fila.filter((f) => f.modelo === modelo)
      let tokens
      try {
        tokens = (await pedirJson('/motor/tokens', { modelo, textos: v.map((f) => f.texto) }, 20000)).tokens
      } catch {
        // estimativa, e a conta certa fica para a próxima vez
        tokens = v.map((f) => Math.ceil(f.texto.length / 3.5))
        v.forEach((f) => this.contagens.delete(`${modelo}\n${f.texto}`))
      }
      v.forEach((f, i) => f.ok(tokens[i]))
    }
  }
}

exports.activate = (contexto) => {
  const p = new Provedor()
  const relogio = setInterval(() => void p.conferir(), CADA_MS)
  contexto.subscriptions.push(
    vscode.lm.registerLanguageModelChatProvider('motor-llm', p),
    { dispose: () => clearInterval(relogio) },
    vscode.workspace.onDidChangeConfiguration((e) => e.affectsConfiguration('motorLlm') && void p.conferir()),
    vscode.commands.registerCommand('motorLlm.verificar', async () => {
      try {
        const v = (await pedirJson('/v1/models', undefined, 10000)).data
        void vscode.window.showInformationMessage(v.length ? `Motor LLM conectado: ${v.map((m) => m.id).join(', ')}` : 'Motor LLM conectado, sem nenhum modelo de texto baixado.')
      } catch (e) {
        void vscode.window.showErrorMessage(e.message)
      }
      await p.conferir()
    }),
  )
}
