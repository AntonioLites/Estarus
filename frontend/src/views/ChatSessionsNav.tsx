import { appBridge } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'
import { useCallback, useEffect, useMemo, useRef, useState, type MouseEvent, type KeyboardEvent } from 'react'
import { Archive, Check, Pencil, Pin, PinOff, RotateCcw, Trash2, X } from 'lucide-react'
import { isPinnedChat, readPinnedChatIds, savePinnedChatIds, togglePinnedChat } from '../core/pinnedChats'
import { clearComposerDraft } from '../core/workspaceShared'

export type ChatSessionSummary = {
  id: string
  title: string
  message_count?: number
  messages?: unknown[]
  updated_at?: string
  created_at?: string
}

type Bridge = {
  ListCoworkSessions?: () => Promise<ChatSessionSummary[]>
  GetCoworkState?: () => Promise<{ sessions?: ChatSessionSummary[] }>
  PruneEmptyCoworkSessions?: () => Promise<void>
  ListArchivedCoworkSessions?: () => Promise<ChatSessionSummary[]>
  ArchiveCoworkSession?: (sessionID: string) => Promise<void>
  RestoreCoworkSession?: (sessionID: string) => Promise<void>
  DeleteCoworkSessionPermanently?: (sessionID: string) => Promise<void>
  RenameCoworkSession?: (sessionID: string, title: string) => Promise<ChatSessionSummary>
}

const bridge = () => appBridge<Bridge>()

type Cache = {
  at: number
  sessions: ChatSessionSummary[]
}

let sessionCache: Cache = { at: 0, sessions: [] }
const CACHE_TTL_MS = 20_000
const listeners = new Set<() => void>()

function notifyCache() {
  listeners.forEach((fn) => fn())
}

function messageCount(session: ChatSessionSummary) {
  if (typeof session.message_count === 'number') return session.message_count
  return session.messages?.length || 0
}

function normalizeList(list: ChatSessionSummary[]) {
  return list
    .filter((item) => item?.id && messageCount(item) > 0)
    .map((item) => ({
      id: item.id,
      title: item.title || 'Sin título',
      message_count: messageCount(item),
      updated_at: item.updated_at,
      created_at: item.created_at,
    }))
}

/** Compact right-aligned age like LocalStudio: ahora, 5m, 3h, 2d, 4w. */
export function relativeChatAge(value?: string | null): string {
  if (!value) return ''
  const then = Date.parse(value)
  if (!Number.isFinite(then)) return ''
  const seconds = Math.max(0, (Date.now() - then) / 1000)
  if (seconds < 60) return 'ahora'
  const minutes = seconds / 60
  if (minutes < 60) return `${Math.floor(minutes)}m`
  const hours = minutes / 60
  if (hours < 24) return `${Math.floor(hours)}h`
  const days = hours / 24
  if (days < 7) return `${Math.floor(days)}d`
  return `${Math.floor(days / 7)}w`
}

async function fetchSessionSummaries(force = false): Promise<ChatSessionSummary[]> {
  const now = Date.now()
  if (!force && sessionCache.sessions.length && now - sessionCache.at < CACHE_TTL_MS) {
    return sessionCache.sessions
  }
  const api = bridge()
  let list: ChatSessionSummary[] = []
  try {
    if (api?.ListCoworkSessions) {
      list = normalizeList(await api.ListCoworkSessions())
    } else {
      const state = await api?.GetCoworkState?.()
      list = normalizeList(Array.isArray(state?.sessions) ? state!.sessions : [])
    }
  } catch {
    list = sessionCache.sessions
  }
  sessionCache = { at: Date.now(), sessions: list }
  notifyCache()
  return list
}

export function invalidateChatSessionCache() {
  sessionCache = { at: 0, sessions: [] }
  notifyCache()
}

