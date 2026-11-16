import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  ArrowUp,
  Copy,
  ExternalLink,
  FileText,
  Folder,
  RefreshCw,
} from 'lucide-react'
import {
  baseName,
  formatBytes,
  formatWhen,
  listWorkspaceDir,
  openInOS,
  readChatViewState,
  saveChatViewState,
  workspaceBridge,
  type WorkspaceEntryInfo,
  type WorkspaceListingInfo,
} from '../core/workspace'

/**
 * Explorador de carpetas del panel izquierdo. Dos ideas mandan:
 *  · Cada chat ve lo suyo: se recuerda la carpeta y el archivo abierto por chat,
 *    así al volver a una conversación el árbol enseña exactamente ese trabajo.
 *  · Poco ruido: una sola lista desplegable para saltar de lugar (en vez de
 *    nube de pastillas) y el resto como botones de icono. Solo lectura.
 */
export function WorkspaceFilesPanel({
  active = true,
  sessionKey = '__nuevo__',
}: {
  active?: boolean
  sessionKey?: string
}) {
  const [listing, setListing] = useState<WorkspaceListingInfo | null>(null)
  const [requested, setRequested] = useState('')
  const [history, setHistory] = useState<string[]>([])
  const [selected, setSelected] = useState<WorkspaceEntryInfo | null>(null)
  const [showHidden, setShowHidden] = useState(false)
  const [copied, setCopied] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const wantedFile = useRef('')
  const sessionRef = useRef(sessionKey)

  const load = useCallback(async (path: string) => {
    setLoading(true)
    setError('')
    const next = await listWorkspaceDir(path)
    if (!next) {
      setError('No se pudo leer la carpeta. ¿Está fuera de tus carpetas autorizadas?')
    } else {
      setListing(next)
      setRequested(next.path)
      saveChatViewState(sessionRef.current, { folder: next.path, file: '' })
    }
    setLoading(false)
  }, [])

  // Al cambiar de chat, su carpeta (y su archivo abierto).
  useEffect(() => {
    if (!active) return
    const view = readChatViewState(sessionKey)
    sessionRef.current = sessionKey
    wantedFile.current = view?.file ?? ''
    setHistory([])
    setSelected(null)
    setListing(null)
    void load(view?.folder ?? '')
  }, [active, sessionKey, load])

  // Terminada la lectura, recuperar el archivo que ese chat tenía abierto.
  useEffect(() => {
    if (!listing || !wantedFile.current) return
    const found = listing.entries.find((entry) => entry.path === wantedFile.current)
    wantedFile.current = ''
    if (found) setSelected(found)
  }, [listing])

  const enter = (entry: WorkspaceEntryInfo) => {
    if (!entry.is_dir) {
      setSelected(entry)
      if (listing?.path) saveChatViewState(sessionRef.current, { folder: listing.path, file: entry.path })
      return
    }
    setHistory((current) => (requested ? [...current, requested] : current))
    setSelected(null)
    void load(entry.path)
  }

  const goUp = () => {
    if (!listing?.parent) return
    const previous = history[history.length - 1]
    const target = previous
      ?? (listing.parent && workspaceStaysInside(listing.parent, listing.path) ? listing.parent : '')
    setHistory((current) => current.slice(0, -1))
    setSelected(null)
    void load(target)
  }

  const goRoot = (path: string) => {
    setHistory([])
    setSelected(null)
    void load(path)
  }

  const copyPath = async (path: string) => {
    try {
      await navigator.clipboard.writeText(path)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 1400)
    } catch {
      setError('No se pudo copiar la ruta al portapapeles.')
    }
  }

  const entries = useMemo(() => {
    const all = listing?.entries ?? []
    const visible = showHidden ? all : all.filter((entry) => !entry.name.startsWith('.'))
    // carpetas primero y después archivos, cada grupo por nombre
    return [...visible.filter((entry) => entry.is_dir), ...visible.filter((entry) => !entry.is_dir)]
  }, [listing, showHidden])

  const roots = listing?.roots ?? []
  const insideRoot = roots.some((root) => requested && requested.startsWith(root.path))

  return (
    <div className="ws-files">
      <div className="ws-files-bar">
        <div className="ws-where-wrap">
          <Folder size={13} className="ws-where-ico" aria-hidden />
          <select
            className="ws-where"
            aria-label="Ir a una carpeta"
            title={listing?.path || 'Elige una carpeta'}
            value={insideRoot ? requested : ''}
            onChange={(event) => event.target.value && goRoot(event.target.value)}
          >
            <option value="">
              {listing?.path ? baseName(listing.path) : 'Cargando…'}
            </option>
            {roots.map((root) => (
              <option key={root.path} value={root.path} disabled={!root.exists}>
                {root.label}{root.exists ? '' : ' (no existe)'}
              </option>
            ))}
          </select>
        </div>
        <button
          type="button"
          className="ws-icon-btn"
          onClick={goUp}
          disabled={!listing?.parent}
          title={listing?.parent ? `Subir a ${baseName(listing.parent)}` : 'Ya estás en la raíz'}
          aria-label="Subir un nivel"
          data-label="Subir"
        >
          <ArrowUp size={14} />
        </button>
        <button
          type="button"
          className="ws-icon-btn"
          onClick={() => void load(requested)}
          disabled={loading}
          title="Actualizar"
          aria-label="Actualizar carpeta"
          data-label="Actualizar"
        >
          <RefreshCw size={14} className={loading ? 'ws-spin' : ''} />
        </button>
        <button
          type="button"
          className="ws-icon-btn"
          onClick={() => listing?.path && openInOS(listing.path)}
          disabled={!listing?.path}
          title="Abrir en el explorador del sistema"
          aria-label="Abrir en el explorador del sistema"
          data-label="En el explorador"
        >
          <ExternalLink size={14} />
        </button>
      </div>

      <p className="ws-here" title={listing?.path || ''}>
        <span className="ws-here-path">{listing?.path || 'Cargando…'}</span>
        {listing && (
          <span className="ws-here-count">
            {listing.dirs} {listing.dirs === 1 ? 'carpeta' : 'carpetas'} · {listing.files} {listing.files === 1 ? 'archivo' : 'archivos'}
          </span>
        )}
      </p>

      {error && <p className="ws-files-note warn">{error}</p>}
      {listing?.message && !error && <p className="ws-files-note">{listing.message}</p>}

      <ul className="ws-tree" role="tree" aria-label="Contenido de la carpeta">
        {entries.map((entry) => {
          const isSelected = selected?.path === entry.path
          return (
            <li key={entry.path} role="none">
              <button
                type="button"
                role="treeitem"
                aria-selected={isSelected}
                className={`ws-tree-row ${isSelected ? 'is-selected' : ''} ${entry.is_dir ? 'is-dir' : ''}`}
                onClick={() => enter(entry)}
                onDoubleClick={() => openInOS(entry.path)}
                title={entry.path}
              >
                <span className="ws-tree-ico">
                  {entry.is_dir
                    ? <Folder size={14} />
                    : <FileText size={14} />}
                </span>
                <span className="ws-tree-name">{entry.name}</span>
                <span className="ws-tree-meta">
                  {!entry.is_dir && entry.size > 0 && <em>{formatBytes(entry.size)}</em>}
                  {entry.modified_at && <i>{formatWhen(entry.modified_at)}</i>}
                </span>
              </button>
            </li>
          )
        })}
      </ul>

      {entries.length > 0 && (
        <div className="ws-files-foot">
          <label className="ws-check">
            <input type="checkbox" checked={showHidden} onChange={(event) => setShowHidden(event.target.checked)} />
            <span>Ver ocultos</span>
          </label>
          {selected && (
            <div className="ws-files-actions">
              <button
                type="button"
                className="ws-mini-btn"
                onClick={() => openInOS(selected.path)}
                title="Abrir con la app asociada"
                data-label="Abrir"
              >
                <ExternalLink size={13} />
                <span className="btn-label">Abrir</span>
              </button>
              <button
                type="button"
                className="ws-mini-btn"
                onClick={() => void copyPath(selected.path)}
                title="Copiar ruta"
                data-label="Copiar ruta"
              >
                <Copy size={13} />
                <span className="btn-label">{copied ? 'Copiada' : 'Ruta'}</span>
              </button>
            </div>
          )}
        </div>
      )}

      {!loading && entries.length === 0 && !error && (
        <p className="ws-files-note">Nada que mostrar aquí.</p>
      )}
    </div>
  )
}

/** workspaceStaysInside evita subir por encima de la raíz autorizada. */
function workspaceStaysInside(parent: string, current: string): boolean {
  if (!parent) return false
  const normalizedParent = parent.replace(/[\\/]+$/, '')
  const normalizedCurrent = current.replace(/[\\/]+$/, '')
  return normalizedCurrent.length > normalizedParent.length
    && normalizedCurrent.toLowerCase().startsWith(normalizedParent.toLowerCase())
}

/** Reexporta el puente para pruebas que lo necesiten sustituir. */
export const filesPanelBridge = workspaceBridge
