import { useCallback, useEffect, useMemo, useState } from 'react'
import {
  ArrowUp,
  CircleAlert,
  FileText,
  Folder,
  FolderInput,
  GitBranch,
  RefreshCw,
  Server,
} from 'lucide-react'
import {
  connectionBridge,
  connectionError,
  type RemoteGitStatusInfo,
  type RemoteListingInfo,
} from '../core/connections'
import { formatBytes, formatWhen } from '../core/workspace'
import type { RemoteHostSummary } from '../core/remote-workshop'

/**
 * Explorador del equipo remoto. Sirve para dos cosas: mirar archivos de una
 * máquina conectada (nada más conectarla) y fijar la carpeta donde el chat
 * echa a andar («Usar aquí»). Misma silueta que el panel local —barra arriba,
 * «dónde estoy», árbol— para que cambiar de equipo no cambie de costumbres.
 * Aquí solo se mira: tocar los archivos los toca la IA con ssh_run.
 */
export function RemoteFilesPanel({
  active = true,
  hosts,
  hostID,
  hostName,
  workshopDir,
  onUseHere,
}: {
  active?: boolean
  /** Máquinas conectadas para elegir qué equipo mirar. */
  hosts?: RemoteHostSummary[]
  /** Máquina por defecto (el taller del chat, si lo hay). */
  hostID: string
  hostName?: string
  /** Carpeta del taller («» si el chat aún no trabaja en la máquina). */
  workshopDir: string
  /** Fijar esta carpeta como taller del chat. */
  onUseHere?: (hostID: string, dir: string) => void
}) {
  const [browsingHost, setBrowsingHost] = useState(hostID)
  const [listing, setListing] = useState<RemoteListingInfo | null>(null)
  const [requested, setRequested] = useState('')
  const [history, setHistory] = useState<string[]>([])
  const [showHidden, setShowHidden] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')

  const connected = hosts ?? []

  // Cambiar de máquina (taller nuevo, selector) reinicia la navegación.
  useEffect(() => {
    setBrowsingHost(hostID)
  }, [hostID])

  const load = useCallback(async (host: string, path: string) => {
    if (!host) return
    setLoading(true)
    setError('')
    try {
      const next = await connectionBridge().ListRemoteDir?.(host, path)
      if (!next) {
        setError('El puente de conexiones no está disponible.')
      } else if (next.error) {
        setError(next.error)
      } else {
        setListing(next)
        setRequested(next.path)
      }
    } catch (err) {
      setError(connectionError(err, 'No se pudo leer la carpeta remota.'))
    }
    setLoading(false)
  }, [])

  // Al entrar (o al cambiar de máquina), la carpeta del taller o el home.
  useEffect(() => {
    if (!active || !browsingHost) return
    setHistory([])
    setListing(null)
    void load(browsingHost, workshopDir)
    // workshopDir fuera del array a propósito: fijar el taller desde esta misma
    // pestaña no debe reiniciar la navegación que el usuario estaba haciendo.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, browsingHost, load])

  const enter = (path: string, isDir: boolean) => {
    if (!isDir) return
    setHistory((current) => (requested ? [...current, requested] : current))
    void load(browsingHost, path)
  }

  const goUp = () => {
    if (!listing?.parent) return
    const previous = history[history.length - 1]
    setHistory((current) => current.slice(0, -1))
    void load(browsingHost, previous || listing.parent)
  }

  const switchHost = (id: string) => {
    if (!id || id === browsingHost) return
    setListing(null)
    setRequested('')
    setBrowsingHost(id)
    void load(id, '')
  }

  const entries = useMemo(() => {
    const all = listing?.entries ?? []
    const visible = showHidden ? all : all.filter((entry) => !entry.name.startsWith('.'))
    return [...visible.filter((entry) => entry.is_dir), ...visible.filter((entry) => !entry.is_dir)]
  }, [listing, showHidden])

  const here = listing?.path || ''
  const nameOf = (id: string) =>
    connected.find((host) => host.id === id)?.name ||
    (id === hostID ? hostName : '') ||
    id
  const isWorkshop =
    workshopDir !== '' && browsingHost === hostID && here !== '' && here === workshopDir

  return (
    <div className="ws-files">
      <div className="ws-files-bar">
        {connected.length > 1 ? (
          <div className="ws-where-wrap">
            <Server size={13} className="ws-where-ico" aria-hidden />
            <select
              className="ws-where"
              aria-label="Qué equipo mirar"
              value={browsingHost}
              onChange={(event) => switchHost(event.target.value)}
            >
              {connected.map((host) => (
                <option key={host.id} value={host.id}>
                  {host.name}
                </option>
              ))}
            </select>
          </div>
        ) : (
          <span className="ws-remote-tag" title={`${nameOf(browsingHost)} · por SSH`}>
            <Server size={13} />
            <span className="ws-remote-tag-name">{nameOf(browsingHost)}</span>
          </span>
        )}
        <button
          type="button"
          className="ws-icon-btn"
          onClick={goUp}
          disabled={!listing?.parent}
          title={listing?.parent ? `Subir a ${listing.parent}` : 'Ya estás en la raíz'}
          aria-label="Subir un nivel"
          data-label="Subir"
        >
          <ArrowUp size={14} />
        </button>
        <button
          type="button"
          className="ws-icon-btn"
          onClick={() => void load(browsingHost, requested)}
          disabled={loading}
          title="Actualizar"
          aria-label="Actualizar carpeta"
          data-label="Actualizar"
        >
          <RefreshCw size={14} className={loading ? 'ws-spin' : ''} />
        </button>
        {onUseHere && (
          <button
            type="button"
            className="ws-mini-btn ws-remote-pick"
            onClick={() => here && onUseHere(browsingHost, here)}
            disabled={!here || isWorkshop}
            title={isWorkshop ? 'El chat ya trabaja en esta carpeta' : `Que el chat trabaje en ${here || '…'}`}
            data-label="Usar aquí"
          >
            <FolderInput size={13} />
            <span className="btn-label">{isWorkshop ? 'Ya aquí' : 'Usar aquí'}</span>
          </button>
        )}
      </div>

      <p className="ws-here" title={here}>
        <span className="ws-here-path">{here || 'Conectando…'}</span>
        {listing && (
          <span className="ws-here-count">
            {listing.dirs} {listing.dirs === 1 ? 'carpeta' : 'carpetas'} · {listing.files} {listing.files === 1 ? 'archivo' : 'archivos'}
          </span>
        )}
      </p>

      {!workshopDir && here && (
        <p className="ws-files-note">
          El chat todavía no trabaja en {nameOf(browsingHost)} — «Usar aquí» lo pone a andar en esta carpeta.
        </p>
      )}
      {error && <p className="ws-files-note warn">{error}</p>}
      {listing?.truncated && !error && <p className="ws-files-note">Carpeta grande: se muestran los primeros {listing.entries.length}.</p>}

      <ul className="ws-tree" role="tree" aria-label="Contenido de la carpeta remota">
        {entries.map((entry) => (
          <li key={entry.path} role="none">
            <button
              type="button"
              role="treeitem"
              className={`ws-tree-row ${entry.is_dir ? 'is-dir' : ''}`}
              onClick={() => enter(entry.path, entry.is_dir)}
              title={entry.path}
            >
              <span className="ws-tree-ico">
                {entry.is_dir ? <Folder size={14} /> : <FileText size={14} />}
              </span>
              <span className="ws-tree-name">{entry.name}</span>
              <span className="ws-tree-meta">
                {!entry.is_dir && entry.size > 0 && <em>{formatBytes(entry.size)}</em>}
                {entry.modified_at && <i>{formatWhen(entry.modified_at)}</i>}
              </span>
            </button>
          </li>
        ))}
      </ul>

      {entries.length > 0 && (
        <div className="ws-files-foot">
          <label className="ws-check">
            <input type="checkbox" checked={showHidden} onChange={(event) => setShowHidden(event.target.checked)} />
            <span>Ver ocultos</span>
          </label>
        </div>
      )}

      {!loading && entries.length === 0 && !error && (
        <p className="ws-files-note">Nada que mostrar aquí.</p>
      )}
    </div>
  )
}

/**
 * «Cambios» cuando el chat trabaja en el equipo: un vistazo al git de allí
 * (rama y archivos tocados), leído por SSH. La acción sigue estando en los
 * comandos que lance la IA o en el propio equipo.
 */
export function RemoteChangesPanel({
  active = true,
  hostID,
  hostName,
  dir,
}: {
  active?: boolean
  hostID: string
  hostName: string
  dir: string
}) {
  const [status, setStatus] = useState<RemoteGitStatusInfo | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')

  const load = useCallback(async () => {
    setLoading(true)
    setError('')
    try {
      const next = await connectionBridge().GetRemoteGitStatus?.(hostID, dir)
      if (!next) setError('El puente de conexiones no está disponible.')
      else if (next.error) setError(next.error)
      else setStatus(next)
    } catch (err) {
      setError(connectionError(err, 'No se pudo leer el git remoto.'))
    }
    setLoading(false)
  }, [hostID, dir])

  useEffect(() => {
    if (!active) return
    void load()
  }, [active, load])

  return (
    <div className="ws-files">
      <div className="ws-files-bar">
        <span className="ws-remote-tag" title={`${hostName} · por SSH`}>
          <Server size={13} />
          <span className="ws-remote-tag-name">{hostName}</span>
        </span>
        <button
          type="button"
          className="ws-icon-btn"
          onClick={() => void load()}
          disabled={loading}
          title="Actualizar"
          aria-label="Actualizar cambios"
          data-label="Actualizar"
        >
          <RefreshCw size={14} className={loading ? 'ws-spin' : ''} />
        </button>
      </div>
      <p className="ws-here" title={dir}>
        <span className="ws-here-path">{dir || '…'}</span>
        {status?.is_repo && (
          <span className="ws-here-count">
            <GitBranch size={11} /> {status.branch || 'sin rama'}
          </span>
        )}
      </p>

      {error && (
        <p className="ws-files-note warn">
          <CircleAlert size={12} /> {error}
        </p>
      )}
      {!error && status && !status.is_repo && (
        <p className="ws-files-note">Esta carpeta no es un repositorio git.</p>
      )}
      {!error && status?.is_repo && status.clean && (
        <p className="ws-files-note">Todo en orden: sin cambios sin commitear.</p>
      )}

      {!error && status && status.entries.length > 0 && (
        <ul className="ws-tree" role="list" aria-label="Archivos cambiados en el equipo">
          {status.entries.map((line) => {
            const code = line.slice(0, 2).trim()
            const file = line.slice(3)
            return (
              <li key={line} role="listitem">
                <div className="ws-tree-row is-static" title={file}>
                  <span className="ws-tree-ico ws-remote-code">{code || '?'}</span>
                  <span className="ws-tree-name">{file}</span>
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
