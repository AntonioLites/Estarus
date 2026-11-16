import { useEffect, useState } from 'react'
import { Lock } from 'lucide-react'
import { appBridge } from '../core/bridge'

type SandboxBridge = {
  GetSandboxState?: () => Promise<boolean>
  SetSandboxState?: (enabled: boolean) => Promise<void>
}

function bridge(): SandboxBridge | undefined {
  return appBridge<SandboxBridge>()
}

// Panel "Sandbox de terminal" en Ajustes → Tus datos. En «Solicitar
// aprobación» y «Aprobar por mí» el shell del agente corre con token
// restringido e integridad Baja: el propio Windows le niega escribir fuera
// de la carpeta de trabajo. En «Acceso completo» no se aplica (decisión
// explícita del usuario). Activado por defecto.
export default function SandboxPanel() {
  const [enabled, setEnabled] = useState<boolean | null>(null)
  const [message, setMessage] = useState<{ text: string; kind: 'ok' | 'error' } | null>(null)

  useEffect(() => {
    void bridge()?.GetSandboxState?.()
      .then((on) => setEnabled(Boolean(on)))
      .catch(() => setEnabled(null))
  }, [])

  const toggle = (next: boolean) => {
    setMessage(null)
    void bridge()?.SetSandboxState?.(next)
      .then(() => { setEnabled(next); setMessage({ text: next ? 'Sandbox activado.' : 'Sandbox desactivado.', kind: 'ok' }) })
      .catch((reason) => setMessage({ text: String(reason), kind: 'error' }))
  }

  return (
    <div className="update-panel">
      <div className="update-panel-copy">
        <span><Lock size={18} /></span>
        <div>
          <strong>Sandbox de terminal</strong>
          <small>Enjaula la terminal del agente: puede escribir dentro de la carpeta de trabajo, y Windows mismo le niega el resto del disco (perfil, sistema y demás unidades). En «Acceso completo» no se aplica. Recomendado: activado.</small>
        </div>
      </div>
      <div className="admin-role-row">
        <button
          type="button"
          className={`toggle-control${enabled ? ' on' : ''}`}
          role="switch"
          aria-checked={Boolean(enabled)}
          onClick={() => toggle(!enabled)}
        >
          <span />
        </button>
        <div>
          <strong>{enabled == null ? 'Cargando…' : enabled ? 'Encendido' : 'Apagado'}</strong>
          <small>{enabled ? 'La terminal del agente trabaja enjaulada.' : 'La terminal del agente corre sin jaula.'}</small>
        </div>
      </div>
      {message && <p className={message.kind === 'ok' ? 'settings-ok' : 'settings-error'}>{message.text}</p>}
    </div>
  )
}