export function useChatSessions(activeSessionId?: string) {
  const [sessions, setSessions] = useState<ChatSessionSummary[]>(() => sessionCache.sessions)
  const [pinnedIds, setPinnedIds] = useState<string[]>(() => readPinnedChatIds())
  const [loading, setLoading] = useState(sessionCache.sessions.length === 0)

  const refresh = useCallback(async (force = false) => {
    if (!sessionCache.sessions.length) setLoading(true)
    try {
      const list = await fetchSessionSummaries(force)
      setSessions(list)
    } finally {
      setLoading(false)
    }
  }, [])

  useEffect(() => {
    const onCache = () => setSessions(sessionCache.sessions)
    const onPinned = () => setPinnedIds(readPinnedChatIds())
    const onChatsChanged = () => { void refresh(true) }
    listeners.add(onCache)
    window.addEventListener('estarus-pinned-chats', onPinned)
    window.addEventListener('estarus-chats-changed', onChatsChanged)
    // El auto-título con contexto lo propone el backend al terminar el
    // primer intercambio: refrescamos para verlo al momento.
    const offTitle = wailsRuntime().EventsOn?.('cowork:title-changed', () => {
      invalidateChatSessionCache()
      void refresh(true)
    })
    void refresh(false)
    void bridge()?.PruneEmptyCoworkSessions?.().then(() => refresh(true)).catch(() => undefined)
    const timer = window.setInterval(() => { void refresh(false) }, 15000)
    return () => {
      listeners.delete(onCache)
      window.removeEventListener('estarus-pinned-chats', onPinned)
      window.removeEventListener('estarus-chats-changed', onChatsChanged)
      offTitle?.()
      window.clearInterval(timer)
    }
  }, [refresh])

  useEffect(() => {
    if (!activeSessionId) return
    void refresh(false)
  }, [activeSessionId, refresh])

  const pinned = useMemo(() => {
    const byId = new Map(sessions.map((item) => [item.id, item]))
    return pinnedIds.map((id) => byId.get(id)).filter(Boolean) as ChatSessionSummary[]
  }, [sessions, pinnedIds])

  const recent = useMemo(() => {
    const pinnedSet = new Set(pinnedIds)
    return sessions.filter((item) => !pinnedSet.has(item.id)).slice(0, 40)
  }, [sessions, pinnedIds])

  const togglePin = (id: string) => {
    setPinnedIds(togglePinnedChat(id))
  }

  return { sessions, pinned, recent, pinnedIds, loading, refresh, togglePin, isPinned: isPinnedChat }
}

