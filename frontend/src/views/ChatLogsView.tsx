import { useEffect, useMemo, useState, type MouseEvent as ReactMouseEvent } from 'react'
import { appBridge } from '../core/bridge'
import { groupThreadMessages, ToolActivityList, toolKind, type ActivityMessage } from '../components/ToolActivity'
import '../styles/chat-logs.css'

type AppBridge = {
  ListCoworkSessions?: () => Promise<CoworkSessionSummary[]>
  GetCoworkSession?: (sessionID: string) => Promise<CoworkSession>
  ReadSessionLog?: (sessionID: string, kind: string) => Promise<string>
  ReadSessionBitacora?: (sessionID: string) => Promise<string>
}

function bridge(): AppBridge | undefined {
  return appBridge<AppBridge>()
}

type CoworkSessionSummary = {
  id: string
  title: string
  permission: string
  mode: string
  message_count?: number
  created_at?: string
  updated_at?: string
}

type CoworkMessage = {
  id: string
  role: string
  content: string
  details?: string
  preview?: string
  tool_name?: string
  tool_title?: string
  created_at?: string
}

type CoworkSession = {
  id: string
  title: string
  permission: string
  mode: string
  needs_resume?: boolean
  messages: CoworkMessage[]
  updated_at?: string
}

function formatSessionStamp(raw?: string) {
  const ms = Date.parse(String(raw || ''))
  if (!Number.isFinite(ms)) return ''
  return new Date(ms).toLocaleString('es-ES', { year: 'numeric', month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' })
}

// Bitácora: el registro append-only de la sesión (paridad del session log de
// DeepSeek Harness). Una línea por evento: mensajes, pasos de herramienta,
// compactaciones y cierres de turno, tal y como ocurrieron.
type BitacoraEvent = {
  seq: number
  time?: string
  type: string
  turn_id?: string
  tool_name?: string
  tool_title?: string
  preview?: string
  note?: string
  stop_reason?: string
  error?: string
  content?: string
}

const BITACORA_LABEL: Record<string, string> = {
  turn_start: 'Inicio de turno',
  user_message: 'Mensaje del usuario',
  assistant_message: 'Respuesta del asistente',
  assistant_patch: 'Respuesta corregida',
  tool_step: 'Acción de herramienta',
  compaction: 'Compactación del historial',
  turn_end: 'Fin de turno',
  rewind: 'Rebobinado',
  migrated: 'Migración del histórico',
}

function bitacoraEventSummary(ev: BitacoraEvent): string {
  const bits: string[] = []
  if (ev.tool_title || ev.tool_name) bits.push(ev.tool_title || ev.tool_name || '')
  if (ev.preview) bits.push(ev.preview)
  if (ev.stop_reason) bits.push(`cierre: ${ev.stop_reason}`)
  if (ev.error) bits.push(ev.error)
  if (ev.note) bits.push(ev.note)
  if (bits.length === 0 && ev.content) bits.push(ev.content.slice(0, 140))
  return bits.join(' · ')
}

function formatBitacoraStamp(raw?: string) {
  const ms = Date.parse(String(raw || ''))
  if (!Number.isFinite(ms)) return ''
  return new Date(ms).toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit', second: '2-digit' })
}

type MenuState = {
  x: number
  y: number
  fullPayload: string
  summaryPayload: string
}

function runtimeClipboard() {
  return (window as unknown as {
    runtime?: {
      ClipboardSetText?: (text: string) => Promise<boolean>
      ClipboardGetText?: () => Promise<string>
    }
  }).runtime
}

async function copyText(text: string) {
  try {
    if (runtimeClipboard()?.ClipboardSetText) {
      await runtimeClipboard()!.ClipboardSetText!(text)
      return
    }
  } catch {
    /* fall through */
  }
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text)
    return
  }
  const area = document.createElement('textarea')
  area.value = text
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  document.execCommand('copy')
  document.body.removeChild(area)
}

function clampMenuPosition(x: number, y: number, width: number, height: number) {
  const pad = 8
  const maxX = Math.max(pad, window.innerWidth - width - pad)
  const maxY = Math.max(pad, window.innerHeight - height - pad)
  return {
    x: Math.min(Math.max(pad, x), maxX),
    y: Math.min(Math.max(pad, y), maxY),
  }
}

