import { useState } from 'react'
import { appBridge } from '../core/bridge'

// Pantalla de activación: la única puerta para un cliente nuevo. Pega su
// clave (la del correo de bienvenida) y Estarus configura solo el acceso a
// Estarus Control. Sin URL, sin API keys, sin ajustes.

export function ActivationGate({
  onActivated,
  onAdvanced,
}: {
  onActivated: () => void
  onAdvanced: () => void
}) {
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [okMsg, setOkMsg] = useState('')

  const activate = async () => {
    const trimmed = key.trim()
    if (!trimmed || busy) return
    setBusy(true)
    setError('')
    try {
      await appBridge<{ ActivateControl?: (key: string) => Promise<unknown> }>().ActivateControl?.(trimmed)
      setOkMsg('Conectado a Estarus Control. Preparando tu espacio…')
      setTimeout(onActivated, 700)
    } catch (reason) {
      setError(String(reason).replace(/^Error:\s*/i, ''))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="activation-gate">
      <div className="ag-card">
        <div className="ag-wordmark">Estarus</div>
        <div className="ag-sub">Control · Inteligencia local para tu empresa</div>
        <h2 className="ag-title">Activa tu copia</h2>
        <p className="ag-hint">Pega la clave de acceso que te enviamos por correo.</p>
        <input
          className="ag-input"
          type="text"
          value={key}
          placeholder="sk-spark-…"
          autoFocus
          spellCheck={false}
          onChange={(event) => setKey(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter') void activate()
          }}
        />
        <button type="button" className="ag-activate" onClick={() => void activate()} disabled={busy || !key.trim()}>
          {busy ? 'Activando…' : 'Activar'}
        </button>
        {error ? <p className="ag-error">{error}</p> : null}
        {okMsg ? <p className="ag-ok">{okMsg}</p> : null}
        <div className="ag-foot">
          <span>¿Problemas con tu clave? Responde al correo donde la recibiste.</span>
          <button type="button" className="ag-advanced" onClick={onAdvanced} title="Usar otro proveedor de IA o ajustar la conexión a mano">
            Configuración avanzada
          </button>
        </div>
      </div>
    </div>
  )
}
