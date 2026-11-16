import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  BookOpen,
  CalendarDays,
  Check,
  ChevronRight,
  CircleDot,
  ClipboardCopy,
  CornerDownLeft,
  ExternalLink,
  FileText,
  Folder,
  FolderOpen,
  Link2,
  List,
  LoaderCircle,
  Map as MapIcon,
  Network,
  Orbit,
  Pencil,
  Plus,
  RefreshCw,
  Save,
  Search,
  Shuffle,
  Sparkles,
  Star,
  Trash2,
  Type,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react'
import '../styles/knowledge.css'
import { AUTO_SAVE_IDLE_MS, AUTO_SAVE_TICK_MS, shouldAutoSave } from '../core/autoSave'
import { isDeleteConfirmed, nextPendingDelete } from '../core/deleteConfirm'
import { formatUserError } from '../core/workspaceShared'
import { RichNote } from '../components/RichNote'
import { WikiTextArea } from '../components/WikiTextArea'
import { NotePath } from '../components/NotePath'
import {
  ghostTargets,
  linkNeighbours,
  matchesAnyName,
  nextTagSearch,
  noteMetrics,
  orphanIDs,
  resolveWikiTarget,
  tagCounts,
  titleFromGhost,
  wikiLinkFor,
  sortKnowledgeNodes,
  invalidNoteNameReason,
  folderStats,
  mentionNodesFor,
  clipboardPathFor,
  headingLinkFor,
  pickRandomIndex,
} from '../core/wikilinks'
import { folderMatch, parseSearchOperators, tagMatch } from '../core/searchFilters'
import { outlineFor, activeOutlineSlug } from '../core/outline'
import { countTasks } from '../core/tasks'
import {
  colorForKind,
  knowledgeBridge,
  type KnowledgeDocument,
  type KnowledgeGraph,
  type KnowledgeNode,
  type LibraryOpenApi,
  type VaultStats,
} from './libraryShared'
import { readLibraryView, saveLibraryView, type LibraryViewMode } from '../core/library-view'
import { buildWebLayout } from '../core/knowledge-web'
import QuickSwitcher from '../components/QuickSwitcher'
import KnowledgeSky from './StellarLibrary'

type GraphNode = KnowledgeNode & { x: number; y: number; radius: number; color: string; degree: number }

/**
 * KnowledgeWeb — grafo de conexiones estilo Obsidian: simulación de fuerzas
 * pre-calculada (repulsión + muelles + centro) que se asienta una vez y NO
 * consume CPU después; cámara con arrastre/zoom y resaltado de vecinos.
 */