export default function ChatLogsView() {
  const [sessions, setSessions] = useState<CoworkSessionSummary[]>([])
  const [selectedId, setSelectedId] = useState('')
  const [selected, setSelected] = useState<CoworkSession | null>(null)
  const [loading, setLoading] = useState(false)
  const [menu, SetMenu] = useState<MenuState | null>(null)
  const [bitacora, setBitacora] = useState<BitacoraEvent[] | null>(null)
  // P4.7: filtro de texto para sesiones, bitácora y acciones — la página
  // solo permitía copiar el bloque, sin forma de encontrar nada.
  const [query, setQuery] = useState('')

  useEffect(() => {
    let cancelled = false
    void bridge()?.ListCoworkSessions?.()
      .then((list) => {
        if (cancelled) return
        if (!Array.isArray(list)) return
        setSessions(list as CoworkSessionSummary[])
        if (!selectedId && list.length) setSelectedId(list[0].id)
      })
      .catch(() => undefined)
    return () => { cancelled = true }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  useEffect(() => {
    if (!selectedId) return
    setLoading(true)
    setBitacora(null)
    let cancelled = false
    void bridge()?.GetCoworkSession?.(selectedId)
      .then((session) => {
        if (cancelled) return
        if (!session) return
        setSelected(session as CoworkSession)
      })
      .catch(() => undefined)
      .finally(() => {
        if (cancelled) return
        setLoading(false)
      })
    return () => { cancelled = true }
  }, [selectedId])

  const toolGroups = useMemo(() => {
    if (!selected?.messages?.length) return []
    const items = groupThreadMessages<CoworkMessage>(selected.messages as any)
    return items.filter((item) => item.kind === 'tools') as Array<{ kind: 'tools'; messages: CoworkMessage[]; startedAt?: string }>
  }, [selected])

  // P4.7: tres filtros sobre el mismo texto de búsqueda.
  const visibleSessions = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return sessions
    return sessions.filter((s) => String(s.title || '').toLowerCase().includes(q))
  }, [sessions, query])

  const visibleBitacora = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!bitacora) return null
    if (!q) return bitacora
    return bitacora.filter((ev) => (
      [BITACORA_LABEL[ev.type] || ev.type, bitacoraEventSummary(ev)]
        .some((field) => String(field || '').toLowerCase().includes(q))
    ))
  }, [bitacora, query])

  const visibleGroups = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return toolGroups
    return toolGroups
      .map((group) => ({
        ...group,
        messages: group.messages.filter((m) => (
          [m.tool_title, m.tool_name, m.content]
            .some((field) => String(field || '').toLowerCase().includes(q))
        )),
      }))
      .filter((group) => group.messages.length > 0)
  }, [toolGroups, query])

  const fullLogText = useMemo(() => {
    if (!selected?.messages?.length) return ''
    if (!toolGroups.length) return ''
    const parts = toolGroups.map((group, idx) => {
      const started = group.startedAt ? formatSessionStamp(group.startedAt) : ''
      const head = `Acciones grupo #${idx + 1} (${group.messages.length} acciones)${started ? ` · ${started}` : ''}\n`
      const body = group.messages.map((m) => {
        const when = m.created_at ? formatSessionStamp(m.created_at) : ''
        const title = (m.tool_title || m.tool_name || 'acción').trim()
        const prefix = when ? `${title} · ${when}` : title
        return `${prefix}\n${String(m.content || '').trim()}`
      }).join('\n\n')
      return `${head}${body}`
    })
    return parts.join('\n\n---\n\n')
  }, [selected, toolGroups])

  const summaryLogText = useMemo(() => {
    if (!selected?.messages?.length) return ''
    if (!toolGroups.length) return ''
    const MAX_CHARS_PER_MESSAGE = 320
    const parts = toolGroups.map((group, idx) => {
      const started = group.startedAt ? formatSessionStamp(group.startedAt) : ''
      const head = `Acciones grupo #${idx + 1} (${group.messages.length} acciones)${started ? ` · ${started}` : ''}\n`
      const body = group.messages
        .map((m) => {
          const kind = toolKind(m.tool_name || '', m.tool_title || '', String(m.content || ''))
          if (kind === 'thought') return ''
          const when = m.created_at ? formatSessionStamp(m.created_at) : ''
          const title = (m.tool_title || m.tool_name || 'acción').trim()
          const prefix = when ? `${title} · ${when}` : title
          const raw = String(m.content || '').trim()
          if (!raw) return prefix

          const lines = raw.split(/\r?\n/)
          const trimmedLines = lines.map((l) => l.trim())
          const firstLine = trimmedLines.find((l) => l.length > 0) || raw

          // Si hay un error (por ejemplo "Error: ..."), lo priorizamos en el resumido
          // para que el contexto sea entendible aunque recortemos el resto.
          const errorRegex = /(error:\s*.+|falta pattern\.|excepci[o]n|exception|traceback|no se pudo|Unhandled)/i
          const errorIndexes = trimmedLines
            .map((l, i) => ({ l, i }))
            .filter(({ l }) => !!l && errorRegex.test(l))
            .map(({ i }) => i)

          if (errorIndexes.length > 0) {
            const firstErrorIdx = errorIndexes[0]
            const start = Math.max(0, firstErrorIdx - 2)
            const end = Math.min(trimmedLines.length, firstErrorIdx + 3)
            const contextLines = trimmedLines
              .slice(start, end)
              .filter(Boolean)
              .join('\n')

            const trimmed = contextLines.length > MAX_CHARS_PER_MESSAGE
              ? `${contextLines.slice(0, MAX_CHARS_PER_MESSAGE).trimEnd()}…[recortado]`
              : contextLines

            return `${prefix}\n${trimmed}`
          }

          // Para "Leer archivo", recorta el dump grande dejando solo la línea de metadatos.
          if (raw.includes('--- inicio ---')) {
            const trimmedMeta = firstLine.length > MAX_CHARS_PER_MESSAGE
              ? `${firstLine.slice(0, MAX_CHARS_PER_MESSAGE).trimEnd()}…[recortado]`
              : firstLine
            return `${prefix}\n${trimmedMeta}\n…[contenido omitido]`
          }

          const trimmed = firstLine.length > MAX_CHARS_PER_MESSAGE
            ? `${firstLine.slice(0, MAX_CHARS_PER_MESSAGE).trimEnd()}…[recortado]`
            : firstLine

          return `${prefix}\n${trimmed}`
        })
        .filter(Boolean)
        .join('\n\n')
      if (!body.trim()) return ''
      return `${head}${body}`
    })
    return parts.filter(Boolean).join('\n\n---\n\n')
  }, [selected, toolGroups])

  useEffect(() => {
    if (!menu) return
    const close = () => SetMenu(null)
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') close()
    }
    window.addEventListener('scroll', close, true)
    window.addEventListener('resize', close)
    window.addEventListener('keydown', onKey)
    return () => {
      window.removeEventListener('scroll', close, true)
      window.removeEventListener('resize', close)
      window.removeEventListener('keydown', onKey)
    }
  }, [menu])

  const oncontextmeno = (event: ReactMouseEvent<HTMLElement>) => {
    event.preventDefault()
    event.stopPropagation()
    const pues = clampMenuPosition(event.clientX, event.clientY, 180, 60)
    SetMenu({
      x: pues.x,
      y: pues.y,
      fullPayload: fullLogText || '',
      summaryPayload: summaryLogText || '',
    })
  }

  return (
    <div className="chat-logs-view">
      <div className="chat-logs-head">
        <h1>Logs</h1>
        {selected ? <small>{selected.title}</small> : null}
        <input
          className="chat-logs-search"
          type="search"
          placeholder="Filtrar chats, acciones y bitácora…"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <span className="chat-logs-folder" title="Carpeta de logs de inferencia por sesión">
          Carpeta de logs: %APPDATA%\Estarus\logs
        </span>
        {selected ? (
          <button
            type="button"
            className="chat-logs-copy-logs"
            onClick={() => {
              void bridge()?.ReadSessionLog?.(selected.id, 'txt')
                .then((text) => {
                  if (text) void copyText(text)
                })
            }}
          >
            Copiar logs de inferencia
          </button>
        ) : null}
        {selected ? (
          <button
            type="button"
            className="chat-logs-copy-logs"
            onClick={() => {
              if (bitacora) {
                setBitacora(null)
                return
              }
              void bridge()?.ReadSessionBitacora?.(selected.id)
                .then((raw) => {
                  try {
                    const parsed = JSON.parse(String(raw || '[]'))
                    setBitacora(Array.isArray(parsed) ? (parsed as BitacoraEvent[]) : [])
                  } catch {
                    setBitacora([])
                  }
                })
                .catch(() => setBitacora([]))
            }}
          >
            {bitacora ? 'Cerrar bitácora' : 'Bitácora de la sesión'}
          </button>
        ) : null}
      </div>

      <div className="chat-logs-grid">
        <aside className="chat-logs-sessions" aria-label="Chats">
          {visibleSessions.length === 0 ? (
            <div className="chat-logs-empty">{query ? "Ningún chat coincide." : "Sin chats todavía."}</div>
          ) : (
            visibleSessions.map((s) => {
              const active = s.id === selectedId
              return (
                <button
                  key={s.id}
                  type="button"
                  className={`chat-logs-session-row${active ? ' active' : ''}`}
                  onClick={() => setSelectedId(s.id)}
                  title={s.title}
                >
                  <span className="chat-logs-session-meta">
                    <span className="chat-logs-session-title">{s.title || 'Sin título'}</span>
                    <span className="chat-logs-session-sub">
                      {s.mode ? `${s.mode.toUpperCase()} · ` : ''}{formatSessionStamp(s.updated_at)}
                    </span>
                  </span>
                </button>
              )
            })
          )}
        </aside>

        <section
          className="chat-logs-content"
          aria-label="Acciones por chat"
          onContextMenu={oncontextmeno}
        >
          {loading ? (
            <div className="chat-logs-empty">Cargando…</div>
          ) : !selected ? (
            <div className="chat-logs-empty">Elige un chat en la izquierda.</div>
          ) : bitacora ? (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              {visibleBitacora!.length === 0 ? (
                <div className="chat-logs-empty">{query ? 'Ningún evento coincide.' : 'Sin eventos de bitácora todavía.'}</div>
              ) : visibleBitacora!.map((ev) => (
                <div
                  key={`${ev.seq}-${ev.type}`}
                  style={{
                    display: 'grid',
                    gridTemplateColumns: '56px 72px 190px minmax(0, 1fr)',
                    gap: 10,
                    alignItems: 'baseline',
                    padding: '7px 10px',
                    background: 'var(--surface-2)',
                    border: '1px solid var(--line)',
                    fontSize: '.82rem',
                  }}
                >
                  <span>#{ev.seq}</span>
                  <span>{formatBitacoraStamp(ev.time)}</span>
                  <span>{BITACORA_LABEL[ev.type] || ev.type}</span>
                  <span style={{ color: 'var(--muted)', overflowWrap: 'anywhere' }}>
                    {bitacoraEventSummary(ev) || '—'}
                  </span>
                </div>
              ))}
            </div>
          ) : visibleGroups.length === 0 ? (
            <div className="chat-logs-empty">{query ? 'Ninguna acción coincide con el filtro.' : 'Este chat no tiene Acciones registradas.'}</div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              {visibleGroups.map((group, idx) => (
                <ToolActivityList
                  key={`${group.startedAt || 'no-start'}-${idx}`}
                  messages={group.messages as unknown as ActivityMessage[]}
                  live={false}
                  startedAt={group.startedAt}
                  defaultOpen
                />
              ))}
            </div>
          )}
        </section>
      </div>

      {menu && (
        <>
          <button type="button" className="selection-ctx-backdrop" aria-label="Cerrar menú" onClick={() => SetMenu(null)} />
          <div
            className="selection-ctx-menu"
            role="menu"
            style={{ left: menu.x, top: menu.y }}
            onContextMenu={(event) => event.preventDefault()}
          >
            <button
              type="button"
              role="menuitem"
              disabled={!menu.fullPayload.trim()}
              onClick={() => {
                void copyText(menu.fullPayload).finally(() => SetMenu(null))
              }}
            >
                Copiar log completo
            </button>
            <button
              type="button"
              role="menuitem"
              disabled={!menu.summaryPayload.trim()}
              onClick={() => {
                void copyText(menu.summaryPayload).finally(() => SetMenu(null))
              }}
            >
              Copiar log resumido
            </button>
          </div>
        </>
      )}
    </div>
  )
}

