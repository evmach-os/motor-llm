// Áudio da tela para o motor: tudo vira WAV mono de 16 bits, decodificado pelo próprio navegador.

function wav(taxa: number, x: Float32Array): Blob {
  const b = new DataView(new ArrayBuffer(44 + x.length * 2))
  const texto = (i: number, t: string) => [...t].forEach((c, j) => b.setUint8(i + j, c.charCodeAt(0)))
  texto(0, 'RIFF')
  b.setUint32(4, 36 + x.length * 2, true)
  texto(8, 'WAVEfmt ')
  b.setUint32(16, 16, true)
  b.setUint16(20, 1, true)
  b.setUint16(22, 1, true)
  b.setUint32(24, taxa, true)
  b.setUint32(28, taxa * 2, true)
  b.setUint16(32, 2, true)
  b.setUint16(34, 16, true)
  texto(36, 'data')
  b.setUint32(40, x.length * 2, true)
  x.forEach((v, i) => b.setInt16(44 + i * 2, Math.max(-1, Math.min(1, v)) * 32767, true))
  return new Blob([b.buffer as ArrayBuffer], { type: 'audio/wav' })
}

/** Decodifica o que o navegador souber (FLAC, MP3, OGG, M4A, WebM). Falha se ele não souber. */
export async function paraWav(audio: Blob): Promise<Blob> {
  const c = new AudioContext({ sampleRate: 48_000 })
  try {
    const a = await c.decodeAudioData(await audio.arrayBuffer())
    const mono = new Float32Array(a.length)
    for (let i = 0; i < a.numberOfChannels; i++) a.getChannelData(i).forEach((v, j) => (mono[j] += v / a.numberOfChannels))
    return wav(a.sampleRate, mono)
  } finally {
    void c.close()
  }
}

export interface Gravador {
  parar: () => Promise<Blob>
  descartar: () => void
}

/** Abre o microfone e grava até `parar`. Sem filtros: eles mudam a voz. O áudio só sai daqui para o motor local. */
export async function gravar(): Promise<Gravador> {
  const fluxo = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false, channelCount: 1 } })
  const soltar = () => fluxo.getTracks().forEach((t) => t.stop())
  try {
    const m = new MediaRecorder(fluxo, { audioBitsPerSecond: 256_000 })
    const pedacos: Blob[] = []
    m.ondataavailable = (e) => pedacos.push(e.data)
    const fim = new Promise<void>((ok) => (m.onstop = () => ok()))
    m.start()
    return {
      parar: async () => {
        m.stop()
        await fim
        soltar()
        return paraWav(new Blob(pedacos, { type: m.mimeType }))
      },
      descartar: () => {
        if (m.state !== 'inactive') m.stop()
        soltar()
      },
    }
  } catch (e) {
    soltar()
    throw e
  }
}
