import { useEffect, useState } from 'react'
import { ShieldCheck, FolderOpen } from 'lucide-react'
import { appBridge } from '../core/bridge'
import '../styles/settings-hooks.css'

export type HookRunRecord = {
  event: string
  matcher?: string
  outcome: string
  duration_ms: number
  stderr?: string
  context?: string
  at: string
}

export type HooksStatus = {
  enabled: boolean
  path: string
  per_event: Record<string, number>
  last_runs: HookRunRecord[]
}

type HooksBridge = {
  GetHooksStatus?: () => Promise<HooksStatus>
  SetHooksEnabled?: (enabled: boolean) => Promise<void>
  OpenHooksConfig?: () => Promise<void>
}

function bridge(): HooksBridge | undefined {
  return appBridge<HooksBridge>()
}

const OUTCOME_LABEL: Record<string, string> = {
  fired: 'Disparado',
  blocked: 'Bloqueado',
  timeout: 'Tiempo superado',
  error: 'Error',
}

// Panel "Hooks" en Ajustes → Privacidad. Los hooks son scriptes configurados en
// hooks.json que se disparan en eventos; el archivo se abre con el editor.
export default function HooksPanel() {
  const [status, setStatus] = useState<HooksStatus | null>(null)
  const [loading, setLoading] = useState(true)
  const [message, setMessage] = useState<{ text: string; kind: 'ok' | 'error' } | null>(null)

  const refresh = () => {
    void bridge()?.GetHooksStatus?.()
      .then((s) => { setStatus(s); setLoading(false) })
      .catch(() => { setLoading(false) })
  }

  useEffect(() => {
    refresh()
  }, [])

  const toggle = (next: boolean) => {
    setLoading(true)
    setMessage(null)
    void bridge()?.SetHooksEnabled?.(next)
      .then(() => { refresh(); setMessage({ text: next ? 'Hooks activados.' : 'Hooks desactivados.', kind: 'ok' }) })
      .catch((reason) => { setLoading(false); setMessage({ text: String(reason), kind: 'error' }) })
  }

  const eventTotal = Object.entries(status?.per_event || {}).reduce((acc, [, n]) => acc + n, 0)

  return (
    <div className="update-panel">
      <div className="update-panel-copy">
        <span><ShieldCheck size={18} /></span>
        <div>
          <strong>Automatismos por eventos (hooks)</strong>
          <small>Órdenes que se ejecutan solas cuando ocurre algo: antes o después de una acción de la IA, al pedir un permiso o al terminar. Se configuran en el archivo hooks.json; desactivados por defecto.</small>
        </div>
      </div>
      <div className="admin-role-row">
        <button
          type="button"
          className={`toggle-control${status?.enabled ? ' on' : ''}`}
          role="switch"
          aria-checked={Boolean(status?.enabled)}
          disabled={loading}
          onClick={() => toggle(!status?.enabled)}
        >
          <span />
        </button>
        <div>
          <strong>{status?.enabled ? 'Encendido' : 'Apagado'}</strong>
          <small>{status ? `${eventTotal} hooks en ${Object.keys(status.per_event).length} eventos` : 'Cargando…'}</small>
        </div>
      </div>
      {status && <p className="release-notes">Archivo: {status.path}</p>}
      {status && status.last_runs.length > 0 && (
        <div className="hooks-last-runs">
          <strong>Últimas ejecuciones</strong>
          <ul>
            {status.last_runs.slice(-6).reverse().map((run, i) => (
              <li key={i}>
                <span>{run.event}</span>
                <span className={`hooks-outcome ${run.outcome}`}>{OUTCOME_LABEL[run.outcome] || run.outcome}</span>
                <small>{run.duration_ms} ms{run.context ? ` · ${run.context}` : ''}{run.stderr ? ` · ${run.stderr}` : ''}</small>
              </li>
            ))}
          </ul>
        </div>
      )}
      {message && <p className={message.kind === 'ok' ? 'settings-ok' : 'settings-error'}>{message.text}</p>}
      <button className="check-update-button" type="button" onClick={() => void bridge()?.OpenHooksConfig?.()}>
        <FolderOpen size={16} /> Abrir hooks.json
      </button>
    </div>
  )
}
