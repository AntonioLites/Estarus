import { useEffect, useState } from 'react'
import { KeyRound, Plug, X } from 'lucide-react'
import { appBridge } from '../core/bridge'
import { notifyConnectionsChanged } from '../core/connections'
import { formatUserError } from '../core/workspaceShared'
import { appRuntime } from '../core/app-runtime'
import '../styles/hostkey-prompt.css'

type HostKeyPrompt = { id: string; host: string; port: number; key_type: string; fingerprint: string }

/**
 * Tarjeta TOFU global del host-key SSH (R72). El backend pregunta antes de
 * fiarse de un servidor nuevo y aguanta la respuesta cinco minutos, pero el
 * único suscriptor era el panel de conexiones — si estaba cerrado (o se
 * cambiaba de vista a mitad del handshake), la pregunta llegaba y se perdía
 * sin ninguna señal. Aquí se escucha siempre: cualquier vista, y al arrancar
 * se pregunta al backend por la pendiente, igual que hace la tarjeta del plan.
 */
export function HostKeyPromptModal() {
  const [prompt, setPrompt] = useState<HostKeyPrompt | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    const runtime = appRuntime()
    const off = runtime?.EventsOn?.('remote:host-key', (payload) => {
      const record = (payload || {}) as Record<string, unknown>
      const id = String(record.id || '')
      if (!id) return
      setError('')
      setBusy(false)
      setPrompt({
        id,
        host: String(record.host || ''),
        port: Number(record.port || 22),
        key_type: String(record.key_type || ''),
        fingerprint: String(record.fingerprint || ''),
      })
    })
    // Backfill: la tarjeta pudo llegar con la app recién iniciada o durante
    // un parpadeo del suscriptor. PendingRemoteHostKey dice si queda alguna.
    let alive = true
    void appBridge<{ PendingRemoteHostKey?: () => Promise<HostKeyPrompt | null> }>().PendingRemoteHostKey?.()
      .then((pending) => {
        if (!alive || !pending?.id) return
        setPrompt((current) => current ?? {
          id: String(pending.id),
          host: String(pending.host || ''),
          port: Number(pending.port || 22),
          key_type: String(pending.key_type || ''),
          fingerprint: String(pending.fingerprint || ''),
        })
      })
      .catch(() => undefined)
    return () => {
      alive = false
      off?.()
    }
  }, [])

  const resolve = (trust: boolean) => {
    const current = prompt
    if (!current || busy) return
    setBusy(true)
    setError('')
    // R81: la tarjeta se conserva hasta que el bridge responde. Antes se
    // retiraba antes de llamar y el error se engullía: si el bridge fallaba,
    // la tarjeta desaparecía sin aviso y el waiter del backend seguía vivo
    // hasta su timeout de cinco minutos a ciegas. Si falla, vuelve y avisa.
    void appBridge<{ ResolveRemoteHostKey?: (id: string, trust: boolean) => Promise<void> }>()
      .ResolveRemoteHostKey?.(current.id, trust)
      .then(() => {
        setPrompt(null)
        // Confiar cambia el known_hosts: los indicadores del lateral se
        // refrescan al momento (mismo aviso que usaba el panel).
        if (trust) notifyConnectionsChanged()
      })
      .catch((reason) => setError(formatUserError(reason)))
      .finally(() => setBusy(false))
  }

  if (!prompt) return null

  return (
    <div className="native-modal-backdrop" role="alertdialog" aria-label="Confirmar clave del servidor">
      <div className="hostkey-modal">
        <div className="hostkey-head">
          <KeyRound size={14} /> Servidor desconocido
        </div>
        <p className="hostkey-hint">
          Es la primera vez que conectas con <b>{prompt.host}:{prompt.port}</b>. Comprueba que esta huella coincide con la
          de tu servidor antes de confiar (como hace ssh el primer día).
        </p>
        <code className="hostkey-fingerprint">{prompt.key_type} · {prompt.fingerprint}</code>
        {error && <p className="hostkey-error">{error}</p>}
        <div className="hostkey-row">
          <button type="button" className="hostkey-primary" disabled={busy} onClick={() => void resolve(true)}>
            <Plug size={13} /> Confiar y conectar
          </button>
          <button type="button" className="hostkey-ghost" disabled={busy} onClick={() => void resolve(false)}>
            <X size={13} /> Rechazar
          </button>
        </div>
      </div>
    </div>
  )
}