function KnowledgeWeb({
  graph,
  selectedID,
  onSelect,
  search,
}: {
  graph: KnowledgeGraph
  selectedID: string
  onSelect: (node: KnowledgeNode) => void
  search: string
}) {
  const containerRef = useRef<HTMLDivElement>(null)
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const camera = useRef({ x: 0, y: 0, zoom: 1 })
  const hoverRef = useRef<string>('')
  const sizeRef = useRef({ w: 0, h: 0 })
  const dprRef = useRef(1)

  // --- Layout organizado (una vez por grafo) -------------------------------
  // Constelaciones por tipo con territorio propio y hubs al corazón; la
  // relajación es local a cada grupo, así que buscar no revuelve el mapa.
  const layout = useMemo(() => buildWebLayout(graph), [graph])

  const neighbours = useMemo(() => {
    const map = new Map<string, Set<string>>()
    for (const [ai, bi] of layout.edges) {
      const a = layout.nodes[ai]?.id
      const b = layout.nodes[bi]?.id
      if (!a || !b) continue
      if (!map.has(a)) map.set(a, new Set())
      if (!map.has(b)) map.set(b, new Set())
      map.get(a)!.add(b)
      map.get(b)!.add(a)
    }
    return map
  }, [layout])

  const draw = useCallback(() => {
    const canvas = canvasRef.current
    const shell = containerRef.current
    if (!canvas || !shell) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return
    const { w, h } = sizeRef.current
    if (w < 4 || h < 4) return
    ctx.setTransform(dprRef.current, 0, 0, dprRef.current, 0, 0)
    ctx.clearRect(0, 0, w, h)

    const cam = camera.current
    const toScreen = (x: number, y: number): [number, number] => [w / 2 + (x - cam.x) * cam.zoom, h / 2 + (y - cam.y) * cam.zoom]

    const query = search.trim().toLowerCase()
    const matches = (node: GraphNode) =>
      !query || matchesAnyName(node, query) || node.kind.includes(query) || node.tags.some((tag) => tag.includes(query))
    const focusID = hoverRef.current || selectedID
    const focusSet = focusID ? neighbours.get(focusID) : undefined

    // Territorios de constelación: un halo de color bajo cada grupo para que
    // el mapa se lea por zonas y no como una nube suelta.
    for (const cluster of layout.clusters) {
      const [cx, cy] = toScreen(cluster.x, cluster.y)
      const rr = Math.max(60, (cluster.radius + 46) * cam.zoom)
      const halo = ctx.createRadialGradient(cx, cy, rr * 0.15, cx, cy, rr * 1.6)
      halo.addColorStop(0, colorForKind(cluster.kind) + '16')
      halo.addColorStop(1, colorForKind(cluster.kind) + '00')
      ctx.fillStyle = halo
      ctx.beginPath()
      ctx.arc(cx, cy, rr * 1.6, 0, Math.PI * 2)
      ctx.fill()
    }

    // Aristas.
    for (const [ai, bi] of layout.edges) {
      const na = layout.nodes[ai]
      const nb = layout.nodes[bi]
      const a = toScreen(na.x, na.y)
      const b = toScreen(nb.x, nb.y)
      const activePair = focusID && (na.id === focusID || nb.id === focusID)
      const dimmed = (focusID && !activePair) || (query && (!matches(na) || !matches(nb)))
      ctx.strokeStyle = dimmed
        ? 'rgba(140,114,255,.05)'
        : activePair
          ? 'rgba(150,127,255,.5)'
          : 'rgba(140,114,255,.16)'
      ctx.lineWidth = activePair ? 1.8 : 1
      ctx.beginPath()
      ctx.moveTo(a[0], a[1])
      ctx.lineTo(b[0], b[1])
      ctx.stroke()
    }

    // Nombre de cada constelación sobre su centroide.
    ctx.textAlign = 'center'
    try {
      ;(ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = '3px'
    } catch {
      /* navegadores sin letterSpacing */
    }
    ctx.font = '700 10px system-ui, -apple-system, "Segoe UI", sans-serif'
    for (const cluster of layout.clusters) {
      const [cx, cy] = toScreen(cluster.x, cluster.y)
      ctx.fillStyle = colorForKind(cluster.kind) + (cam.zoom >= 0.6 ? '88' : '55')
      ctx.fillText(`${cluster.kind.toUpperCase()} · ${cluster.count}`, cx, cy - (cluster.radius + 26) * cam.zoom)
    }
    try {
      ;(ctx as CanvasRenderingContext2D & { letterSpacing: string }).letterSpacing = '0px'
    } catch {
      /* sin soporte */
    }

    // Nodos.
    for (const node of layout.nodes) {
      const [sx, sy] = toScreen(node.x, node.y)
      if (sx < -80 || sy < -60 || sx > w + 80 || sy > h + 60) continue
      const r = node.radius * cam.zoom
      const isFocus = node.id === focusID
      const isNeighbour = focusSet?.has(node.id) ?? false
      const dimmed = query ? !matches(node) : focusID ? !isFocus && !isNeighbour : false
      const alpha = dimmed ? 0.16 : 1

      ctx.globalAlpha = alpha
      // Halo suave del color del tipo.
      const glow = ctx.createRadialGradient(sx, sy, r * 0.4, sx, sy, r * 2.6)
      glow.addColorStop(0, node.color + '55')
      glow.addColorStop(1, node.color + '00')
      ctx.fillStyle = glow
      ctx.beginPath()
      ctx.arc(sx, sy, r * 2.6, 0, Math.PI * 2)
      ctx.fill()
      // Disco.
      ctx.fillStyle = node.color
      ctx.beginPath()
      ctx.arc(sx, sy, r, 0, Math.PI * 2)
      ctx.fill()
      // Borde del seleccionado/hover.
      if (node.id === selectedID || node.id === hoverRef.current) {
        ctx.strokeStyle = 'rgba(255,255,255,.85)'
        ctx.lineWidth = 2
        ctx.beginPath()
        ctx.arc(sx, sy, r + 3.5, 0, Math.PI * 2)
        ctx.stroke()
      }
      // Etiqueta (siempre en el seleccionado/hover; el resto según zoom/degree).
      const showLabel = !dimmed && (isFocus || isNeighbour || cam.zoom >= 0.85 || node.degree >= 2)
      if (showLabel && cam.zoom > 0.5) {
        const label = node.title.length > 26 ? node.title.slice(0, 25) + '…' : node.title
        ctx.font = '600 11px system-ui, -apple-system, "Segoe UI", sans-serif'
        ctx.textAlign = 'center'
        ctx.fillStyle = 'rgba(0,0,0,.55)'
        const tw = ctx.measureText(label).width
        ctx.fillRect(sx - tw / 2 - 4, sy + r + 4, tw + 8, 15)
        ctx.fillStyle = 'rgba(240,242,248,.92)'
        ctx.fillText(label, sx, sy + r + 15)
      }
      ctx.globalAlpha = 1
    }
  }, [graph, layout, neighbours, search, selectedID])

  useEffect(() => {
    const canvas = canvasRef.current
    const shell = containerRef.current
    if (!canvas || !shell) return
    const resize = () => {
      const rect = shell.getBoundingClientRect()
      const dpr = Math.min(2, window.devicePixelRatio || 1)
      sizeRef.current = { w: rect.width, h: rect.height }
      dprRef.current = dpr
      canvas.width = Math.max(1, Math.round(rect.width * dpr))
      canvas.height = Math.max(1, Math.round(rect.height * dpr))
      canvas.style.width = `${rect.width}px`
      canvas.style.height = `${rect.height}px`
      draw()
    }
    resize()
    const observer = new ResizeObserver(resize)
    observer.observe(shell)

    const nodeAt = (clientX: number, clientY: number): GraphNode | null => {
      const rect = canvas.getBoundingClientRect()
      const cam = camera.current
      const wx = (clientX - rect.left - sizeRef.current.w / 2) / cam.zoom + cam.x
      const wy = (clientY - rect.top - sizeRef.current.h / 2) / cam.zoom + cam.y
      let best: GraphNode | null = null
      let bestDist = Infinity
      for (const node of layout.nodes) {
        const dist = Math.hypot(node.x - wx, node.y - wy)
        if (dist < node.radius + 6 / cam.zoom && dist < bestDist) {
          best = node
          bestDist = dist
        }
      }
      return best
    }

    let dragging = false
    let moved = false
    let lastX = 0
    let lastY = 0
    const pointerDown = (event: PointerEvent) => {
      dragging = true
      moved = false
      lastX = event.clientX
      lastY = event.clientY
    }
    const pointerMove = (event: PointerEvent) => {
      if (dragging) {
        const dx = event.clientX - lastX
        const dy = event.clientY - lastY
        if (Math.abs(dx) + Math.abs(dy) > 2) moved = true
        camera.current.x -= dx / camera.current.zoom
        camera.current.y -= dy / camera.current.zoom
        lastX = event.clientX
        lastY = event.clientY
        draw()
        return
      }
      const hit = nodeAt(event.clientX, event.clientY)
      const nextID = hit?.id || ''
      if (nextID !== hoverRef.current) {
        hoverRef.current = nextID
        canvas.style.cursor = hit ? 'pointer' : 'grab'
        draw()
      }
    }
    const pointerUp = (event: PointerEvent) => {
      dragging = false
      if (!moved) {
        const hit = nodeAt(event.clientX, event.clientY)
        if (hit) onSelect({ id: hit.id, title: hit.title, path: hit.path, folder: hit.folder, kind: hit.kind, tags: hit.tags, modified: hit.modified, size: hit.size, preview: hit.preview })
      }
    }
    const wheel = (event: WheelEvent) => {
      event.preventDefault()
      const cam = camera.current
      cam.zoom = Math.max(0.42, Math.min(2.5, cam.zoom * (event.deltaY < 0 ? 1.12 : 0.9)))
      draw()
    }
    canvas.addEventListener('pointerdown', pointerDown)
    canvas.addEventListener('pointermove', pointerMove)
    canvas.addEventListener('pointerup', pointerUp)
    canvas.addEventListener('wheel', wheel, { passive: false })
    return () => {
      observer.disconnect()
      canvas.removeEventListener('pointerdown', pointerDown)
      canvas.removeEventListener('pointermove', pointerMove)
      canvas.removeEventListener('pointerup', pointerUp)
      canvas.removeEventListener('wheel', wheel)
    }
  }, [layout, draw, onSelect])

  const zoom = (factor: number) => {
    camera.current.zoom = Math.max(0.42, Math.min(2.5, camera.current.zoom * factor))
    draw()
  }

  return (
    <div className="stellar-canvas-shell" ref={containerRef}>
      <canvas ref={canvasRef} aria-label="Mapa de conexiones de la biblioteca" />
      <div className="stellar-zoom"><button onClick={() => zoom(1.18)}><ZoomIn size={17} /></button><button onClick={() => zoom(0.84)}><ZoomOut size={17} /></button></div>
      <div className="stellar-instructions"><Orbit size={15} /> Arrastra el fondo para moverte · rueda para acercar · pulsa una nota para abrirla</div>
    </div>
  )
}

/** Nota completa con formato ver en components/RichNote. */

function ClassicLibraryView({ mode, onModeChange, registerOpen, onOpenSwitcher }: { mode: 'list' | 'map' | 'constellation'; onModeChange: (mode: 'list' | 'map' | 'constellation') => void; registerOpen?: (api: LibraryOpenApi) => void; onOpenSwitcher?: () => void }) {
  const [graph, setGraph] = useState<KnowledgeGraph>({ vault_path: '', nodes: [], edges: [] })
  const [loading, setLoading] = useState(true)
  const [search, setSearch] = useState('')
  const [kindFilter, setKindFilter] = useState('')
  const [sortMode, setSortMode] = useState<'title' | 'modified'>('title')
  const [folderOnly, setFolderOnly] = useState('')
  const [orphanOnly, setOrphanOnly] = useState(false)
  const [selected, setSelected] = useState<KnowledgeNode | null>(null)
  const [document, setDocument] = useState<KnowledgeDocument | null>(null)
  const [editing, setEditing] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saved, setSaved] = useState(false)
  const [copiedLink, setCopiedLink] = useState(false)
  const [copiedPath, setCopiedPath] = useState(false)
  const [copiedHeading, setCopiedHeading] = useState('')
  const previewRef = useRef<HTMLDivElement | null>(null)
  const outline = useMemo(() => outlineFor(document?.content || ''), [document?.content])
  const jumpToHeading = (slug: string) => {
    // Como l'«Outline» de Obsidian: la chip desplaza la vista previa hasta
    // el título col anclaxe que stampia RichNote (data-heading).
    const target = previewRef.current?.querySelector(`[data-heading="${slug}"]`)
    target?.scrollIntoView({ behavior: 'smooth', block: 'start' })
  }
  // Scroll spy: la chip de la sección que se está lleyendo márcase sola
  // (con una «›» per antex), como nel «Outline» de Obsidian.
  const [activeSlug, setActiveSlug] = useState('')
  useEffect(() => {
    setActiveSlug('')
    const container = previewRef.current
    if (!container || outline.length === 0) return
    const measure = () => {
      const base = container.getBoundingClientRect().top - container.scrollTop
      const pairs: { slug: string; top: number }[] = []
      for (const entry of outline) {
        const el = container.querySelector(`[data-heading="${entry.slug}"]`)
        if (el) pairs.push({ slug: entry.slug, top: el.getBoundingClientRect().top - base })
      }
      setActiveSlug(activeOutlineSlug(pairs, container.scrollTop))
    }
    const raf = requestAnimationFrame(measure)
    container.addEventListener('scroll', measure)
    return () => { cancelAnimationFrame(raf); container.removeEventListener('scroll', measure) }
  }, [document, outline])
  const [newNoteOpen, setNewNoteOpen] = useState(false)
  const [newNote, setNewNote] = useState({ title: '', folder: 'Notas', kind: 'nota', content: '' })
  const [message, setMessage] = useState('')
  const [vaultStats, setVaultStats] = useState<VaultStats | null>(null)
  const [linking, setLinking] = useState<string | null>(null)
  const [renaming, setRenaming] = useState(false)
  const [renameDraft, setRenameDraft] = useState('')
  const [renamingBusy, setRenamingBusy] = useState(false)

  const refresh = async () => {
    try {
      const result = await knowledgeBridge()?.GetKnowledgeGraph()
      if (result) setGraph(result)
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setLoading(false)
    }
    // Les cifres de la barra van tres del grafo, anque nun se muerda la
    // vista si la ponte vieya toviera no conozer GetVaultStats.
    try {
      const stats = await knowledgeBridge()?.GetVaultStats?.()
      if (stats) setVaultStats(stats)
    } catch { /* barra guapa ensin cifres: no es drama */ }
  }

  useEffect(() => { void refresh() }, [])

  // Xeneración de la última nota escoyida: si el ReadKnowledgeNote de una
  // selección vieya llega después que el de la nueva, se descarta — si no,
  // el cuadro de edición amosaríase una nota y Guardar escribiríase no otra.
  const selectSeq = useRef(0)
  const selectNode = async (node: KnowledgeNode) => {
    const seq = ++selectSeq.current
    setSelected(node)
    setEditing(false)
    setSaved(false)
    setRenaming(false)
    try {
      const result = await knowledgeBridge()?.ReadKnowledgeNote(node.path)
      if (result && selectSeq.current === seq) setDocument(result)
    } catch (reason) {
      if (selectSeq.current === seq) setMessage(formatUserError(reason))
    }
  }

  // «Enllazar» na fila de menciones: convierte la primera mención pelada de
  // la nota seleccionada dentro de otra nota nun [[enllaz]] de verdad, como
  // hace Obsidian. Si el cuerpo abierto y el de la nota mutada, recargarlo
  // pa que el editor no sobrescriba el cambio al guardar.
  const linkMention = async (node: KnowledgeNode) => {
    if (!selected) return
    setLinking(node.id)
    try {
      await knowledgeBridge()?.LinkKnowledgeMention?.(node.path, selected.title)
      const refreshed = await knowledgeBridge()?.GetKnowledgeGraph()
      if (refreshed) setGraph(refreshed)
      if (document?.path === node.path) {
        const reopened = await knowledgeBridge()?.ReadKnowledgeNote(node.path)
        if (reopened) setDocument(reopened)
      }
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setLinking(null)
    }
  }

  // Que el quick switcher de la portada sepa abrir notas de esta vista.
  // La manija vive en un ref para que el efecto se registre una sola vez y
  // siempre caiga en el cierre frescos (graph, selectNode cambian a cada rato).
  const openApiRef = useRef<(node: KnowledgeNode) => void>(() => undefined)
  const openTitleRef = useRef<(raw: string) => void>(() => undefined)

  // [[enlace]] que casa abre; fantasma crea. La red se teje sola.
  const openWikiTarget = async (raw: string) => {
    const target = resolveWikiTarget(graph.nodes, raw)
    if (target) { void selectNode(target); return }
    // Como el modal de crear notes, el camín del fantasma pasa les torgales
    // de Windows: nun se crea nada con nomes prohibidos. La carpeta del
    // estilo «[[Carpeta/Nota]]» resólvese pel cabero nome.
    const title = (raw.trim().split('/').pop() ?? '').trim()
    if (!title) return
    const ghostProblem = invalidNoteNameReason(title)
    if (ghostProblem) { setMessage(ghostProblem); return }
    try {
      const created = await knowledgeBridge()?.CreateKnowledgeNote?.({ title, folder: '', kind: 'nota', content: `# ${title}\n\n` })
      if (!created) return
      const refreshed = await knowledgeBridge()?.GetKnowledgeGraph()
      if (refreshed) setGraph(refreshed)
      const node = refreshed?.nodes.find((item) => item.path === created.path)
      if (node) void selectNode(node)
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }
  openApiRef.current = selectNode
  openTitleRef.current = openWikiTarget
  useEffect(() => {
    registerOpen?.({
      open: (node) => { void openApiRef.current(node) },
      openTitle: (raw) => { void openTitleRef.current(raw) },
    })
  }, [registerOpen])

  const commitRename = async () => {
    if (!selected || !renameDraft.trim() || renamingBusy) return
    setRenamingBusy(true)
    try {
      const doc = await knowledgeBridge()?.RenameKnowledgeNote?.(selected.path, renameDraft.trim())
      if (!doc) { setMessage('Este Estarus aún no tiene el puente de renombrado: cierra y vuelve a abrir.'); return }
      setRenaming(false)
      const refreshed = await knowledgeBridge()?.GetKnowledgeGraph()
      if (refreshed) setGraph(refreshed)
      const node = refreshed?.nodes.find((item) => item.path === doc.path)
      if (node) void selectNode(node)
      else { setSelected(null); setDocument(null) }
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setRenamingBusy(false)
    }
  }

  // Conexiones por dirección para el panel de detalle.
  const around = useMemo(
    () => (selected ? linkNeighbours(graph.edges, selected.id) : { incoming: [] as string[], outgoing: [] as string[] }),
    [graph, selected],
  )
  const mentions = useMemo(() => (selected ? mentionNodesFor(graph.nodes, selected, graph.edges, graph.mentions, around.incoming, around.outgoing) : []), [graph, selected, around])
  const ghosts = useMemo(() => (document ? ghostTargets(document.content, graph.nodes) : []), [document, graph.nodes])
  const nodeByID = useMemo(() => new Map(graph.nodes.map((node) => [node.id, node])), [graph.nodes])

  const save = async () => {
    if (!document) return
    setSaving(true)
    try {
      await knowledgeBridge()?.SaveKnowledgeNote(document.path, document.content)
      setSaved(true)
      setEditing(false)
      await refresh()
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setSaving(false)
    }
  }

  // Autoguardáo paurno (Obsidian): si el editor lleva un rato ensin tocar
  // nada, la pantalla bázase sola ensin cerrar el editor ni refrescar el
  // grafo, que aquello sería un parpadeu cada vinti segundos.
  const lastEditAt = useRef(0)
  const lastSaveAt = useRef(Date.now())
  const prevContent = useRef('')
  useEffect(() => {
    if (!editing) lastEditAt.current = 0 // sesión nueva ensin cambios
  }, [editing])
  useEffect(() => {
    const content = document?.content ?? ''
    if (content !== prevContent.current) {
      prevContent.current = content
      lastEditAt.current = Date.now()
    }
  }, [document])
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (!document || !editing) return
      const now = Date.now()
      if (shouldAutoSave({
        editing: true,
        saving,
        msSinceChange: lastEditAt.current > 0 ? now - lastEditAt.current : -1,
        msSinceSave: now - lastSaveAt.current,
        idleMs: AUTO_SAVE_IDLE_MS,
      })) {
        const path = document.path
        const content = document.content
        setSaving(true)
        void knowledgeBridge()?.SaveKnowledgeNote(path, content)
          .then(() => { lastSaveAt.current = Date.now(); setSaved(true) })
          .catch((reason) => { setMessage(formatUserError(reason)) })
          .finally(() => { setSaving(false) })
      }
    }, AUTO_SAVE_TICK_MS)
    return () => window.clearInterval(timer)
  }, [editing, saving, document])

  const selectVault = async () => {
    try {
      const result = await knowledgeBridge()?.SelectKnowledgeVault()
      if (result) {
        setGraph(result)
        setSelected(null)
        setDocument(null)
      }
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  const createNote = async () => {
    // Les torgales de Windows, de avantre: si el nome nun vale, nun se
    // muerde la bóveda — dizise nel toast y quédase un.
    const nameProblem = invalidNoteNameReason(newNote.title)
    if (nameProblem) {
      setMessage(nameProblem)
      return
    }
    try {
      const created = await knowledgeBridge()?.CreateKnowledgeNote(newNote)
      if (!created) return
      setNewNoteOpen(false)
      setNewNote({ title: '', folder: 'Notas', kind: 'nota', content: '' })
      const refreshed = await knowledgeBridge()?.GetKnowledgeGraph()
      if (refreshed) setGraph(refreshed)
      const node = refreshed?.nodes.find((item) => item.path === created.path)
      if (node) await selectNode(node)
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  // «Nota del día» al estilo Daily notes de Obsidian: la ponte crea hoy si
  // falta (carpeta «Diario», data ISO) y nun pisa nada ya escrito; aquí
  // refrescamos el grafo y seleicionamos la nota pa que se vea al intre.
  const openDailyNote = async () => {
    try {
      const daily = await knowledgeBridge()?.OpenDailyNote?.()
      if (!daily) return
      const refreshed = await knowledgeBridge()?.GetKnowledgeGraph()
      if (refreshed) setGraph(refreshed)
      const node = refreshed?.nodes.find((item) => item.path === daily.path)
      if (node) await selectNode(node)
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  // Notes orfes (Obsidian): nun tienen ni un enllaz saliente ni entrante.
  const orphanSet = useMemo(() => new Set(orphanIDs(graph.nodes, graph.edges)), [graph.nodes, graph.edges])
  // Resumen de carpetes pa la ral, como na esploradora de archivos.
  const folderList = useMemo(() => folderStats(graph.nodes), [graph.nodes])

  const filteredNodes = useMemo(() => {
    // Los operadores `tag:` / `carpeta:` (y el alias `folder:`) parten de
    // la caxa gracies a searchFilters; lo demás es la busca llibre.
    const ops = parseSearchOperators(search)
    const query = ops.text.trim().toLowerCase()
    let list = graph.nodes
    if (kindFilter) list = list.filter((node) => node.kind === kindFilter)
    if (orphanOnly) list = list.filter((node) => orphanSet.has(node.id))
    if (folderOnly) list = list.filter((node) => node.folder === folderOnly)
    if (ops.tag) list = list.filter((node) => node.tags.some((tag) => tagMatch(tag, ops.tag)))
    if (ops.notTag) list = list.filter((node) => !node.tags.some((tag) => tagMatch(tag, ops.notTag)))
    if (ops.folder) list = list.filter((node) => folderMatch(node.folder, ops.folder))
    if (ops.notFolder) list = list.filter((node) => !folderMatch(node.folder, ops.notFolder))
    if (!query) return sortKnowledgeNodes(list, sortMode)
    return sortKnowledgeNodes(list.filter((node) => matchesAnyName(node, query) || node.kind.includes(query) || node.preview.toLowerCase().includes(query) || node.tags.some((tag) => tag.includes(query))), sortMode)
  }, [graph.nodes, search, kindFilter, orphanOnly, orphanSet, folderOnly, sortMode])

  const tagStats = useMemo(() => tagCounts(graph.nodes), [graph.nodes])
  // Pallabres y calacteres de la nota abierta (barra de estado de Obsidian):
  // ensin frontmatter y ensin comentarios escondidos, como na barra del orixinal.
  const documentMetrics = useMemo(() => noteMetrics(document?.content || ''), [document?.content])
  const taskTotals = useMemo(() => countTasks(document?.content || ''), [document?.content])

  // Grafo recortado a lo filtrado (aristas vivas solo entre nodos visibles).
  const filteredGraph = useMemo(() => {
    if (!kindFilter && !search.trim() && !orphanOnly && !folderOnly) return graph
    const ids = new Set(filteredNodes.map((node) => node.id))
    return { ...graph, nodes: filteredNodes, edges: graph.edges.filter((edge) => ids.has(edge.source) && ids.has(edge.target)) }
  }, [graph, filteredNodes, kindFilter, search, orphanOnly, folderOnly])

  // Camín triple de copiar al portapapeles, de lo más barato a lo más
  // seguro: (1) el textarea escondido con `execCommand('copy')`, que copia
  // ensin activación de usuario — val tasta cola punta sintética
  // de automatización; (2) la API moderna de portapapeles con carrera de
  // reloj: si la promesa se cuelga, gana el tiempo y sigamos; (3) la ponte
  // nativa per Windows, que escribe ensin depender del foco.
  const copyToClipboard = async (text: string): Promise<boolean> => {
    if (!text) return false
    let ok = false
    // Otro truco del ofio: aquí `document` es el estado de la nota, así
    // que el DOM global se llama por `window.document`.
    const dom = window.document
    const está = dom.createElement('textarea')
    está.value = text
    está.setAttribute('readonly', '')
    está.style.cssText = 'position:fixed;top:-100px;left:0;opacity:0'
    dom.body.appendChild(está)
    está.focus()
    está.setSelectionRange(0, text.length)
    try { ok = dom.execCommand('copy') } catch { ok = false }
    dom.body.removeChild(está)
    if (!ok && navigator.clipboard?.writeText) {
      try {
        const winner = await Promise.race([
          navigator.clipboard.writeText(text).then(() => 'done'),
          new Promise<string>((resolve) => window.setTimeout(() => resolve('slow'), 800)),
        ])
        ok = winner === 'done'
      } catch { ok = false }
    }
    if (!ok) {
      try { await knowledgeBridge()?.SetClipboardText?.(text); ok = true } catch { ok = false }
    }
    return ok
  }

  // «Copiar enllaz» al estilo Obsidian: [[Título]] al portapapeles.
  const copyWikiLink = async () => {
    if (!selected) return
    if (await copyToClipboard(wikiLinkFor(selected))) {
      setCopiedLink(true)
      window.setTimeout(() => setCopiedLink(false), 1600)
    }
  }

  // «Copiar ruta» al estilo «Copy file path»: la ruta relativa a la bóveda,
  // con barras normalizaes, pal portapapeles.
  const copyNotePath = async () => {
    if (!selected) return
    if (await copyToClipboard(clipboardPathFor(selected))) {
      setCopiedPath(true)
      window.setTimeout(() => setCopiedPath(false), 1600)
    }
  }

  // «Copy link to heading»: el ¶ de cada título de la previsualización
  // copia `[[Título#Sección]]`. El feedback («Copiado») dánalo la propia
  // vista nel botón, pa que se vea ónde se copió.
  const copyHeadingLink = async (heading: string) => {
    if (!selected) return
    const text = headingLinkFor(selected, heading)
    if (!text) return
    if (await copyToClipboard(text)) {
      setCopiedHeading(heading)
      window.setTimeout(() => setCopiedHeading(''), 1600)
    }
  }

  const [copiedCode, setCopiedCode] = useState('')
  const copyFenceCode = async (text: string, blockKey: string) => {
    if (await copyToClipboard(text)) {
      setCopiedCode(blockKey)
      window.setTimeout(() => setCopiedCode(''), 1600)
    }
  }

  // Borrado en dos toques: el primer clic arma'l botón («¿Seguro?») y el
  // segundo muevi la nota a «.Trash» de la bóveda, como no Obsidian.
  const [pendingDelete, setPendingDelete] = useState('')
  const trashSelected = async () => {
    if (!selected) return
    const title = selected.title
    if (!isDeleteConfirmed(pendingDelete, title)) {
      setPendingDelete(nextPendingDelete('', title))
      window.setTimeout(() => setPendingDelete((prev) => (prev === title ? '' : prev)), 3200)
      return
    }
    setPendingDelete('')
    try {
      await knowledgeBridge()?.DeleteKnowledgeNote?.(selected.path)
      setSelected(null)
      setDocument(null)
      setEditing(false)
      setSaved(false)
      await refresh()
      setMessage('nota movida a la papelera (.Trash)')
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  // «Nota al azar» estilo Obsidian: elige una nota de las que se están
  // viendo (respeta filtros y búsqueda — si tienes la bóveda recortada,
  // el azar juega dentro del recorte también).
  const openRandomNote = async () => {
    const pick = pickRandomIndex(filteredNodes.length, Math.random)
    if (pick < 0) {
      setMessage('No hay notas elegibles ahora')
      return
    }
    await selectNode(filteredNodes[pick])
  }

  // Las conexiones se cuentan ya por dirección en «around» (abajo).

  return (
    <div className={`knowledge-view${mode === 'constellation' ? ' sky-mode' : ''}`}>
      {/* Modo cielo: la Constelación llena TODA la página por detrás del chrome;
          cabecera, barra y subbarra flotan sobre el firmamento sin moverse. */}
      {mode === 'constellation' && (
        <KnowledgeSky
          graph={graph}
          visibleGraph={filteredGraph}
          search={search}
          kindFilter={kindFilter}
          onKindFilter={(kind) => setKindFilter((prev) => (prev === kind ? '' : kind))}
          selectedID={selected?.id || ''}
          onSelect={(node) => void selectNode(node)}
          onFallback={() => onModeChange('list')}
        />
      )}
      <header className="knowledge-header">
        <div className="knowledge-title"><span className="knowledge-logo"><Network size={25} /></span><div><span>Tu memoria</span><h1>Biblioteca</h1><p>El archivo de tus ideas: notas en Markdown guardadas en tu disco, enlazadas entre sí y compatibles con Obsidian. Busca, enlaza y relee todo lo que guardas.</p></div></div>
        <div className="knowledge-actions"><button onClick={selectVault}><FolderOpen size={17} /> Elegir carpeta</button><button onClick={() => void openDailyNote()} title="Abrir (o crear) la nota de hoy, como «Daily notes» en Obsidian"><CalendarDays size={17} /> Nota del día</button><button onClick={() => void openRandomNote()} title="Abrir una nota al azar, como el complemento «Random note» de Obsidian"><Shuffle size={17} /> Nota al azar</button></div>
      </header>

      <div className="knowledge-toolbar">
        <label><Search size={17} /><input value={search} onChange={(event) => setSearch(event.target.value)} title="Busca libre y también entiende operadores: tag:valor, carpeta:valor (o folder:), con - delante para excluir" placeholder="Buscar notas, etiquetas o contenido…" />{search && <button onClick={() => setSearch('')} aria-label="Limpiar búsqueda"><X size={15} /></button>}</label><span className="knowledge-ops">{([['tag:', 'Filtrar por etiqueta'], ['carpeta:', 'Filtrar por carpeta'], ['-', 'Excluir el término siguiente']]).map(([op, tip]) => <button key={op} type="button" className="note-tag-pill" title={tip} onClick={() => setSearch(op)}>{op}</button>)}</span>
        <div className="knowledge-modes" role="group" aria-label="Vista de la biblioteca"><button className={mode === 'list' ? 'active' : ''} onClick={() => onModeChange('list')}><List size={16} /> Lista</button><button className={mode === 'map' ? 'active' : ''} onClick={() => onModeChange('map')}><MapIcon size={16} /> Mapa</button><button className={mode === 'constellation' ? 'active' : ''} onClick={() => onModeChange('constellation')} title="El mapa estelar de la biblioteca"><Orbit size={16} /> Constelación</button></div>
        <button className="new-knowledge-note" onClick={() => setNewNoteOpen(true)}><Plus size={17} /> Nueva nota</button>
        <button className="refresh-knowledge" onClick={refresh} title="Volver a escanear la carpeta"><RefreshCw size={16} /></button>
      </div>
      <div className="knowledge-subbar">
        <div className="knowledge-stats"><span><Star size={14} /> {graph.nodes.length} notas</span>{vaultStats && <span title={`${graph.edges.length} conexiones · ${vaultStats.chars} caracteres`}><Type size={14} /> {vaultStats.words} palabras{vaultStats.words > 0 ? ` · ~${Math.max(1, Math.ceil(vaultStats.words / 200))} min` : ''}</span>}</div>
        <button className="knowledge-to-switcher" onClick={onOpenSwitcher} title="Ir a una nota (Ctrl+O)"><CornerDownLeft size={16} /> Ir a nota</button>
        <button className="knowledge-sort-toggle" onClick={() => setSortMode((prev) => (prev === 'title' ? 'modified' : 'title'))} title="Cambiar el orden de la lista: título alfabético o última modificación">{`Orden: ${sortMode === 'title' ? 'título' : 'fecha'}`}</button>
      </div>

      <div className={`knowledge-workspace${mode === 'constellation' ? ' immersive' : ''}`}>
        <aside className="knowledge-folders">
          <div className="vault-card"><span><Orbit size={21} /></span><div><strong>{graph.vault_path ? (graph.vault_path.split(/[\\/]/).pop() || 'Biblioteca') : 'Biblioteca de Estarus'}</strong><small title={graph.vault_path}>{graph.vault_path || 'Preparando biblioteca…'}</small></div></div>
          <span className="knowledge-side-label">Tipos de nota</span>
          {[...new Set(graph.nodes.map((node) => node.kind))].map((kind) => {
            const count = graph.nodes.filter((node) => node.kind === kind).length
            const active = kindFilter === kind
            return (
              <button
                key={kind}
                className={active ? 'active' : ''}
                title={active ? 'Quitar el filtro' : 'Ver solo las notas de tipo ' + kind}
                onClick={() => setKindFilter(active ? '' : kind)}
              >
                <i style={{ background: colorForKind(kind), boxShadow: `0 0 10px ${colorForKind(kind)}` }} /><span>{kind}</span><b>{count}</b>
              </button>
            )
          })}
          <span className="knowledge-side-label">Carpetas de la bóveda</span>
          {folderList.slice(0, 8).map((stat) => {
            const active = folderOnly === stat.folder
            return (
              <button
                key={stat.folder}
                className={active ? 'active' : ''}
                title={active ? `Quitar el filtro de la carpeta ${stat.folder}` : `Ver solo las notas de la carpeta ${stat.folder} (${stat.count})`}
                onClick={() => setFolderOnly((prev) => (prev === stat.folder ? '' : stat.folder))}
              >
                <i style={{ background: 'var(--muted)', boxShadow: '0 0 10px rgba(255,255,255,0.12)' }} /><span>{stat.folder}</span><b>{stat.count}</b>
              </button>
            )
          })}
          <span className="knowledge-side-label">Conexiones</span>
          <button
            className={orphanOnly ? 'active' : ''}
            title={orphanOnly ? 'Quitar el filtro de notas sin enlaces' : 'Ver solo las notas que ninguna otra menciona (huérfanas)'}
            onClick={() => setOrphanOnly((prev) => !prev)}
          >
            <i style={{ background: 'var(--muted)', boxShadow: '0 0 10px rgba(255,255,255,0.12)' }} /><span>Sin enlaces</span><b>{orphanSet.size}</b>
          </button>
          {tagStats.length > 0 && (
            <>
              <span className="knowledge-side-label">Etiquetas de la bóveda</span>
              <div className="kb-tag-panel">{tagStats.slice(0, 14).map(({ tag, count }) => <button key={tag} className={search.trim().toLowerCase() === tag ? 'active' : ''} title={`${count} notas con #${tag}`} onClick={() => setSearch(nextTagSearch(search, tag))}><i className="kb-tag-hash">#</i><span>{tag}</span><b>{count}</b></button>)}</div>
            </>
          )}
          <details className="obsidian-compatible">
            <summary><CircleDot size={16} /><span>Compatible con Obsidian</span></summary>
            <p>Markdown local, enlaces <code>[[nota]]</code> y propiedades YAML. Los archivos son tuyos: los puedes abrir, mover o editar con cualquier editor.</p>
          </details>
        </aside>

        <section className="knowledge-space">
          {mode === 'constellation' ? (
            /* El cielo vive a nivel de página (detrás del chrome); el centro
               queda libre para que el firmamento sea interactivo de lado a lado. */
            graph.nodes.length === 0 ? (
              <div className="knowledge-empty">
                <BookOpen size={34} />
                <strong>Tu biblioteca está vacía</strong>
                <p>Aquí viven tus notas: documentos en Markdown guardados en tu disco, que puedes enlazar entre sí con <code>[[doble corchete]]</code> y abrir desde Obsidian o cualquier editor. Crea la primera y aparecerá en la lista y en el mapa.</p>
                <button onClick={() => setNewNoteOpen(true)}><Plus size={16} /> Crear la primera nota</button>
              </div>
            ) : null
          ) : loading ? <div className="knowledge-loading"><LoaderCircle className="spin" size={27} /> Cargando tu biblioteca…</div> : graph.nodes.length === 0 ? (
            <div className="knowledge-empty">
              <BookOpen size={34} />
              <strong>Tu biblioteca está vacía</strong>
              <p>Aquí viven tus notas: documentos en Markdown guardados en tu disco, que puedes enlazar entre sí con <code>[[doble corchete]]</code> y abrir desde Obsidian o cualquier editor. Crea la primera y aparecerá en la lista y en el mapa.</p>
              <button onClick={() => setNewNoteOpen(true)}><Plus size={16} /> Crear la primera nota</button>
            </div>
          ) : mode === 'map' ? (
            <KnowledgeWeb graph={filteredGraph} selectedID={selected?.id || ''} onSelect={selectNode} search={search} />
          ) : (
            <div className="knowledge-file-list">
              <header><span>Archivo</span><span>Tipo</span><span>Enlaces</span><span>Modificado</span></header>
              {filteredNodes.map((node) => {
                const links = graph.edges.filter((edge) => edge.source === node.id || edge.target === node.id).length
                return <button key={node.id} onClick={() => selectNode(node)} className={selected?.id === node.id ? 'active' : ''}><span><i style={{ background: colorForKind(node.kind) }} /><span><strong>{node.title}</strong><small>{node.path}</small></span></span><span>{node.kind}</span><span>{links === 0 ? <i style={{ display: 'inline-block', width: '6px', height: '6px', borderRadius: '50%', background: '#98a2b5', margin: '0 5px' }} /> : links}</span><span>{new Date(node.modified).toLocaleDateString('es-ES')}</span></button>
              })}
            </div>
          )}
        </section>

        <aside className={`knowledge-detail ${selected ? 'open' : ''}`}>
          {!selected || !document ? (
            <div className="knowledge-detail-empty"><Sparkles size={28} /><strong>Elige una nota</strong><p>Verás su contenido completo, sus etiquetas y sus conexiones.</p></div>
          ) : (
            <>
              <header><div className="kb-note-head"><span style={{ color: colorForKind(selected.kind) }}>{selected.kind}</span>{renaming ? <div className="kb-rename-row"><input value={renameDraft} autoFocus aria-label="Nombre nuevo de la nota" onChange={(event) => setRenameDraft(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') void commitRename(); else if (event.key === 'Escape') setRenaming(false) }} /><button className="save-note" disabled={renamingBusy} aria-label="Confirmar renombrado" onClick={() => void commitRename()}><Check size={14} /></button><button aria-label="Cancelar renombrado" onClick={() => setRenaming(false)}><X size={14} /></button></div> : <h2>{selected.title}<button className="kb-rename" title="Renombrar: reescribe los enlaces que apuntan a esta nota" aria-label="Renombrar nota" onClick={() => { setRenaming(true); setRenameDraft(selected.title) }}><Pencil size={13} /></button></h2>}<small>{selected.path}</small></div><button onClick={() => { setSelected(null); setDocument(null) }}><X size={18} /></button></header>
              <div className="note-metrics"><span><Link2 size={14} /> {around.incoming.length} entrantes · {around.outgoing.length} salientes</span><span><FileText size={14} /> Markdown</span><span title={`${documentMetrics.chars} caracteres`}><Type size={14} /> {documentMetrics.words > 0 ? `${documentMetrics.words} palabras · ~${documentMetrics.minutes} min de lectura` : `${documentMetrics.words} palabras`}</span>{taskTotals.total > 0 && <span><Check size={14} /> {taskTotals.done}/{taskTotals.total} tareas</span>}</div>
              <NotePath nodes={graph.nodes} edges={graph.edges} toId={selected.id} onOpenTitle={(raw) => void openWikiTarget(raw)} />
              {editing ? <WikiTextArea className="knowledge-editor" ariaLabel="Contenido de la nota" titles={graph.nodes.map((node) => (node.aliases?.length ? { title: node.title, aliases: node.aliases } : node.title))} tags={Array.from(new Set(graph.nodes.flatMap((node) => node.tags)))} value={document.content} onChange={(next) => setDocument({ ...document, content: next })} onCtrlS={save} insertText={() => new Date().toISOString().slice(0, 10)} /> : <div className="knowledge-preview" ref={previewRef}>{outline.length > 0 && <div className="rn-outline"><span className="rn-outline-label">Índice de secciones</span>{outline.map((entry) => <button key={entry.slug} type="button" className={activeSlug === entry.slug ? 'rn-outline-chip active' : 'rn-outline-chip'} title={entry.text} style={{ paddingLeft: `${8 + (entry.level - 1) * 10}px`, paddingRight: `${8 + (entry.level - 1) * 10}px` }} onClick={() => jumpToHeading(entry.slug)}>{activeSlug === entry.slug ? '› ' : ''}{entry.text}</button>)}</div>}<RichNote content={document.content} nodes={graph.nodes} onOpenTitle={(raw) => void openWikiTarget(raw)} onOpenTag={(tag) => setSearch(tag)} onHeadingCopy={(heading) => void copyHeadingLink(heading)} copiedHeading={copiedHeading} onCopyCode={(text, blockKey) => void copyFenceCode(text, blockKey)} copiedCode={copiedCode} showProperties />{selected.tags.length > 0 && <div className="note-tags">{selected.tags.map((tag) => <button key={tag} type="button" className={search.trim().toLowerCase() === tag ? 'note-tag-pill active' : 'note-tag-pill'} title="Pon o quita el filtre de esta etiqueta" onClick={() => setSearch(nextTagSearch(search, tag))}>#{tag}</button>)}</div>}</div>}
              <div className="knowledge-detail-actions">
                {editing ? <button className="save-note" onClick={save} disabled={saving}>{saving ? <LoaderCircle className="spin" size={16} /> : <Save size={16} />} Guardar cambios</button> : <button onClick={() => setEditing(true)}><BookOpen size={16} /> Editar nota</button>}
                {!editing && selected && <button type="button" className="knowledge-trash-btn" aria-label={pendingDelete === selected.title ? 'Confirmar borrado' : 'Papelera'} title={pendingDelete === selected.title ? 'Paso 2 de 2: clic otra vez para mover la nota a .Trash' : 'Paso 1 de 2: mover esta nota a la papelera de la bóveda (.Trash)'} onClick={() => void trashSelected()}>{pendingDelete === selected.title ? '¿Seguro? 2' : <><Trash2 size={16} /> Papelera 1</>}</button>}
                <button onClick={() => knowledgeBridge()?.OpenKnowledgeInObsidian(selected.path)}><ExternalLink size={16} /> Abrir en Obsidian</button>
                <button onClick={() => void copyWikiLink()} title="Copiar [[Título]] al portapapeles, como en Obsidian"><ClipboardCopy size={16} /> {copiedLink ? 'Copiado' : 'Copiar enlace'}</button>
                <button onClick={() => void copyNotePath()} title="Copiar la ruta relativa a la bóveda al portapapeles, como «Copy file path» en Obsidian"><FileText size={16} /> {copiedPath ? 'Copiada' : 'Copiar ruta'}</button>
              </div>
              {saved && <span className="note-saved"><Check size={14} /> Guardado y reconectado</span>}
              <span className="knowledge-side-label related-label">Ubicación</span>
              <div className="note-location"><Folder size={16} /><span><strong>{selected.folder === '.' ? 'Raíz del vault' : selected.folder}</strong><small>Archivo local y portable</small></span><ChevronRight size={15} /></div>
              {around.incoming.length > 0 && (
                <><span className="knowledge-side-label related-label">Enlaces entrantes ({around.incoming.length})</span>
                <div className="kb-note-links">{around.incoming.map((id) => { const node = nodeByID.get(id); return node ? <button key={id} onClick={() => void selectNode(node)}><i style={{ background: colorForKind(node.kind) }} /><span>{node.title}</span></button> : null })}</div></>
              )}
              {around.outgoing.length > 0 && (
                <><span className="knowledge-side-label related-label">Enlaces salientes ({around.outgoing.length})</span>
                <div className="kb-note-links">{around.outgoing.map((id) => { const node = nodeByID.get(id); return node ? <button key={id} onClick={() => void selectNode(node)}><i style={{ background: colorForKind(node.kind) }} /><span>{node.title}</span></button> : null })}</div></>
              )}
              {mentions.length > 0 && (
                <><span className="knowledge-side-label related-label">Menciones sin enlazar ({mentions.length})</span>
                <div className="kb-note-links">{mentions.slice(0, 8).map((node) => (
                  <div key={node.id} className="kb-mention-row">
                    <button title={node.preview} onClick={() => void selectNode(node)}><i style={{ background: colorForKind(node.kind) }} /><span>{node.title}</span></button>
                    <button className="kb-mention-link" disabled={linking === node.id} title={`Convertir la mención suelta de «${node.title}» en un [[${selected?.title ?? ''}]] de verdad`} aria-label={`Enlazar la mención en ${node.title}`} onClick={() => void linkMention(node)}>{linking === node.id ? <LoaderCircle className="spin" size={12} /> : <Link2 size={12} />}{linking === node.id ? '…' : 'Enlazar'}</button>
                  </div>
                ))}</div></>
              )}
              {ghosts.length > 0 && (
                <><span className="knowledge-side-label related-label">Enlaces sin resolver ({ghosts.length})</span>
                <div className="kb-note-links">{ghosts.slice(0, 8).map((target) => <button key={target} className="ghost-target" title="Clic para crear esta nota" onClick={() => void openWikiTarget(target)}><i className="kb-ghost-dot" /><span>{titleFromGhost(target)}</span></button>)}</div></>
              )}
            </>
          )}
        </aside>
      </div>

      {newNoteOpen && (
        <div className="native-modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && setNewNoteOpen(false)}>
          <div className="new-note-dialog">
            <header><div><span>Nueva nota</span><h2>Crear una nota</h2></div><button onClick={() => setNewNoteOpen(false)}><X size={18} /></button></header>
            <label><span>Nombre</span><input autoFocus value={newNote.title} onChange={(event) => setNewNote({ ...newNote, title: event.target.value })} placeholder="Ej. Cliente Antonio" /></label>
            <div className="new-note-grid"><label><span>Carpeta</span><input value={newNote.folder} onChange={(event) => setNewNote({ ...newNote, folder: event.target.value })} /></label><label><span>Tipo</span><select value={newNote.kind} onChange={(event) => setNewNote({ ...newNote, kind: event.target.value })}><option value="nota">Nota</option><option value="proyecto">Proyecto</option><option value="persona">Persona</option><option value="lead">Lead</option><option value="video">Vídeo</option></select></label></div>
            <label><span>Contenido inicial</span><textarea rows={5} value={newNote.content} onChange={(event) => setNewNote({ ...newNote, content: event.target.value })} placeholder="Puedes enlazar otras notas escribiendo [[Nombre de la nota]]." /></label>
            <div className="new-note-footer"><small>Se guardará como Markdown compatible con Obsidian.</small><button onClick={createNote}><Plus size={16} /> Crear nota</button></div>
          </div>
        </div>
      )}
      {message && <div className="knowledge-toast">{message}<button onClick={() => setMessage('')}><X size={14} /></button></div>}
    </div>
  )
}

/**
 * Biblioteca: la puerta de entrada elige entre la vista clásica (la de siempre:
 * barra, columnas y tabla — por defecto, porque es la que dice para qué sirve
 * esta pantalla) y la Constelación, el mapa estelar a pantalla completa.
 * La preferencia se recuerda entre sesiones.
 */
export default function LibraryView() {
  // La página es UNA: cabecera, barra de vistas y subbarra nunca se mueven —
  // solo cambia el centro (lista / mapa 2D / constelación 3D).
  const [mode, setMode] = useState<LibraryViewMode>(() => readLibraryView())
  const [switcherOpen, setSwitcherOpen] = useState(false)
  const [switcherNodes, setSwitcherNodes] = useState<KnowledgeNode[]>([])
  const apiRef = useRef<LibraryOpenApi | null>(null)
  const registerOpen = useCallback((api: LibraryOpenApi) => { apiRef.current = api }, [])

  // El switcher se alimenta del grafo completo, no sólo de la vista activa:
  // Ctrl+O ha de poder saltar a cualquier rincón de la bóveda.
  const openSwitcher = useCallback(() => {
    setSwitcherOpen(true)
    void (async () => {
      try {
        const result = await knowledgeBridge()?.GetKnowledgeGraph()
        if (result) setSwitcherNodes(result.nodes)
      } catch {
        // Sin grafo el switcher sigue sirviendo: «Crear …» continúa arriba.
      }
    })()
  }, [])

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && event.key.toLowerCase() === 'o') {
        event.preventDefault()
        openSwitcher()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [openSwitcher])

  const changeMode = (next: LibraryViewMode) => {
    saveLibraryView(next)
    setMode(next)
  }
  return (
    <>
      <ClassicLibraryView mode={mode} onModeChange={changeMode} registerOpen={registerOpen} onOpenSwitcher={openSwitcher} />
      <QuickSwitcher
        open={switcherOpen}
        nodes={switcherNodes}
        onClose={() => setSwitcherOpen(false)}
        onPick={(node) => { setSwitcherOpen(false); apiRef.current?.open(node as KnowledgeNode) }}
        onCreate={(title) => { setSwitcherOpen(false); apiRef.current?.openTitle(title) }}
      />
    </>
  )
}
