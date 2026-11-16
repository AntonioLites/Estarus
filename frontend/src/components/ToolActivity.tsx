import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { Brain, ChevronRight, FilePenLine, FilePlus, FileText, Folder, Globe, Image as ImageIcon, Terminal } from 'lucide-react'
import { parseDiffPreview } from './MessageBody'
import { useExpandAnchor } from '../core/threadAnchor'
import {
  ensureScopedSelectAll,
  isSelectAllChord,
  rememberScopedSelectHost,
  selectElementContents,
} from '../core/scopedSelect'

export {
  isSelectAllChord,
  resolveScopedSelectHost,
  selectElementContents,
} from '../core/scopedSelect'

export type ActivityMessage = {
  id: string
  role: 'tool'
  content: string
  details?: string
  preview?: string
  tool_name?: string
  tool_title?: string
	running?: boolean
	repeat?: number
	draft?: boolean
	ok?: boolean
	error?: string
	images?: string[]
	created_at?: string
}

type ToolKind = 'edit' | 'write' | 'read' | 'search' | 'list' | 'shell' | 'web' | 'open' | 'screen' | 'thought' | 'generic'

export function formatActivityElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  const m = Math.floor(total / 60)
  const s = total % 60
  return `${m}:${String(s).padStart(2, '0')}`
}

function activityStamp(raw?: string): number | null {
  const t = Date.parse(String(raw || ''))
  return Number.isFinite(t) ? t : null
}

function activityGroupStartMs(messages: ActivityMessage[], fallback: number): number {
  for (const item of messages) {
    const t = activityStamp(item.created_at)
    if (t != null) return t
  }
  return fallback
}

function activityGroupEndMs(messages: ActivityMessage[], fallback: number): number {
  for (let i = messages.length - 1; i >= 0; i--) {
    const t = activityStamp(messages[i]?.created_at)
    if (t != null) return t
  }
  return fallback
}

export function activityElapsedMs(opts: {
  messages: ActivityMessage[]
  live: boolean
  now: number
  born?: number
  startedAt?: string
  wallStart?: number
  wallEnd?: number
  frozenEnd?: number | null
}): number {
  const fallback = opts.born ?? opts.now
  const start = (opts.wallStart && opts.wallStart > 0 ? opts.wallStart : 0)
    || activityStamp(opts.startedAt)
    || activityGroupStartMs(opts.messages, fallback)
  const end = opts.live
    ? opts.now
    : ((opts.wallEnd && opts.wallEnd > 0)
      ? opts.wallEnd
      : (opts.frozenEnd ?? activityGroupEndMs(opts.messages, start)))
  return Math.max(0, end - start)
}

function useActivityElapsed(
  messages: ActivityMessage[],
  live: boolean,
  startedAt?: string,
  wallStart = 0,
  wallEnd = 0,
): string {
  const born = useRef(Date.now())
  const wasLive = useRef(false)
  const frozenEnd = useRef<number | null>(null)
  const [, setTick] = useState(0)

  useEffect(() => {
    if (live) {
      wasLive.current = true
      frozenEnd.current = null
      const id = window.setInterval(() => setTick((n) => n + 1), 250)
      return () => window.clearInterval(id)
    }
    if (wasLive.current && frozenEnd.current == null) {
      frozenEnd.current = Date.now()
    }
    return undefined
  }, [live])

  return formatActivityElapsed(activityElapsedMs({
    messages,
    live,
    now: Date.now(),
    born: born.current,
    startedAt,
    wallStart,
    wallEnd,
    frozenEnd: frozenEnd.current,
  }))
}

export function toolKind(name: string, title: string, content = ''): ToolKind {
  const key = `${name} ${title} ${content.slice(0, 160)}`.toLowerCase()
  if (/thought|pensó|penso/.test(key)) return 'thought'
  if (/^(?:computer_)?(?:screenshot|capture_app|capture_window)$/i.test(String(name || '').trim()) || /captura de pantalla/i.test(String(title || ''))) return 'screen'
  if (/open_path|abrir|abierto correctamente/.test(key)) return 'open'
  if (/edit_file|apply_patch|editar|parche/.test(key)) return 'edit'
  if (/write_file|escribir|esqueleto|creating|created/.test(key)) return 'write'
  if (/grep|find|buscar en archivos|buscar archivos/.test(key)) return 'search'
  if (/read_file|leer/.test(key)) return 'read'
  if (/delete_path|papelera|borrar|fs_delete/.test(key)) return 'list'
  if (/list_dir|listar|create_folder|carpeta/.test(key)) return 'list'
  if (/powershell|run_cmd|cmd|shell/.test(key)) return 'shell'
  if (/web_search|web_fetch|búsqueda|url/.test(key)) return 'web'
  return 'generic'
}

