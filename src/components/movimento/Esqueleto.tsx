// A prévia: o esqueleto do movimento.glb tocando em repetição. Carregado só quando se abre uma animação (o three.js é grande):
// quem importa usa `lazy`.
import { useEffect, useRef, useState } from 'react'
import { Pause, Play } from 'lucide-react'
import * as THREE from 'three'
import { OrbitControls } from 'three/examples/jsm/controls/OrbitControls.js'
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js'
import { Button } from '@evmach/ui'

export default function Esqueleto({ url }: { url: string }) {
  const caixa = useRef<HTMLDivElement>(null)
  const linha = useRef<HTMLInputElement>(null)
  // lido a cada quadro: fora do estado do React, que redesenharia a tela 60 vezes por segundo
  const controle = useRef({ tocando: true, ir: (_: number) => {} })
  const [tocando, setTocando] = useState(true)
  const [estado, setEstado] = useState<'carregando' | 'pronto' | string>('carregando')

  useEffect(() => {
    const div = caixa.current
    if (!div) return
    let render: THREE.WebGLRenderer
    try {
      render = new THREE.WebGLRenderer({ antialias: true, alpha: true })
    } catch {
      setEstado('Esta máquina não abriu o WebGL: a prévia não aparece, mas o arquivo está certo e abre no Blender.')
      return
    }
    let vivo = true
    let pedido = 0
    const cena = new THREE.Scene()
    const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 200)
    camera.position.set(1.8, 1.6, 3.6)
    const controles = new OrbitControls(camera, render.domElement)
    controles.target.set(0, 0.9, 0)
    controles.update()
    render.setPixelRatio(Math.min(window.devicePixelRatio, 2))
    div.appendChild(render.domElement)
    const chao = new THREE.GridHelper(20, 40, 0x888888, 0x888888)
    chao.material.transparent = true
    chao.material.opacity = 0.3
    cena.add(chao)
    const desenhar = () => render.render(cena, camera)
    controles.addEventListener('change', desenhar)
    const observador = new ResizeObserver(() => {
      const { clientWidth: w, clientHeight: h } = div
      if (!w || !h) return
      render.setSize(w, h)
      camera.aspect = w / h
      camera.updateProjectionMatrix()
      desenhar()
    })
    observador.observe(div)
    let ossos: THREE.SkeletonHelper | undefined
    new GLTFLoader().load(
      url,
      (g) => {
        const clipe = g.animations[0]
        if (!vivo) return
        if (!clipe) return setEstado('Este arquivo não tem animação.')
        cena.add(g.scene)
        ossos = new THREE.SkeletonHelper(g.scene)
        cena.add(ossos)
        const quadril = ossos.bones[0]
        const mistura = new THREE.AnimationMixer(g.scene)
        mistura.clipAction(clipe).play()
        const ultimo = new THREE.Vector3()
        const agora = new THREE.Vector3()
        const por = (t: number) => {
          mistura.setTime(t)
          // a câmera acompanha a pessoa, sem subir e descer com ela
          quadril.getWorldPosition(agora).setY(0)
          const passo = agora.clone().sub(ultimo)
          camera.position.add(passo)
          controles.target.add(passo)
          controles.update()
          ultimo.copy(agora)
          if (linha.current) linha.current.value = String(t / clipe.duration)
          desenhar()
        }
        let t = 0
        let antes = performance.now()
        controle.current.ir = (fracao) => {
          t = fracao * clipe.duration
          por(t)
        }
        const passar = (ms: number) => {
          if (!vivo) return
          pedido = requestAnimationFrame(passar)
          const dt = Math.min((ms - antes) / 1000, 0.1)
          antes = ms
          // parada, não gasta a placa: o jogo pode estar usando
          if (!controle.current.tocando || dt <= 0) return
          t = (t + dt) % Math.max(clipe.duration, 0.01)
          por(t)
        }
        por(0)
        pedido = requestAnimationFrame(passar)
        setEstado('pronto')
      },
      undefined,
      () => vivo && setEstado('A animação não abriu na prévia.'),
    )
    return () => {
      vivo = false
      cancelAnimationFrame(pedido)
      observador.disconnect()
      controles.dispose()
      ossos?.dispose()
      chao.dispose()
      render.dispose()
      render.domElement.remove()
    }
  }, [url])

  const tocar = (sim: boolean) => {
    controle.current.tocando = sim
    setTocando(sim)
  }
  return (
    <div className="space-y-2">
      <div className="relative h-80 w-full overflow-hidden rounded-md border border-border bg-muted/40">
        <div ref={caixa} className="h-full w-full" role="img" aria-label="Prévia do esqueleto: arraste para girar, roda do mouse para aproximar" />
        {estado !== 'pronto' && <p className="absolute inset-0 flex items-center justify-center p-6 text-center text-sm text-muted-foreground">{estado === 'carregando' ? 'abrindo a animação…' : estado}</p>}
      </div>
      {estado === 'pronto' && (
        <div className="flex items-center gap-3">
          <Button variant="outline" size="sm" onClick={() => tocar(!tocando)}>
            {tocando ? <Pause className="h-4 w-4" /> : <Play className="h-4 w-4" />} {tocando ? 'Pausar' : 'Tocar'}
          </Button>
          <input
            ref={linha}
            type="range"
            min={0}
            max={1}
            step={0.001}
            defaultValue={0}
            className="min-w-0 flex-1 accent-primary"
            aria-label="Posição na animação"
            onChange={(e) => {
              tocar(false)
              controle.current.ir(Number(e.target.value))
            }}
          />
        </div>
      )}
    </div>
  )
}
