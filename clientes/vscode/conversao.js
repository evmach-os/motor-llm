// Do formato do chat do VS Code para o da API do motor. Sem depender do `vscode`: as classes chegam por parâmetro (testável).
'use strict'

/** O texto com que o VS Code pede o resumo da conversa ao compactar. */
const PEDIDO_DE_RESUMO = 'comprehensive, detailed summary of the entire conversation'
const PAPEIS = { 1: 'user', 2: 'assistant', 3: 'system' }

const eImagem = (p) => typeof p?.mimeType === 'string' && p.mimeType.startsWith('image/') && p.data
const eTexto = (p) => typeof p?.mimeType === 'string' && (p.mimeType.startsWith('text/') || /[/+]json$/.test(p.mimeType)) && p.data
const imagem = (p) => ({ type: 'image_url', image_url: { url: `data:${p.mimeType};base64,${Buffer.from(p.data).toString('base64')}` } })

/** Texto e imagens de uma lista de partes; o que o motor não usa (marcas internas do VS Code) fica de fora. */
function conteudo(partes, vs) {
  const v = []
  for (const p of partes ?? []) {
    if (typeof p === 'string') v.push({ type: 'text', text: p })
    else if (p instanceof vs.LanguageModelTextPart) v.push({ type: 'text', text: p.value })
    else if (vs.LanguageModelThinkingPart && p instanceof vs.LanguageModelThinkingPart) continue
    else if (eImagem(p)) v.push(imagem(p))
    else if (eTexto(p)) v.push({ type: 'text', text: Buffer.from(p.data).toString('utf8') })
    else if (vs.LanguageModelPromptTsxPart && p instanceof vs.LanguageModelPromptTsxPart) v.push({ type: 'text', text: JSON.stringify(p.value) })
  }
  return v.every((p) => p.type === 'text') ? v.map((p) => p.text).join('') : v
}

function mensagens(lista, vs) {
  const v = []
  for (const m of lista) {
    const papel = PAPEIS[m.role] ?? 'user'
    const partes = typeof m.content === 'string' ? [m.content] : [...m.content]
    const resultados = partes.filter((p) => p instanceof vs.LanguageModelToolResultPart)
    const chamadas = partes.filter((p) => p instanceof vs.LanguageModelToolCallPart)
    for (const r of resultados) v.push({ role: 'tool', tool_call_id: r.callId, content: conteudo(r.content, vs) })
    const c = conteudo(partes.filter((p) => !resultados.includes(p) && !chamadas.includes(p)), vs)
    if (chamadas.length) {
      const tool_calls = chamadas.map((x) => ({ id: x.callId, type: 'function', function: { name: x.name, arguments: JSON.stringify(x.input ?? {}) } }))
      v.push({ role: papel, content: c, tool_calls })
    } else if (c.length) v.push({ role: papel, content: c })
  }
  return v
}

const ferramentas = (lista) =>
  (lista ?? []).map((t) => ({ type: 'function', function: { name: t.name, description: t.description, parameters: t.inputSchema ?? { type: 'object', properties: {} } } }))

/** O VS Code está pedindo o resumo da conversa? O pedido vem na última mensagem ou nas instruções. */
function pedeResumo(msgs) {
  const texto = (m) => (typeof m?.content === 'string' ? m.content : (m?.content ?? []).map((p) => p.text ?? '').join(''))
  const onde = [msgs.findLast((m) => m.role === 'user'), ...msgs.filter((m) => m.role === 'system')]
  return onde.some((m) => texto(m).includes(PEDIDO_DE_RESUMO))
}

/** Um texto simples para contar os tokens; cada imagem vale o orçamento que o motor dá a ela. */
function paraContar(x, vs) {
  if (typeof x === 'string') return { texto: x, imagens: 0 }
  let texto = ''
  let imagens = 0
  for (const m of mensagens([x], vs)) {
    if (typeof m.content === 'string') texto += m.content
    else for (const p of m.content) p.type === 'text' ? (texto += p.text) : imagens++
    for (const c of m.tool_calls ?? []) texto += c.function.name + c.function.arguments
  }
  return { texto, imagens }
}

module.exports = { mensagens, ferramentas, pedeResumo, paraContar }