function SessionRow({
  item,
  pinnedRow,
  active,
  busy,
  onOpen,
  onDeleted,
  onRenamed,
  onTogglePin,
}: {
  item: ChatSessionSummary
  pinnedRow: boolean
  active: boolean
  busy?: boolean
  onOpen: (id: string) => void
  onDeleted?: (id: string) => void
  onRenamed?: (id: string, title: string) => void
  onTogglePin: (id: string) => void
}) {
  const [mode, setMode] = useState<'idle' | 'rename' | 'confirm'>('idle')
  const [draft, setDraft] = useState(item.title || 'Sin título')
  const [saving, setSaving] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)

  useEffect(() => {
    if (mode === 'rename') {
      setDraft(item.title || 'Sin título')
      window.requestAnimationFrame(() => {
        inputRef.current?.focus()
        inputRef.current?.select()
      })
    }
  }, [mode, item.title])

  const age = relativeChatAge(item.updated_at || item.created_at)
  const title = item.title || 'Sin título'

  const commitRename = async () => {
    const next = draft.trim() || 'Sin título'
    if (next === title) {
      setMode('idle')
      return
    }
    setSaving(true)
    try {
      const updated = await bridge()?.RenameCoworkSession?.(item.id, next)
      const finalTitle = updated?.title || next
      sessionCache = {
        at: Date.now(),
        sessions: sessionCache.sessions.map((row) => (
          row.id === item.id ? { ...row, title: finalTitle, updated_at: updated?.updated_at || row.updated_at } : row
        )),
      }
      notifyCache()
      onRenamed?.(item.id, finalTitle)
      window.dispatchEvent(new CustomEvent('estarus-chat-renamed', { detail: { id: item.id, title: finalTitle } }))
      window.dispatchEvent(new Event('estarus-chats-changed'))
      setMode('idle')
    } catch {
      setMode('idle')
    } finally {
      setSaving(false)
    }
  }

  // «Borrar» archiva el chat: sale de la lista y queda recuperable en la
  // sección Archivo (debajo); el borrado definitivo vive solo allí.
  const confirmDelete = () => {
    const id = item.id
    savePinnedChatIds(readPinnedChatIds().filter((pin) => pin !== id))
    // El borrador sin enviar acompaña al chat al archivo; se recupera si el
    // chat vuelve a la lista.
    sessionCache = {
      at: Date.now(),
      sessions: sessionCache.sessions.filter((row) => row.id !== id),
    }
    notifyCache()
    onDeleted?.(id)
    void bridge()?.ArchiveCoworkSession?.(id).catch(() => {
      void fetchSessionSummaries(true)
    })
  }


  const stop = (event: MouseEvent) => {
    event.preventDefault()
    event.stopPropagation()
  }

  if (mode === 'confirm') {
    return (
      <div className={`chat-session-row confirm ${active ? 'active' : ''}`} role="group" aria-label={`Confirmar archivado de ${title}`}>
        <span className="chat-session-confirm-label">¿Archivar este chat?</span>
        <div className="chat-session-confirm-actions">
          <button type="button" className="chat-session-confirm-cancel" disabled={saving} onClick={() => setMode('idle')}>
            No
          </button>
          <button type="button" className="chat-session-confirm-yes" disabled={saving} onClick={() => void confirmDelete()}>
            Archivar
          </button>
        </div>
      </div>
    )
  }

  if (mode === 'rename') {
    return (
      <div className={`chat-session-row rename ${active ? 'active' : ''}`}>
        <input
          ref={inputRef}
          className="chat-session-rename-input"
          value={draft}
          disabled={saving}
          aria-label="Nuevo nombre del chat"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={() => { if (!busy) void commitRename() }}
          onKeyDown={(event: KeyboardEvent<HTMLInputElement>) => {
            if (event.key === 'Enter') {
              event.preventDefault()
              void commitRename()
            }
            if (event.key === 'Escape') {
              event.preventDefault()
              setDraft(title)
              setMode('idle')
            }
          }}
        />
        <button
          type="button"
          className="chat-session-action"
          aria-label="Guardar nombre"
          disabled={saving}
          onMouseDown={stop}
          onClick={(event) => {
            stop(event)
            void commitRename()
          }}
        >
          <Check size={13} />
        </button>
        <button
          type="button"
          className="chat-session-action"
          aria-label="Cancelar"
          disabled={saving}
          onMouseDown={stop}
          onClick={(event) => {
            stop(event)
            setDraft(title)
            setMode('idle')
          }}
        >
          <X size={13} />
        </button>
      </div>
    )
  }

  return (
    <div className={`chat-session-row ${active ? 'active' : ''} ${pinnedRow ? 'pinned' : ''}`}>
      <button
        type="button"
        className="chat-session-open"
        data-tip={title}
        onClick={() => onOpen(item.id)}
        onDoubleClick={(event) => {
          stop(event)
          setMode('rename')
        }}
      >
        {busy && (
          <span className="chat-session-busy" aria-label="El chat está trabajando" role="status">
            <i /><i /><i />
          </span>
        )}
        <span className="chat-session-title">{title}</span>
        {age ? <span className="chat-session-age">{age}</span> : null}
      </button>
      <div className="chat-session-actions">
        <button
          type="button"
          className={`chat-session-action ${pinnedRow ? 'on' : ''}`}
          data-tip={pinnedRow ? 'Quitar de fijados.' : 'Fijar chat.'}
          aria-label={pinnedRow ? 'Quitar de fijados' : 'Fijar chat'}
          onClick={(event) => {
            stop(event)
            onTogglePin(item.id)
          }}
        >
          {pinnedRow ? <PinOff size={13} /> : <Pin size={13} />}
        </button>
        <button
          type="button"
          className="chat-session-action"
          data-tip="Cambiar nombre."
          aria-label="Cambiar nombre"
          onClick={(event) => {
            stop(event)
            setMode('rename')
          }}
        >
          <Pencil size={13} />
        </button>
        <button
          type="button"
          className="chat-session-action danger"
          data-tip="Archivar chat (recuperable en Archivo)."
          aria-label="Archivar"
          onClick={(event) => {
            stop(event)
            setMode('confirm')
          }}
        >
          <Trash2 size={13} />
        </button>
      </div>
    </div>
  )
}

