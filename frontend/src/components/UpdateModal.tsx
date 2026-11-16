import { useEffect, useState } from 'react'
import { DownloadCloud, X } from 'lucide-react'
// P4.5: mismo acceso que el resto de la app (appBridge), no bindings directas —
// antes había dos vías paralelas al canal de updates que podían divergir.
import { appBridge } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'

type UpdateBridge = {
  CheckForUpdates?: () => Promise<UpdateStatusFull>
  DownloadAndInstallUpdate?: () => Promise<void>
  CancelUpdateDownload?: () => Promise<boolean>
  RestartEstarus?: () => Promise<void>
}

const updateBridge = () => appBridge<UpdateBridge>()
import appIcon from '../assets/appicon.png'

type UpdateStatusFull = {
  current_version?: string
  latest_version?: string
  available?: boolean
  notes?: string
  message?: string
}

type Phase = 'idle' | 'downloading' | 'installing' | 'error'

/**
 * Modal de actualización: aparece al pulsar el aviso de la píldora cuando hay
 * una versión nueva. Descarga el instalador del canal configurado (Ajustes →
 * Conexiones), verifica el SHA-256 y lanza el instalador — el backend emite
 * `app:update` con el progreso y cierra Estarus solo cuando toca.
 */
export default function UpdateModal({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [status, setStatus] = useState<UpdateStatusFull | null>(null)
  const [phase, setPhase] = useState<Phase>('idle')
  const [percent, setPercent] = useState(0)
  const [error, setError] = useState('')

  useEffect(() => {
    if (!open) return
    setPhase('idle')
    setPercent(0)
    setError('')
    updateBridge()?.CheckForUpdates?.()
      .then((result) => setStatus(result))
      .catch(() => setStatus(null))
  }, [open])

  useEffect(() => {
    if (!open) return
    const off = wailsRuntime().EventsOn?.('app:update', (payload?: { stage?: string; percent?: number }) => {
      if (!payload) return
      if (payload.stage === 'download') {
        setPhase('downloading')
        setPercent(Math.round(payload.percent ?? 0))
      }
      if (payload.stage === 'verified') {
        setPhase('installing')
        setPercent(100)
      }
    })
    return () => { off?.() }
  }, [open])

  if (!open) return null

  const notes = (status?.notes || '')
    .split('\n')
    .map((line) => line.trim().replace(/^[-•*]\s*/, ''))
    .filter(Boolean)
  const current = status?.current_version || ''
  const latest = status?.latest_version || ''

  const install = () => {
    setPhase('downloading')
    setPercent(0)
    setError('')
    updateBridge()?.DownloadAndInstallUpdate?.().catch((reason) => {
      const message = (reason as { message?: string })?.message || String(reason || 'fallo desconocido')
      setError(message)
      setPhase('error')
    })
  }

  // R71: la descarga tiene botones de salida. Cancelar aborta el backend
  // (ranura cancelable); si el instalador quedó lanzado pero la app no
  // cerró sola, «Reiniciar ahora» cierra para que instale.
  const cancelInstall = async () => {
    try {
      await updateBridge()?.CancelUpdateDownload?.()
      setError('Descarga cancelada.')
      setPhase('error')
    } catch (reason) {
      const message = (reason as { message?: string })?.message || String(reason || 'fallo desconocido')
      setError(message)
      setPhase('error')
    }
  }

  const restartNow = () => {
    void updateBridge()?.RestartEstarus?.()
  }

  return (
    <div
      className="native-modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && phase === 'idle') onClose()
      }}
    >
      <div className="update-modal" role="dialog" aria-label="Actualización de Estarus">
        <button type="button" className="update-modal-close" onClick={onClose} aria-label="Cerrar">
          <X size={16} />
        </button>
        <img src={appIcon} alt="" className="update-modal-logo" />
        <h2>Nueva actualización disponible</h2>
        <p className="update-modal-sub">Una versión nueva de Estarus está lista para instalarse.</p>
        {current && latest && (
          <p className="update-modal-versions">
            v{current} → v{latest}
          </p>
        )}

        {phase === 'idle' && (
          <>
            {notes.length > 0 && (
              <div className="update-modal-notes">
                <span className="update-modal-eyebrow">En esta actualización</span>
                <ul>
                  {notes.map((line, index) => (
                    <li key={index}>{line}</li>
                  ))}
                </ul>
              </div>
            )}
            <button type="button" className="update-modal-install" onClick={install}>
              <DownloadCloud size={16} /> Actualizar ahora
            </button>
            <button type="button" className="update-modal-later" onClick={onClose}>
              Más tarde
            </button>
          </>
        )}

        {phase === 'downloading' && (
          <div className="update-modal-progress">
            <div className="update-modal-bar">
              <i style={{ width: `${percent}%` }} />
            </div>
            <span>Descargando… {percent} %</span>
            {/* R71: la descarga puede cancelarse sin cerrar la app. */}
            <button type="button" className="update-modal-later" onClick={() => void cancelInstall()}>
              Cancelar descarga
            </button>
          </div>
        )}

        {phase === 'installing' && (
          <>
            <p className="update-modal-installing">Verificado ✓ — instalando: Estarus se cerrará solo en un momento.</p>
            {/* R71: si el cierre automático no llega (UAC, ventana escondida),
                esta es la salida explícita. */}
            <button type="button" className="update-modal-install" onClick={restartNow}>
              Reiniciar ahora
            </button>
          </>
        )}

        {phase === 'error' && (
          <div className="update-modal-error">
            <p>{error}</p>
            <button type="button" className="update-modal-install" onClick={install}>
              Reintentar
            </button>
          </div>
        )}
      </div>
    </div>
  )
}
