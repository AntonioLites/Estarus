import { useEffect, useState } from 'react'
import { DownloadCloud, X } from 'lucide-react'
import { relaunchApp } from '../core/updater'
import appIcon from '../assets/appicon.png'

type Phase = 'idle' | 'downloading' | 'installing' | 'error'

/**
 * Modal de actualización sobre el plugin oficial de Tauri. En modo `auto`
 * (update al abrir) arranca la descarga nada más montarse; en modo manual
 * espera al botón. Tras descargar e instalar, «Reiniciar ahora» relanza
 * Estarus ya actualizado.
 */
export default function UpdateModal({
  open,
  onClose,
  info,
  auto = false,
}: {
  open: boolean
  onClose: () => void
  info: {
    version: string
    notes: string
    apply: (onProgress: (percent: number) => void) => Promise<void>
  } | null
  auto?: boolean
}) {
  const [phase, setPhase] = useState<Phase>('idle')
  const [percent, setPercent] = useState(0)
  const [error, setError] = useState('')

  const apply = () => {
    if (!info) return
    setPhase('downloading')
    setPercent(0)
    setError('')
    info
      .apply((percent) => {
        setPhase('downloading')
        setPercent(percent)
      })
      .then(() => {
        setPhase('installing')
        setPercent(100)
      })
      .catch((reason) => {
        const message =
          (reason as { message?: string })?.message || String(reason || 'fallo desconocido')
        setError(message)
        setPhase('error')
      })
  }

  useEffect(() => {
    if (!open) return
    setPhase('idle')
    setPercent(0)
    setError('')
    // Modo auto (update al abrir): la descarga arranca sola.
    if (auto && info) apply()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  if (!open) return null

  const notes = (info?.notes || '')
    .split('\n')
    .map((line) => line.trim().replace(/^[-•*]\s*/, ''))
    .filter(Boolean)
  const latest = info?.version || ''

  const retry = () => {
    setError('')
    setPhase('idle')
    if (auto) apply()
  }

  return (
    <div
      className="native-modal-backdrop"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget && phase === 'idle' && !auto) onClose()
      }}
    >
      <div className="update-modal" role="dialog" aria-label="Actualización de Estarus">
        <button
          type="button"
          className="update-modal-close"
          onClick={onClose}
          aria-label="Cerrar"
          style={{ visibility: auto && phase !== 'idle' ? 'hidden' : 'visible' }}
        >
          <X size={16} />
        </button>
        <img src={appIcon} alt="" className="update-modal-logo" />
        <h2>Nueva actualización disponible</h2>
        <p className="update-modal-sub">Una versión nueva de Estarus está lista para instalarse.</p>
        {latest && <p className="update-modal-versions">v{latest}</p>}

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
            <button type="button" className="update-modal-install" onClick={apply}>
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
          </div>
        )}

        {phase === 'installing' && (
          <>
            <p className="update-modal-installing">
              Instalada ✓ — Estarus se reiniciará en un momento.
            </p>
            <button type="button" className="update-modal-install" onClick={() => void relaunchApp()}>
              Reiniciar ahora
            </button>
          </>
        )}

        {phase === 'error' && (
          <div className="update-modal-error">
            <p>{error}</p>
            <button type="button" className="update-modal-install" onClick={retry}>
              Reintentar
            </button>
            {!auto && (
              <button type="button" className="update-modal-later" onClick={onClose}>
                Cerrar
              </button>
            )}
          </div>
        )}
      </div>
    </div>
  )
}