let archiveCache: Cache = { at: 0, sessions: [] }

async function fetchArchivedSummaries(force = false): Promise<ChatSessionSummary[]> {
  const now = Date.now()
  if (!force && archiveCache.sessions.length && now - archiveCache.at < CACHE_TTL_MS) {
    return archiveCache.sessions
  }
  try {
    const list = normalizeList((await bridge()?.ListArchivedCoworkSessions?.()) || [])
    archiveCache = { at: Date.now(), sessions: list }
  } catch {
    archiveCache = { at: Date.now(), sessions: archiveCache.sessions }
  }
  return archiveCache.sessions
}

/** Fila del Archivo: click = recuperar; la papelera borra DEFINITIVAMENTE. */
function ArchiveRow({
  item,
  onPurged,
}: {
  item: ChatSessionSummary
  onPurged?: (id: string) => void
}) {
  const [mode, setMode] = useState<'idle' | 'confirm'>('idle')
  const [busy, setBusy] = useState(false)
  const age = relativeChatAge(item.updated_at || item.created_at)
  const title = item.title || 'Sin título'

  const restore = async () => {
    if (busy) return
    setBusy(true)
    try {
      await bridge()?.RestoreCoworkSession?.(item.id)
      archiveCache = {
        at: Date.now(),
        sessions: archiveCache.sessions.filter((row) => row.id !== item.id),
      }
      sessionCache = { at: 0, sessions: [] }
      notifyCache()
      window.dispatchEvent(new Event('estarus-chats-changed'))
    } catch {
      void fetchArchivedSummaries(true)
    } finally {
      setBusy(false)
    }
  }

  const purge = async () => {
    if (busy) return
    setBusy(true)
    try {
      await bridge()?.DeleteCoworkSessionPermanently?.(item.id)
      savePinnedChatIds(readPinnedChatIds().filter((pin) => pin !== item.id))
      // Borrado definitivo: aquí sí se pierde el borrador sin enviar.
      clearComposerDraft(item.id)
      archiveCache = {
        at: Date.now(),
        sessions: archiveCache.sessions.filter((row) => row.id !== item.id),
      }
      setMode('idle')
      onPurged?.(item.id)
    } catch {
      void fetchArchivedSummaries(true)
    } finally {
      setBusy(false)
    }
  }

  if (mode === 'confirm') {
    return (
      <div className="chat-session-row confirm" role="group" aria-label={`Confirmar borrado definitivo de ${title}`}>
        <span className="chat-session-confirm-label">¿Borrar para siempre? No hay vuelta atrás.</span>
        <div className="chat-session-confirm-actions">
          <button type="button" className="chat-session-confirm-cancel" disabled={busy} onClick={() => setMode('idle')}>
            No
          </button>
          <button type="button" className="chat-session-confirm-yes" disabled={busy} onClick={() => void purge()}>
            Borrar del todo
          </button>
        </div>
      </div>
    )
  }

  return (
    <div className="chat-session-row archived">
      <button type="button" className="chat-session-open" data-tip={`${title} — click para recuperar`} onClick={() => void restore()}>
        <span className="chat-session-title">{title}</span>
        {age ? <span className="chat-session-age">{age}</span> : null}
      </button>
      <div className="chat-session-actions">
        <button
          type="button"
          className="chat-session-action"
          data-tip="Recuperar chat."
          aria-label="Recuperar"
          disabled={busy}
          onClick={(event) => {
            stopEvent(event)
            void restore()
          }}
        >
          <RotateCcw size={13} />
        </button>
        <button
          type="button"
          className="chat-session-action danger"
          data-tip="Borrar para siempre."
          aria-label="Borrar definitivamente"
          disabled={busy}
          onClick={(event) => {
            stopEvent(event)
            setMode('confirm')
          }}
        >
          <Trash2 size={13} />
        </button>
      </div>
    </div>
  )
}

function stopEvent(event: MouseEvent) {
  event.preventDefault()
  event.stopPropagation()
}