function extractFullPath(body: string): string {
  const abierto = body.match(/Abierto correctamente:\s*(.+)/i)
  if (abierto?.[1]) return abierto[1].trim()
  const ruta = body.match(/Ruta(?: original)?:\s*(.+)/i)
  if (ruta?.[1]) return ruta[1].trim().replace(/[.\s]+$/, '')
  const win = body.match(/[A-Za-z]:\\[^\s\n]+/)
  if (win) return win[0]
  return ''
}

function extractPath(body: string): string {
  const full = extractFullPath(body)
  if (!full) return ''
  const parts = full.split(/[/\\]/)
  return parts[parts.length - 1] || full
}

function fileKey(message: ActivityMessage): string {
  const blob = [message.content, message.details].filter(Boolean).join('\n\n')
  return extractFullPath(blob).replace(/\//g, '\\').toLowerCase()
}

function toolVerb(kind: ToolKind, running: boolean, failed: boolean, draft = false): string {
  if (draft) return running ? 'Borrador' : 'Borrador'
  if (failed) {
    switch (kind) {
      case 'edit': return 'Editar'
      case 'write': return 'Crear'
      case 'read': return 'Leer'
      case 'search': return 'Buscar'
      case 'list': return 'Listar'
      case 'open': return 'Abrir'
      case 'screen': return 'Capturar'
      case 'shell': return 'Ejecutar'
      case 'web': return 'Consultar'
      case 'thought': return 'Pensar'
      default: return 'Herramienta'
    }
  }
  if (running) {
    switch (kind) {
      case 'edit': return 'Editando'
      case 'write': return 'Creando'
      case 'read': return 'Leyendo'
      case 'search': return 'Buscando'
      case 'list': return 'Listando'
      case 'open': return 'Abriendo'
      case 'screen': return 'Capturando'
      case 'shell': return 'Ejecutando'
      case 'web': return 'Consultando'
      case 'thought': return 'Pensando'
      default: return 'Trabajando'
    }
  }
  switch (kind) {
    case 'edit': return 'Editado'
    case 'write': return 'Creado'
    case 'read': return 'Leído'
    case 'search': return 'Buscado'
    case 'list': return 'Listado'
    case 'open': return 'Abierto'
    case 'screen': return 'Capturado'
    case 'shell': return 'Ejecutado'
    case 'web': return 'Consultado'
    case 'thought': return 'Pensó'
    default: return 'Hecho'
  }
}

// Cuando una herramienta genérica llega sin título humano (viene el nombre
// interno crudo), no mostramos «write_file» o «run_powershell» al usuario:
// traducimos los nombres conocidos y, si no, quitamos los guionbajos.
const HUMAN_TOOL_NAMES: Record<string, string> = {
  write_file: 'Archivo',
  edit_file: 'Edición de archivo',
  apply_patch: 'Parche en archivo',
  read_file: 'Lectura de archivo',
  list_dir: 'Contenido de carpeta',
  grep: 'Búsqueda en archivos',
  glob: 'Búsqueda de archivos',
  run_powershell: 'Comando',
  run_cmd: 'Comando',
  web_search: 'Búsqueda web',
  fetch_url: 'Página web',
  subagent: 'Subagente',
  task_start: 'Tarea en segundo plano',
  task_output: 'Resultado de tarea',
  task_stop: 'Tarea detenida',
  todo_write: 'Lista de tareas',
  todo_read: 'Lista de tareas',
  ask_user: 'Pregunta',
  screenshot: 'Captura de pantalla',
  capture_app: 'Captura de ventana',
}

export function humanToolName(name: string): string {
  const key = String(name || '').trim().toLowerCase()
  return HUMAN_TOOL_NAMES[key] || key.replace(/_/g, ' ')
}

function ToolIcon({ kind }: { kind: ToolKind }) {
  const props = { size: 14, strokeWidth: 1.75 }
  switch (kind) {
    case 'edit': return <FilePenLine {...props} />
    case 'write': return <FilePlus {...props} />
    case 'read': return <FileText {...props} />
    case 'search': return <FileText {...props} />
    case 'list': return <Folder {...props} />
    case 'open': return <Folder {...props} />
    case 'screen': return <ImageIcon {...props} />
    case 'web': return <Globe {...props} />
    case 'thought': return <Brain {...props} />
    default: return <Terminal {...props} />
  }
}

function diffSource(body: string) {
  const idx = body.search(/^@@/m)
  if (idx >= 0) return body.slice(idx)
  const plus = body.match(/^\+/gm)?.length || 0
  const minus = body.match(/^-/gm)?.length || 0
  if (/^(?:diff --git)/m.test(body) || (plus >= 1 && minus >= 1)) return body
  return ''
}

function splitThoughtBlocks(body: string): Array<{ label: string; body: string }> {
  const text = String(body || '').trim()
  if (!text) return []
  const parts = text.split(/(?=── pensamiento \d+ ──)/)
  const out: Array<{ label: string; body: string }> = []
  for (const part of parts) {
    const trimmed = part.trim()
    if (!trimmed) continue
    const match = trimmed.match(/^── pensamiento (\d+) ──\s*/)
    if (match) {
      out.push({
        label: `Pensamiento ${match[1]}`,
        body: trimmed.slice(match[0].length).trim(),
      })
    } else {
      out.push({ label: '', body: trimmed })
    }
  }
  return out.length ? out : [{ label: '', body: text }]
}

function compactToolBody(body: string, kind: ToolKind = 'generic') {
  const trimmed = body
    .replace(/<!--\s*(?:ESTARUS_)?CONTINUE\s*-->/gi, '')
    .replace(/\/\*\s*(?:ESTARUS_)?CONTINUE\s*\*\//gi, '')
    .replace(/^[^\n]*se cortó por el límite de tokens[^\n]*\n?/gim, '')
    .replace(/\[TRUNCATED_BY_MAX_TOKENS\]/g, '')
    .trim()
  if (/^\s*(Error|ERROR):/i.test(trimmed)) {
    const one = trimmed.replace(/\s+/g, ' ')
    return one.length > 220 ? `${one.slice(0, 220)}…` : one
  }
  if (kind === 'thought') return trimmed
  const limit = kind === 'search' ? 4000 : 1200
  return trimmed.length > limit ? `${trimmed.slice(0, limit)}…` : trimmed
}

export function liveThoughtWindow(text: string, _running = false, _limit = 2800): string {
  return (text || '').trimEnd()
}

export function visibleDiffLines<T>(lines: T[], max = 220): T[] {
  if (lines.length <= max) return lines
  return lines.slice(-max)
}

function isTruncationRetry(content: string): boolean {
  return /was not executed|output token limit|re-issue the tool call|límite de salida|límite de tokens|no se ejecutó|se cortó por el límite|no te detengas|faltan old_string|llamada está incompleta|could not find|oldtext must match|no se encontró old_string|TRUNCATED_BY_MAX_TOKENS|venía cortado/i.test(content)
}

// Estados finos al estilo ZCode (pending/running/completed/failed/denied/
// stopped): «denegada» cuando un hook o la aprobación la rechazó, «detenida»
// cuando el usuario cortó el turno.
function toolDenied(content: string): boolean {
  return /denegado|denegada|rechazado|permission denied|not approved/i.test(content)
}

function toolStopped(content: string): boolean {
  return /cancelado por el usuario|cancelada por el usuario|turno cancelado|stopped by user/i.test(content)
}

function isJunkHunk(hunk: string): boolean {
  return /TRUNCATED_BY_MAX_TOKENS/i.test(hunk)
}

function isPartialCommit(content: string): boolean {
  return /Partial (write|edit|patch) committed|escritura parcial|edición parcial|parche parcial/i.test(content)
}

export function ToolActivityRow({
  message,
  onOpenPath,
  onRejectPath,
}: {
  message: ActivityMessage
  onOpenPath?: (path: string) => void
  onRejectPath?: (path: string) => void
}) {
  const blob = [message.content, message.details].filter(Boolean).join('\n\n')
  const truncRetry = isTruncationRetry(blob)
  const partial = isPartialCommit(blob)
  const denied = !partial && toolDenied(blob)
  const stopped = !partial && !denied && toolStopped(blob)
  const failed =
    !partial &&
    !truncRetry &&
    !denied &&
    !stopped &&
    /^\s*(Error|ERROR):/i.test(message.content)
  const kind = toolKind(message.tool_name || '', message.tool_title || '', message.content)
  const running = Boolean(message.running)
  const draft = Boolean(message.draft) || /borrador/i.test(message.tool_title || '')
  const verb = draft ? 'Borrador' : (partial ? (kind === 'edit' ? 'Editado' : 'Creado') : toolVerb(kind, running, failed, draft))
  const detail = kind === 'thought'
    ? ''
    : (message.preview || extractPath(blob) || (kind === 'generic' ? (message.tool_title || humanToolName(message.tool_name || '')) : ''))
  const source = kind === 'thought' ? '' : diffSource(blob)
  const diff = source ? parseDiffPreview(source) : null
  const { open, toggle, ref: summaryRef } = useExpandAnchor<HTMLButtonElement>()
  const body = source || blob.trim()
  const repeat = message.repeat && message.repeat > 1 ? message.repeat : 0
  const bodyRef = useRef<HTMLDivElement>(null)
  const shownBody = kind === 'thought' ? liveThoughtWindow(body, running) : compactToolBody(body, kind)
  const stickBodyRef = useRef(true)

  useEffect(() => {
    stickBodyRef.current = true
  }, [message.id])

  useEffect(() => {
    if (!open || !running) return
    const node = bodyRef.current
    if (!node || !stickBodyRef.current) return
    node.scrollTop = node.scrollHeight
  }, [open, running, shownBody])

  const fullPath = extractFullPath(blob)
  const canOpen = Boolean(fullPath) && !running && !failed && (kind === 'edit' || kind === 'write' || kind === 'open')
  const canUndo = Boolean(fullPath) && !running && !failed && kind === 'edit'

  const focusBody = () => {
    const node = bodyRef.current
    if (!node) return
    rememberScopedSelectHost(node)
    if (document.activeElement !== node) node.focus({ preventScroll: true })
  }

  const onBodyKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (!isSelectAllChord(event) || event.altKey) return
    event.preventDefault()
    event.stopPropagation()
    selectElementContents(bodyRef.current)
  }

  return (
    <div className={`activity-row ${failed ? 'failed' : ''} ${partial || truncRetry ? 'soft' : ''} ${running ? 'running' : ''} ${kind === 'thought' ? 'thought' : ''} ${open ? 'open' : ''}`}>
      <div className="activity-line">
        <button type="button" className="activity-summary" ref={summaryRef} onClick={toggle}>
          <ChevronRight size={13} className="activity-chev" />
          <span className="activity-glyph"><ToolIcon kind={kind} /></span>
          <span className="activity-verb">{verb}{repeat ? ` ×${repeat}` : ''}</span>
          {detail ? <span className="activity-detail">{detail}</span> : null}
          {partial ? <span className="activity-soft">parcial</span> : null}
          {truncRetry && !partial ? <span className="activity-soft">reintento</span> : null}
          {failed ? <span className="activity-failed">falló</span> : null}
          {denied ? <span className="activity-failed">denegada</span> : null}
          {stopped ? <span className="activity-soft">detenida</span> : null}
          {diff && (diff.additions > 0 || diff.deletions > 0) ? (
            <span className="activity-counts">
              {diff.additions > 0 ? <span className="add">+{diff.additions}</span> : null}
              {diff.deletions > 0 ? <span className="del">−{diff.deletions}</span> : null}
            </span>
          ) : null}
        </button>
        {(canOpen && onOpenPath) || (canUndo && onRejectPath) ? (
          <span className="activity-actions">
            {canOpen && onOpenPath ? (
              <button type="button" className="activity-action" onClick={() => onOpenPath(fullPath)} data-tip="Abrir archivo">
                Abrir
              </button>
            ) : null}
            {canUndo && onRejectPath ? (
              <button type="button" className="activity-action danger" onClick={() => onRejectPath(fullPath)} data-tip="Volver a la versión anterior">
                Deshacer edición
              </button>
            ) : null}
          </span>
        ) : null}
      </div>
      {open && body.trim() ? (
        <div
          className="activity-body"
          ref={bodyRef}
          tabIndex={-1}
          onMouseDown={focusBody}
          onFocus={focusBody}
          onKeyDown={onBodyKeyDown}
          onScroll={(event) => {
            const node = event.currentTarget
            const distance = node.scrollHeight - node.scrollTop - node.clientHeight
            stickBodyRef.current = distance < 48
          }}
          onWheel={(event) => {
            const node = event.currentTarget
            const { deltaY } = event
            if (deltaY < 0) stickBodyRef.current = false
            const canUp = node.scrollTop > 0
            const canDown = node.scrollTop + node.clientHeight < node.scrollHeight - 1
            if ((deltaY < 0 && canUp) || (deltaY > 0 && canDown)) {
              event.stopPropagation()
            }
          }}
        >
          {diff ? (
            <div className="activity-diff">
            {visibleDiffLines(diff.lines, repeat ? 120 : 80).map((line, index) => (
                <div key={`${index}-${line.kind}`} className={`activity-diff-row ${line.kind}`}>
                  <span className="activity-diff-mark">{line.marker}</span>
                  <span className="activity-diff-text">{line.content || ' '}</span>
                </div>
              ))}
            </div>
          ) : kind === 'thought' ? (
            <div className="activity-thoughts">
              {splitThoughtBlocks(shownBody).map((block, index) => (
                <div key={`thought-${index}`} className="activity-thought-block">
                  {block.label ? <div className="activity-thought-label">{block.label}</div> : null}
                  <pre className="activity-pre">{block.body}</pre>
                </div>
              ))}
              {running ? <span className="thought-caret" aria-hidden /> : null}
            </div>
          ) : (
            <pre className="activity-pre">
              {shownBody}
            </pre>
          )}
        </div>
      ) : null}
      {open && message.images && message.images.length > 0 ? (
        <div className="activity-images">
          {message.images.map((src, index) => (
            <img key={`activity-img-${index}`} src={src} alt="Captura" className="activity-image" />
          ))}
        </div>
      ) : null}
    </div>
  )
}

const COLLAPSE_KINDS: ToolKind[] = ['list', 'web']

/** Shell stays inspectable: keep last command previews when collapsing ×N. */
function mergeShellRows(prev: ActivityMessage, next: ActivityMessage): ActivityMessage {
  const repeat = (prev.repeat || 1) + (next.repeat || 1)
  const prior = String(prev.content || '').trim()
  const chunks = prior
    ? prior.split('\n---\n').map((part) => part.trim()).filter(Boolean)
    : []
  const nextPreview = String(next.preview || '').trim()
  const nextBody = String(next.content || '').trim()
  const chunk = nextPreview
    ? `$ ${nextPreview}\n${nextBody.slice(0, 500)}`
    : nextBody.slice(0, 800)
  if (chunk) chunks.push(chunk)
  const kept = chunks.slice(-4)
  return {
    ...next,
    id: prev.id,
    repeat,
    preview: next.preview || prev.preview,
    content: kept.join('\n---\n'),
    details: undefined,
  }
}

function rowKind(message: ActivityMessage): ToolKind {
  return toolKind(message.tool_name || '', message.tool_title || '', message.content)
}

function rowBlob(message: ActivityMessage): string {
  return [message.content, message.details].filter(Boolean).join('\n\n')
}

function isHardFail(message: ActivityMessage): boolean {
  const blob = rowBlob(message)
  return !isPartialCommit(blob) && !isTruncationRetry(blob) && /^\s*(Error|ERROR):/i.test(message.content)
}

function lastNonThoughtIndex(rows: ActivityMessage[]): number {
  for (let i = rows.length - 1; i >= 0; i--) {
    if (rowKind(rows[i]) !== 'thought') return i
  }
  return -1
}

function rowDiff(message: ActivityMessage): string {
  const fromDetails = String(message.details || '').trim()
  if (fromDetails) return fromDetails
  return diffSource(rowBlob(message))
}

function mergeEditRows(prev: ActivityMessage, next: ActivityMessage): ActivityMessage {
  const nextHunk = rowDiff(next)
  const prevHunk = rowDiff(prev)
  const hunks = [prevHunk, nextHunk].filter((hunk) => hunk && !isJunkHunk(hunk))
  return {
    ...next,
    id: prev.id,
    repeat: (prev.repeat || 1) + (next.repeat || 1),
    content: next.content || prev.content,
    details: hunks.join('\n') || prev.details || next.details,
  }
}

function thoughtRepeatCount(parts: string[]): number | undefined {
  return parts.length > 1 ? parts.length : undefined
}

function mergeThoughtRows(prev: ActivityMessage, next: ActivityMessage): ActivityMessage {
  const prevParts = String(prev.content || '')
    .split(/── pensamiento \d+ ──/)
    .map((part) => part.trim())
    .filter(Boolean)
  const nextBody = String(next.content || '').trim()
  if (nextBody) {
    const last = prevParts[prevParts.length - 1] || ''
    const a = nextBody.slice(0, 120).toLowerCase()
    const b = last.slice(0, 120).toLowerCase()
    const sameOpening = Boolean(
      a && b && (a === b || last.includes(nextBody.slice(0, 80)) || nextBody.includes(last.slice(0, 80))),
    )
    if (sameOpening) {
      if (nextBody.length > last.length) {
        prevParts[prevParts.length - 1] = nextBody
      } else {
        return prev
      }
    } else {
      prevParts.push(nextBody)
    }
  }
  const labeled = prevParts.map((part, index) => `── pensamiento ${index + 1} ──\n${part}`)
  return {
    ...prev,
    repeat: thoughtRepeatCount(prevParts),
    content: labeled.join('\n\n'),
  }
}

/** Keep last few search bodies visible when collapsing ×N greps (Hermes: observable tools). */
function mergeSearchRows(prev: ActivityMessage, next: ActivityMessage): ActivityMessage {
  const repeat = (prev.repeat || 1) + (next.repeat || 1)
  const prior = String(prev.details || prev.content || '').trim()
  const chunks = prior
    ? prior.split('\n---\n').map((part) => part.trim()).filter(Boolean)
    : []
  const nextBody = String(next.content || '').trim()
  if (nextBody) chunks.push(nextBody)
  const kept = chunks.slice(-3)
  return {
    ...next,
    id: prev.id,
    repeat,
    content: kept.join('\n---\n'),
    details: undefined,
  }
}

export function collapseActivityMessages(messages: ActivityMessage[]): ActivityMessage[] {
  const out: ActivityMessage[] = []
  for (const message of messages) {
    const blob = rowBlob(message)
    if (isTruncationRetry(blob) && !isPartialCommit(blob) && !message.running) {
      continue
    }
    const kind = rowKind(message)
    if (kind === 'thought' && !message.running && String(message.content || '').trim().length < 4) {
      continue
    }
    if ((kind === 'edit' || kind === 'write') && !message.running && !isHardFail(message)) {
      const path = fileKey(message)
      const idx = lastNonThoughtIndex(out)
      if (idx >= 0 && path) {
        const prev = out[idx]
        const prevKind = rowKind(prev)
        if (
          prevKind === kind &&
          fileKey(prev) === path &&
          !prev.running &&
          !isHardFail(prev)
        ) {
          out[idx] = mergeEditRows(prev, message)
          continue
        }
      }
    }
    const last = out[out.length - 1]
    const lastKind = last ? rowKind(last) : null
    if (last && kind === 'thought' && lastKind === 'thought' && !last.running && !message.running) {
      out[out.length - 1] = mergeThoughtRows(last, message)
      continue
    }
    if (last && kind === 'search' && lastKind === 'search' && !last.running && !message.running) {
      out[out.length - 1] = mergeSearchRows(last, message)
      continue
    }
    if (last && kind === 'shell' && lastKind === 'shell' && !last.running && !message.running) {
      out[out.length - 1] = mergeShellRows(last, message)
      continue
    }
    if (
      last &&
      lastKind === kind &&
      COLLAPSE_KINDS.includes(kind) &&
      !last.running &&
      !message.running
    ) {
      out[out.length - 1] = { ...message, id: last.id, repeat: (last.repeat || 1) + 1 }
      continue
    }
    // Consecutive reads still collapse lightly (path-focused), but keep last body.
    if (last && kind === 'read' && lastKind === 'read' && !last.running && !message.running) {
      out[out.length - 1] = {
        ...message,
        id: last.id,
        repeat: (last.repeat || 1) + 1,
        preview: message.preview || last.preview,
      }
      continue
    }
    out.push(message)
  }
  return out
}

function formatActivityStartedAt(raw?: string): string {
  const ms = Date.parse(String(raw || ''))
  if (!Number.isFinite(ms)) return ''
  const d = new Date(ms)
  const date = d.toLocaleDateString('es-ES', { year: 'numeric', month: '2-digit', day: '2-digit' })
  const time = d.toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' })
  return `${date} ${time}`
}

export function ToolActivityList({
  messages,
  live = false,
  startedAt,
  wallStart = 0,
  wallEnd = 0,
  defaultOpen = false,
  onOpenPath,
  onRejectPath,
}: {
  messages: ActivityMessage[]
  live?: boolean
  startedAt?: string
  wallStart?: number
  wallEnd?: number
  defaultOpen?: boolean
  onOpenPath?: (path: string) => void
  onRejectPath?: (path: string) => void
}) {
  const { open, toggle, ref: toggleRef } = useExpandAnchor<HTMLButtonElement>(defaultOpen)
  const rows = collapseActivityMessages(messages)
  const ticking = live || rows.some((item) => item.running)
  const elapsed = useActivityElapsed(messages, ticking, startedAt, wallStart, wallEnd)
  const startedTip = startedAt ? `Acciones iniciadas el ${formatActivityStartedAt(startedAt)}` : ''

  useEffect(() => {
    ensureScopedSelectAll()
  }, [])

  if (rows.length === 0) return null
  const last = rows[rows.length - 1]
  const lastKind = toolKind(last.tool_name || '', last.tool_title || '', last.content)
  const lastVerb = last.draft || /borrador/i.test(last.tool_title || '')
    ? 'Borrador'
    : toolVerb(lastKind, Boolean(last.running), false)
  const lastDetail = lastKind === 'thought'
    ? ''
    : extractPath([last.content, last.details].filter(Boolean).join('\n\n'))
  const countLabel = messages.length === 1 ? '1 acción' : `${messages.length} acciones`

  return (
    <div className={`tool-activity-group ${open ? 'open' : ''}`}>
      <button
        type="button"
        className="tool-activity-toggle"
        aria-expanded={open}
        ref={toggleRef}
        onClick={toggle}
      >
        <ChevronRight size={13} className={`activity-chev ${open ? 'open' : ''}`} />
        <span className="tool-activity-count">{countLabel}</span>
        <span className="tool-activity-last">{lastVerb}{lastDetail ? ` ${lastDetail}` : ''}</span>
        <span
          className={`tool-activity-elapsed${ticking ? ' live' : ''}`}
          data-tip={startedTip || undefined}
          title={startedTip || undefined}
        >
          {elapsed}
        </span>
      </button>
      {open ? (
        <div className="tool-activity">
          {rows.map((message) => (
            <ToolActivityRow
              key={message.id}
              message={message}
              onOpenPath={onOpenPath}
              onRejectPath={onRejectPath}
            />
          ))}
        </div>
      ) : null}
    </div>
  )
}

export type ThreadItem<T> =
  | { kind: 'single'; message: T }
  | { kind: 'tools'; messages: T[]; startedAt?: string }

export function groupThreadMessages<T extends { role: string; content?: string; created_at?: string; tool_name?: string }>(
  messages: T[],
): ThreadItem<T>[] {
  const out: ThreadItem<T>[] = []
  let lastUserAt: string | undefined
  let tools: T[] = []

  const flushTools = () => {
    if (tools.length) {
      out.push({ kind: 'tools', messages: tools, startedAt: lastUserAt || tools[0]?.created_at })
      tools = []
    }
  }

  for (const message of messages) {
    if (message.role === 'user') {
      flushTools()
      lastUserAt = message.created_at
      out.push({ kind: 'single', message })
      continue
    }
    if (message.role === 'tool') {
      tools.push(message)
      continue
    }
    // La narración visible vive en el chat, en su punto cronológico: cada
    // comentario corta el bloque de Acciones como lo hacen ZCode/Codex.
    flushTools()
    out.push({ kind: 'single', message })
  }
  flushTools()
  return out
}
