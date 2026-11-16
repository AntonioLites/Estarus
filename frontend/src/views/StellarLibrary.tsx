import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Crosshair, Orbit, Sparkles } from 'lucide-react'
import '../styles/stellar-library.css'
import { matchesAnyName } from '../core/wikilinks'
import { colorForKind, type KnowledgeGraph, type KnowledgeNode } from './libraryShared'
import { buildStarScene, type Scene3D } from '../core/stellar3d'
import { NebulaRenderer } from './stellar3dRenderer'

/**
 * Constelación — el tercer modo del contenido de la Biblioteca (junto a Lista
 * y Mapa). Vive DENTRO de la página: ocupa solo el hueco del contenido y no
 * lleva chrome propio — la cabecera, la barra de vistas y la subbarra son las
 * de la Biblioteca y no se mueven al entrar aquí. La búsqueda y los filtros
 * de la barra lateral gobiernan el cielo igual que gobiernan la lista y el
 * mapa 2D; el panel de detalle de la derecha es el compartido.
 */

const prefersReducedMotion = () =>
  typeof window !== 'undefined' && window.matchMedia?.('(prefers-reduced-motion: reduce)').matches

export default function KnowledgeSky({
  graph,
  visibleGraph,
  search,
  kindFilter,
  onKindFilter,
  selectedID,
  onSelect,
  onFallback,
}: {
  /** Grafo completo (solo para encuadrar la cámara al cambiar de bóveda). */
  graph: KnowledgeGraph
  /** Grafo ya filtrado por la barra lateral y la búsqueda: la escena que se pinta. */
  visibleGraph: KnowledgeGraph
  search: string
  kindFilter: string
  onKindFilter: (kind: string) => void
  selectedID: string
  onSelect: (node: KnowledgeNode) => void
  /** Vuelta a la lista cuando el equipo no puede con WebGL. */
  onFallback: () => void
}) {
  const [autoRotate, setAutoRotate] = useState(() => !prefersReducedMotion())
  const [centering, setCentering] = useState(false)
  const [webglFailed, setWebglFailed] = useState(false)

  const shellRef = useRef<HTMLDivElement | null>(null)
  const glCanvasRef = useRef<HTMLCanvasElement | null>(null)
  const overlayRef = useRef<HTMLCanvasElement | null>(null)
  const rendererRef = useRef<NebulaRenderer | null>(null)
  const sceneRef = useRef<Scene3D | null>(null)
  const hoverIndexRef = useRef(-1)
  const focusIndexRef = useRef(-1)
  const dprRef = useRef(1)
  const searchRef = useRef(search)
  const kindFilterRef = useRef(kindFilter)
  const selectedRef = useRef(selectedID)

  const nodeMatches = useCallback((node: KnowledgeNode, query: string) => {
    if (!query) return true
    return (
      matchesAnyName(node, query) ||
      node.kind.includes(query) ||
      node.preview.toLowerCase().includes(query) ||
      node.tags.some((tag) => tag.includes(query))
    )
  }, [])

  // Espejos para el bucle de dibujo: asignados en efectos, nunca en pleno render.
  useEffect(() => { searchRef.current = search }, [search])
  useEffect(() => { kindFilterRef.current = kindFilter }, [kindFilter])
  useEffect(() => { selectedRef.current = selectedID }, [selectedID])
  const onSelectRef = useRef(onSelect)
  useEffect(() => { onSelectRef.current = onSelect }, [onSelect])

  /* ── el cielo 3D: renderizador, bucle, superposición y controles ─────── */

  useEffect(() => {
    const glCanvas = glCanvasRef.current
    const overlay = overlayRef.current
    if (!glCanvas || !overlay) return

    let renderer: NebulaRenderer
    try {
      renderer = new NebulaRenderer(glCanvas, overlay)
    } catch {
      setWebglFailed(true)
      return
    }
    rendererRef.current = renderer

    // Redimensionado.
    const resize = () => {
      const shell = shellRef.current
      if (!shell) return
      const rect = shell.getBoundingClientRect()
      const dpr = Math.min(2, window.devicePixelRatio || 1)
      dprRef.current = dpr
      renderer.resize(rect.width, rect.height, dpr)
    }
    resize()
    const observer = new ResizeObserver(resize)
    observer.observe(shellRef.current!)

    // Superposición 2D: etiquetas, retícula y meteoros.
    const reducedMotion = prefersReducedMotion()
    const meteors: Array<{ x: number; y: number; vx: number; vy: number; born: number; life: number }> = []
    let nextMeteor = 5
    const drawOverlay = (time: number) => {
      const ctx = overlay.getContext('2d')
      if (!ctx) return
      const w = renderer.cssWidth.value
      const h = renderer.cssHeight.value
      ctx.setTransform(dprRef.current, 0, 0, dprRef.current, 0, 0)
      ctx.clearRect(0, 0, w, h)
      const scene = sceneRef.current
      if (!scene || !scene.stars.length) return

      if (!reducedMotion && time > nextMeteor) {
        const fromLeft = Math.random() > 0.5
        meteors.push({
          x: w * (0.15 + Math.random() * 0.7),
          y: h * (0.04 + Math.random() * 0.25),
          vx: (fromLeft ? 1 : -1) * (260 + Math.random() * 160),
          vy: 140 + Math.random() * 120,
          born: time,
          life: 1.1 + Math.random() * 0.5,
        })
        nextMeteor = time + 9 + Math.random() * 11
      }
      for (let i = meteors.length - 1; i >= 0; i--) {
        const m = meteors[i]
        const age = time - m.born
        if (age > m.life) { meteors.splice(i, 1); continue }
        const fade = Math.sin(Math.PI * Math.min(1, age / m.life))
        const x = m.x + m.vx * age
        const y = m.y + m.vy * age
        const tailX = x - m.vx * 0.16
        const tailY = y - m.vy * 0.16
        const trail = ctx.createLinearGradient(x, y, tailX, tailY)
        trail.addColorStop(0, `rgba(235,240,255,${(0.75 * fade).toFixed(3)})`)
        trail.addColorStop(1, 'rgba(235,240,255,0)')
        ctx.strokeStyle = trail
        ctx.lineWidth = 1.6
        ctx.beginPath()
        ctx.moveTo(x, y)
        ctx.lineTo(tailX, tailY)
        ctx.stroke()
      }

      const query = searchRef.current.trim().toLowerCase()
      const focusIdx = focusIndexRef.current
      const screen = renderer.screen

      // Etiquetas de constelación en sus centroides.
      ctx.textAlign = 'center'
      try {
        ;(ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = '4px'
      } catch {
        /* navegadores sin letterSpacing */
      }
      ctx.font = '700 11px system-ui, -apple-system, "Segoe UI", sans-serif'
      for (const cluster of scene.clusters) {
        const p = renderer.project(cluster.x, cluster.y, cluster.z)
        if (p.behind || p.depth > 5200) continue
        const alpha = kindFilterRef.current && kindFilterRef.current !== cluster.kind ? 0.12 : 0.42
        ctx.fillStyle = hexAlpha(colorForKind(cluster.kind), alpha)
        ctx.fillText(`${cluster.kind.toUpperCase()} · ${cluster.count}`, p.x, p.y - 36)
      }
      try {
        ;(ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = '0px'
      } catch {
        /* sin soporte */
      }

      // Etiquetas de estrellas: enfocada, vecinas, coincidencias y, al acercarse,
      // las notas más conectadas.
      const pill = (sx: number, sy: number, radius: number, text: string, accent: string) => {
        const label = text.length > 26 ? text.slice(0, 25) + '…' : text
        ctx!.font = '600 11px system-ui, -apple-system, "Segoe UI", sans-serif'
        ctx!.textAlign = 'center'
        const tw = ctx!.measureText(label).width
        ctx!.fillStyle = 'rgba(8,10,20,.62)'
        ctx!.beginPath()
        ctx!.roundRect(sx - tw / 2 - 5, sy + radius + 6, tw + 10, 16, 5)
        ctx!.fill()
        ctx!.fillStyle = accent
        ctx!.fillText(label, sx, sy + radius + 17)
      }
      const focusId = focusIdx >= 0 ? scene.stars[focusIdx].id : ''
      let drawn = 0
      for (let i = 0; i < scene.stars.length && drawn < 46; i++) {
        const depth = screen[i * 3 + 2]
        if (depth <= 0) continue
        const sx = screen[i * 3]
        const sy = screen[i * 3 + 1]
        if (sx < -80 || sy < -40 || sx > w + 80 || sy > h + 40) continue
        const star = scene.stars[i]
        const isFocus = i === focusIdx
        const isNeighbour = !isFocus && focusId ? (scene.neighbours.get(focusId)?.has(star.id) ?? false) : false
        const matched = query ? nodeMatches(star, query) : false
        const close = renderer.distance < 1150
        const show =
          isFocus ||
          (matched && depth < 3600) ||
          (isNeighbour && depth < 2400) ||
          (close && depth < 2200 && (star.degree >= 2 || star.r >= 6.8))
        if (!show) continue
        const pr = Math.max(3, Math.min(60, star.r * Math.pow(900 / depth, 0.55)))
        drawn++
        pill(sx, sy, pr, star.title, isFocus ? rgbaOf(star.rgb, 1) : 'rgba(236,240,250,.94)')
      }

      // Retícula giratoria sobre la estrella seleccionada.
      const selIdx = selectedRef.current ? (scene.indexOf.get(selectedRef.current) ?? -1) : -1
      if (selIdx >= 0 && screen[selIdx * 3 + 2] > 0) {
        const sx = screen[selIdx * 3]
        const sy = screen[selIdx * 3 + 1]
        const depth = screen[selIdx * 3 + 2]
        const pr = Math.max(6, Math.min(70, scene.stars[selIdx].r * Math.pow(900 / depth, 0.55)))
        ctx.setLineDash([4, 5])
        ctx.lineDashOffset = -time * 16
        ctx.strokeStyle = rgbaOf(scene.stars[selIdx].rgb, 0.85)
        ctx.lineWidth = 1.4
        ctx.beginPath()
        ctx.arc(sx, sy, Math.max(13, pr + 8), 0, Math.PI * 2)
        ctx.stroke()
        ctx.setLineDash([])
      }
      // Aro fino sobre la estrella bajo el cursor.
      if (hoverIndexRef.current >= 0 && hoverIndexRef.current !== focusIdx && screen[hoverIndexRef.current * 3 + 2] > 0) {
        const hx = screen[hoverIndexRef.current * 3]
        const hy = screen[hoverIndexRef.current * 3 + 1]
        const hDepth = screen[hoverIndexRef.current * 3 + 2]
        const hpr = Math.max(6, Math.min(70, scene.stars[hoverIndexRef.current].r * Math.pow(900 / hDepth, 0.55)))
        ctx.strokeStyle = 'rgba(236,240,250,.45)'
        ctx.lineWidth = 1.1
        ctx.beginPath()
        ctx.arc(hx, hy, hpr + 5, 0, Math.PI * 2)
        ctx.stroke()
      }
    }

    // Bucle de dibujo. El alfa de cada estrella (búsqueda, foco, vecinos) se
    // recalcula por fotograma: son floats, la GPU lo agradece.
    let raf = 0
    let last = 0
    const dim = (index: number) => {
      const scene = sceneRef.current
      if (!scene) return 1
      const query = searchRef.current.trim().toLowerCase()
      if (query) return nodeMatches(scene.stars[index], query) ? 1 : 0.1
      const focus = focusIndexRef.current
      if (focus < 0 || focus >= scene.stars.length) return 1
      if (index === focus) return 1
      return scene.neighbours.get(scene.stars[focus].id)?.has(scene.stars[index].id) ? 1 : 0.16
    }
    const loop = (time: number) => {
      raf = requestAnimationFrame(loop)
      const t = time / 1000
      const dt = Math.min(0.05, last ? (time - last) / 1000 : 0.016)
      last = time
      if (document.hidden) return
      const scene = sceneRef.current
      if (scene) {
        const hover = hoverIndexRef.current
        const selIdx = selectedRef.current ? (scene.indexOf.get(selectedRef.current) ?? -1) : -1
        focusIndexRef.current = hover >= 0 ? hover : selIdx
      }
      renderer.render(t, dt, { dim, focusIndex: focusIndexRef.current })
      drawOverlay(t)
    }
    raf = requestAnimationFrame(loop)

    /* ── navegación: orbitar, desplazar, zoom, viajar ──────────────────── */
    let dragging = false
    let panning = false
    let moved = false
    let lastX = 0
    let lastY = 0
    const down = (event: PointerEvent) => {
      dragging = true
      panning = event.button === 2 || event.shiftKey
      moved = false
      lastX = event.clientX
      lastY = event.clientY
      glCanvas.setPointerCapture(event.pointerId)
    }
    const pick = (event: PointerEvent) => {
      const rect = glCanvas.getBoundingClientRect()
      return renderer.pickAt(event.clientX - rect.left, event.clientY - rect.top)
    }
    const move = (event: PointerEvent) => {
      if (dragging) {
        const dx = event.clientX - lastX
        const dy = event.clientY - lastY
        if (Math.abs(dx) + Math.abs(dy) > 3) moved = true
        lastX = event.clientX
        lastY = event.clientY
        if (moved) {
          if (panning) renderer.panBy(dx, dy)
          else renderer.orbitBy(dx, dy)
        }
        return
      }
      const hit = pick(event)
      if (hit !== hoverIndexRef.current) {
        hoverIndexRef.current = hit
        glCanvas.style.cursor = hit >= 0 ? 'pointer' : 'grab'
      }
    }
    const up = (event: PointerEvent) => {
      if (!dragging) return
      dragging = false
      panning = false
      if (glCanvas.hasPointerCapture(event.pointerId)) glCanvas.releasePointerCapture(event.pointerId)
      if (!moved && event.button !== 2) {
        const hit = pick(event)
        const scene = sceneRef.current
        if (hit >= 0 && scene) onSelectRef.current(scene.stars[hit])
      }
    }
    const cancel = () => {
      dragging = false
      panning = false
    }
    const wheel = (event: WheelEvent) => {
      event.preventDefault()
      // Rueda hacia arriba = acercar (convención estándar).
      renderer.zoomBy(event.deltaY > 0 ? 1.13 : 0.88)
    }
    const double = (event: MouseEvent) => {
      const rect = glCanvas.getBoundingClientRect()
      const hit = renderer.pickAt(event.clientX - rect.left, event.clientY - rect.top)
      if (hit >= 0) renderer.focusOn(hit)
    }
    const context = (event: MouseEvent) => event.preventDefault()
    const leave = () => {
      if (!dragging) hoverIndexRef.current = -1
    }
    glCanvas.addEventListener('pointerdown', down)
    glCanvas.addEventListener('pointermove', move)
    glCanvas.addEventListener('pointerup', up)
    glCanvas.addEventListener('pointercancel', cancel)
    glCanvas.addEventListener('wheel', wheel, { passive: false })
    glCanvas.addEventListener('dblclick', double)
    glCanvas.addEventListener('contextmenu', context)
    glCanvas.addEventListener('pointerleave', leave)

    /* ── teclado: orbitar, zoom y encuadre sin ratón ───────────────────── */
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable)) return
      if (event.ctrlKey || event.metaKey || event.altKey) return
      switch (event.key) {
        case 'ArrowLeft': renderer.orbitBy(-52, 0); break
        case 'ArrowRight': renderer.orbitBy(52, 0); break
        case 'ArrowUp': renderer.orbitBy(0, -38); break
        case 'ArrowDown': renderer.orbitBy(0, 38); break
        case '+': case '=': renderer.zoomBy(0.88); break
        case '-': case '_': renderer.zoomBy(1.13); break
        case 'r': case 'R': centerRef.current(); break
        default: return
      }
      event.preventDefault()
    }
    window.addEventListener('keydown', onKey)

    return () => {
      cancelAnimationFrame(raf)
      observer.disconnect()
      glCanvas.removeEventListener('pointerdown', down)
      glCanvas.removeEventListener('pointermove', move)
      glCanvas.removeEventListener('pointerup', up)
      glCanvas.removeEventListener('pointercancel', cancel)
      glCanvas.removeEventListener('wheel', wheel)
      glCanvas.removeEventListener('dblclick', double)
      glCanvas.removeEventListener('contextmenu', context)
      glCanvas.removeEventListener('pointerleave', leave)
      window.removeEventListener('keydown', onKey)
      renderer.dispose()
      rendererRef.current = null
    }
    // onSelectRef y centerRef son estables por naturaleza: leen estado vía refs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    rendererRef.current?.setAutoRotate(autoRotate)
  }, [autoRotate, webglFailed])

  // Escena nueva a la GPU. El encuadre automático solo la primera vez y al
  // cambiar de bóveda: refrescar el grafo no debe sacudir la cámara.
  const scene = useMemo(() => buildStarScene(visibleGraph), [visibleGraph])
  const fittedVaultRef = useRef('')
  useEffect(() => {
    sceneRef.current = scene
    hoverIndexRef.current = -1
    const renderer = rendererRef.current
    if (!renderer) return
    renderer.setScene(scene)
    if (fittedVaultRef.current !== graph.vault_path) {
      fittedVaultRef.current = graph.vault_path
      renderer.resetView()
    }
  }, [scene, graph.vault_path])

  const centerView = useCallback(() => {
    rendererRef.current?.resetView()
    setCentering(true)
    window.setTimeout(() => setCentering(false), 650)
  }, [])
  const centerRef = useRef(centerView)
  useEffect(() => { centerRef.current = centerView }, [centerView])

  return (
    <div className="stellar-view" ref={shellRef}>
      <canvas ref={glCanvasRef} className="stellar-canvas" aria-label="Galaxia 3D de la biblioteca" />
      <canvas ref={overlayRef} className="stellar-overlay" aria-hidden="true" />

      <div className="stellar-legend">
        {[...new Set(graph.nodes.map((node) => node.kind))].map((kind) => {
          const count = graph.nodes.filter((node) => node.kind === kind).length
          const active = kindFilter === kind
          return (
            <button
              key={kind}
              className={active ? 'active' : ''}
              onClick={() => onKindFilter(kind)}
              title={active ? 'Ver todas las constelaciones' : `Aislar la constelación ${kind}`}
            >
              <i style={{ background: colorForKind(kind), boxShadow: `0 0 10px ${colorForKind(kind)}` }} />
              {kind} <b>{count}</b>
            </button>
          )
        })}
      </div>

      <div className="stellar-controls">
        <button
          className={autoRotate ? 'active' : ''}
          onClick={() => setAutoRotate((value) => !value)}
          aria-pressed={autoRotate}
          title="Giro lento automático del cielo"
        >
          <Orbit size={16} /> Giro
        </button>
        <button className={centering ? 'pulse' : ''} onClick={centerView} title="Encuadrar toda la galaxia (R)">
          <Crosshair size={16} /> Encuadrar
        </button>
      </div>

      <div className="stellar-hint" aria-hidden="true">
        Arrastra para orbitar · Rueda para acercar · Botón derecho desplaza · Doble clic viaja a una estrella
      </div>

      {webglFailed && (
        <div className="stellar-webgl-fallback">
          <Sparkles size={30} />
          <strong>Tu equipo no pudo encender el cielo 3D</strong>
          <p>La Constelación necesita aceleración gráfica (WebGL). La lista de notas sigue completa.</p>
          <button onClick={onFallback}>Ir a la lista de notas</button>
        </div>
      )}
    </div>
  )
}

function hexAlpha(hex: string, alpha: number) {
  const a = Math.round(Math.max(0, Math.min(1, alpha)) * 255)
    .toString(16)
    .padStart(2, '0')
  return hex + a
}

function rgbaOf(rgb: readonly number[], alpha: number) {
  return `rgba(${Math.round(rgb[0] * 255)},${Math.round(rgb[1] * 255)},${Math.round(rgb[2] * 255)},${alpha})`
}