export function ChatSessionsList({
  compact = false,
  activeSessionId,
  onOpenSession,
  onDeleted,
  onRenamed,
  showEmpty = true,
  busyIds,
}: {
  compact?: boolean
  activeSessionId?: string
  onOpenSession: (sessionId: string) => void
  onDeleted?: (sessionId: string) => void
  onRenamed?: (sessionId: string, title: string) => void
  showEmpty?: boolean
  /** Sesiones con un turno en curso (cowork:turn-start/done): puntos azules. */
  busyIds?: Record<string, true>
}) {
  const { pinned, recent, togglePin, loading } = useChatSessions(activeSessionId)
  const [archiveOpen, setArchiveOpen] = useState(false)
  const [archived, setArchived] = useState<ChatSessionSummary[]>([])
  const [archiveLoading, setArchiveLoading] = useState(false)

  const loadArchive = useCallback(async (force = false) => {
    setArchiveLoading(true)
    try {
      setArchived(await fetchArchivedSummaries(force))
    } finally {
      setArchiveLoading(false)
    }
  }, [])

  // Con el Archivo desplegado, cualquier cambio de chats lo trae al día
  // (p. ej. acabas de archivar uno desde Recientes).
  useEffect(() => {
    if (!archiveOpen) return
    const onChanged = () => { void loadArchive(true) }
    window.addEventListener('estarus-chats-changed', onChanged)
    return () => window.removeEventListener('estarus-chats-changed', onChanged)
  }, [archiveOpen, loadArchive])

  if (compact && pinned.length === 0 && recent.length === 0 && !loading) {
    return showEmpty ? <p className="chat-sessions-empty">Aún no hay chats guardados.</p> : null
  }

  const renderRow = (item: ChatSessionSummary, pinnedRow: boolean) => (
    <SessionRow
      key={item.id}
      item={item}
      pinnedRow={pinnedRow}
      active={item.id === activeSessionId}
      busy={Boolean(busyIds && busyIds[item.id])}
      onOpen={onOpenSession}
      onDeleted={onDeleted}
      onRenamed={onRenamed}
      onTogglePin={togglePin}
    />
  )

  return (
    <div className={`chat-sessions-nav ${compact ? 'compact' : ''}`}>
      {pinned.length > 0 && (
        <section className="chat-sessions-section">
          <span className={compact ? 'chat-sessions-caption' : 'nav-label tools-label'}>Fijados</span>
          <div className="chat-sessions-list">
            {pinned.map((item) => renderRow(item, true))}
          </div>
        </section>
      )}
      <section className="chat-sessions-section">
        {(recent.length > 0 || pinned.length === 0) && (
          <span className={compact ? 'chat-sessions-caption' : 'nav-label tools-label'}>Recientes</span>
        )}
        <div className="chat-sessions-list">
          {loading && recent.length === 0 && pinned.length === 0 && <p className="chat-sessions-empty">Cargando…</p>}
          {!loading && recent.length === 0 && pinned.length === 0 && showEmpty && (
            <p className="chat-sessions-empty">Aún no hay chats guardados.</p>
          )}
          {recent.map((item) => renderRow(item, false))}
        </div>
      </section>
      <section className="chat-sessions-section chat-archive-section">
        <button
          type="button"
          className={`chat-archive-toggle ${archiveOpen ? 'open' : ''}`}
          aria-expanded={archiveOpen}
          data-tip="Chats archivados: recupera o borra del todo."
          onClick={() => {
            const next = !archiveOpen
            setArchiveOpen(next)
            if (next) void loadArchive(true)
          }}
        >
          <Archive size={13} />
          <span>Archivo</span>
          {archived.length > 0 && !archiveOpen && <b>{archived.length}</b>}
        </button>
        {archiveOpen && (
          <div className="chat-sessions-list">
            {archiveLoading && archived.length === 0 && <p className="chat-sessions-empty">Cargando…</p>}
            {!archiveLoading && archived.length === 0 && (
              <p className="chat-sessions-empty">El archivo está vacío. Los chats que archives aparecerán aquí y podrás recuperarlos.</p>
            )}
            {archived.map((item) => (
              <ArchiveRow
                key={item.id}
                item={item}
                onPurged={() => setArchived(archiveCache.sessions)}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  )
}
