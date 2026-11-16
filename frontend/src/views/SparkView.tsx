import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  CircleAlert,
  KeyRound,
  Loader2,
  Monitor,
  Plug,
  Plus,
  Radar,
  Server,
  Sparkles,
  Terminal,
  Trash2,
  Unplug,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react'
import {
  connectionBridge,
  connectionError,
  fetchRemoteState,
  formatUptime,
  notifyConnectionsChanged,
  shortRemoteOS,
  type RemoteCommandOutcome,
  type RemoteHostInfo,
  type RemoteStateInfo,
} from '../core/connections'
import { permissionPill, useEditsEnabled } from '../core/connectionPerm'
import '../styles/connection-panel.css'

const QUICK_COMMANDS = [
  'uptime',
  'df -h',
  'free -h',
  'nvidia-smi',
  'docker ps',
  'ls -la ~',
  'uname -a',
  'tail -n 40 /var/log/syslog',
]

const emptyForm = { name: '', host: '', user: '', port: '22', keyPath: '' }

/** Cómo se llama a la máquina en una sola línea, sin repetir el usuario si no lo hay. */
function machineAddress(host: RemoteHostInfo): string {
  const where = `${host.host}:${host.port}`
  return host.user ? `${host.user}@${where}` : where
}

function machineState(host: RemoteHostInfo): { text: string; tone: string } {
  if (host.connected) return { text: 'conectada', tone: 'ok' }
  if (host.reachable) return { text: 'alcanzable', tone: 'ready' }
  if (host.last_error) return { text: 'no responde', tone: 'off' }
  return { text: 'sin conectar', tone: '' }
}

export default function SparkView() {
  const [state, setState] = useState<RemoteStateInfo | null>(null)
  const [busy, setBusy] = useState<string>('')
  const [notice, setNotice] = useState('')
  const [error, setError] = useState('')
  const [showForm, setShowForm] = useState(false)
  const [form, setForm] = useState(emptyForm)
  const [selectedHost, setSelectedHost] = useState('')
  const [command, setCommand] = useState('')
  const [result, setResult] = useState<RemoteCommandOutcome | null>(null)
  const [confirmForget, setConfirmForget] = useState('')
  const alive = useRef(true)

  const apply = useCallback((next: RemoteStateInfo | null) => {
    if (!alive.current || !next) return
    setState(next)
    setSelectedHost((current) => {
      if (current && next.hosts.some((host) => host.id === current)) return current
      const connected = next.hosts.find((host) => host.connected)
      return connected?.id ?? next.hosts[0]?.id ?? ''
    })
  }, [])

  const refresh = useCallback(async () => {
    apply(await fetchRemoteState())
  }, [apply])

  useEffect(() => {
    alive.current = true
    void refresh()
    const timer = window.setInterval(() => { void refresh() }, 15000)
    return () => {
      alive.current = false
      window.clearInterval(timer)
    }
  }, [refresh])

  const act = useCallback(async (action: string, task: () => Promise<unknown> | undefined) => {
    setBusy(action)
    setError('')
    try {
      await task()
      await refresh()
      notifyConnectionsChanged()
      setNotice('')
    } catch (err) {
      setError(connectionError(err, 'No se ha podido completar la acción'))
      await refresh()
    } finally {
      setBusy('')
    }
  }, [refresh])

  const addHost = async () => {
    const name = form.name.trim() || form.host.trim()
    if (!name || !form.host.trim()) {
      setError('Escribe al menos un nombre y una dirección (la IP del tailnet vale).')
      return
    }
    const port = Number.parseInt(form.port, 10)
    if (!Number.isFinite(port) || port <= 0 || port > 65535) {
      setError('El puerto debe estar entre 1 y 65535.')
      return
    }
    setBusy('add')
    setError('')
    try {
      const next = await connectionBridge().AddRemoteHost?.(name, form.host.trim(), form.user.trim(), port, form.keyPath.trim())
      if (next) apply(next)
      else await refresh()
      setForm(emptyForm)
      setShowForm(false)
      setNotice(`Equipo ${name} añadido. Si está en tu red, conéctalo y decide si la IA puede usarlo.`)
    } catch (err) {
      setError(connectionError(err, 'No se ha podido añadir el equipo'))
    } finally {
      setBusy('')
    }
  }

  const execute = async () => {
    const text = command.trim()
    if (!selectedHost || !text) return
    setBusy(`exec:${selectedHost}`)
    setError('')
    setResult(null)
    try {
      const outcome = await connectionBridge().RunRemoteCommand?.(selectedHost, text)
      if (outcome) setResult(outcome)
    } catch (err) {
      setError(connectionError(err, 'El comando no se ha podido ejecutar'))
    } finally {
      setBusy('')
    }
  }

  const tailscale = state?.tailscale
  const hosts = state?.hosts ?? []
  const active = useMemo(() => hosts.find((host) => host.id === selectedHost) ?? null, [hosts, selectedHost])
  const connectedHosts = hosts.filter((host) => host.connected)
  const forAI = hosts.filter((host) => host.ai_access)
  // «Modificación» apagado atenúa las pildoras de permiso (la IA solo mira).
  const editsOn = useEditsEnabled()

  return (
    <div className="connections-view cx-page">
      <header className="cx-page-head">
        <span className="cx-page-icon"><Server size={19} /></span>
        <div className="cx-page-title">
          <h1>Máquinas</h1>
          <p>Entra por SSH en tus equipos igual que desde el editor. Tú decides, uno a uno, si la IA puede trabajar en ellos.</p>
        </div>
        <div className="cx-page-actions">
          <span className={`cx-net ${tailscale?.running ? 'ok' : ''}`} title={tailscale?.message || 'Estado de Tailscale'}>
            {tailscale?.running ? <Wifi size={14} /> : <WifiOff size={14} />}
            {tailscale?.running ? (tailscale.self_name || 'Tailscale activo') : 'Tailscale no activo'}
          </span>
          <button type="button" className="cx-icon" onClick={() => void refresh()} title="Actualizar equipos" aria-label="Actualizar equipos">
            <Radar size={16} />
          </button>
          <button type="button" className="cx-primary" onClick={() => { setShowForm((value) => !value); setError('') }}>
            <Plus size={15} />
            Añadir equipo
          </button>
        </div>
      </header>

      {error && <p className="cx-error"><CircleAlert size={15} /> <span>{error}</span></p>}
      {notice && !error && <p className="cx-note">{notice}</p>}

      {showForm && (
        <div className="cx-form">
          <div className="cx-form-head">
            <Plus size={15} /> Equipo nuevo
            <button type="button" className="cx-ghost" onClick={() => { setShowForm(false); setForm(emptyForm) }}>Cancelar</button>
          </div>
          <div className="cx-row">
            <label>
              <span>Nombre</span>
              <input value={form.name} placeholder="Spark" onChange={(event) => setForm({ ...form, name: event.target.value })} />
            </label>
            <label>
              <span>Dirección</span>
              <input value={form.host} placeholder="100.120.239.48" onChange={(event) => setForm({ ...form, host: event.target.value })} />
            </label>
          </div>
          <div className="cx-row">
            <label>
              <span>Usuario</span>
              <input value={form.user} placeholder="estarus" onChange={(event) => setForm({ ...form, user: event.target.value })} />
            </label>
            <label className="cx-narrow">
              <span>Puerto</span>
              <input value={form.port} inputMode="numeric" onChange={(event) => setForm({ ...form, port: event.target.value })} />
            </label>
            <label>
              <span>Clave privada (opcional)</span>
              <input value={form.keyPath} placeholder="C:\\Users\\tu\\.ssh\\id_ed25519" onChange={(event) => setForm({ ...form, keyPath: event.target.value })} />
            </label>
          </div>
          <div className="cx-actions-row">
            <button type="button" className="cx-primary" onClick={() => void addHost()} disabled={busy === 'add'}>
              {busy === 'add' ? <Loader2 size={15} className="cx-spin" /> : <Plus size={15} />}
              Guardar equipo
            </button>
          </div>
          <p className="cx-hint">
            Si dejas la clave vacía se usa tu <code>~/.ssh/config</code> y tu agente SSH. Los equipos escritos aquí mandan sobre los del config.
          </p>
        </div>
      )}

      <div className="cx-cols">
        <section className="cx-card" aria-label="Tus equipos">
          <div className="cx-card-head">
            <h2>Tus equipos</h2>
            <span className="cx-count">{hosts.length}</span>
            {forAI.length > 0 && (
              <span className="cx-count ai cx-count-right" title="Máquinas que la IA puede usar">
                <Sparkles size={11} /> {forAI.length} para la IA
              </span>
            )}
          </div>

          {hosts.length === 0 ? (
            <div className="cx-empty">
              <Server size={22} />
              <p>
                Todavía no hay equipos. Pulsa «Añadir equipo» con la IP del tailnet del Spark, o declara un <code>Host</code> en tu <code>~/.ssh/config</code>.
              </p>
            </div>
          ) : (
            <ul className="cx-list">
              {hosts.map((host) => {
                const pending = busy === `connect:${host.id}` || busy === `disconnect:${host.id}` || busy === `probe:${host.id}` || busy === `ia:${host.id}`
                const state = machineState(host)
                // Un solo boton por fila (Conectar/Parar): el permiso de la IA
                // es pildora de estado clicable, no un segundo boton.
                const perm = permissionPill(host.ai_access, host.connected, editsOn)
                return (
                  <li key={host.id} className={`cx-item ${host.connected ? 'is-on' : ''}`}>
                    <button
                      type="button"
                      className="cx-avatar"
                      title={`Trabajar en ${host.name}`}
                      onClick={() => setSelectedHost(host.id)}
                    >
                      {host.connected ? shortRemoteOS(host.remote_os).slice(0, 1).toUpperCase() || <Monitor size={16} /> : <Monitor size={16} />}
                    </button>
                    <span className="cx-id">
                      <strong>{host.name}</strong>
                      <small title={machineAddress(host)}>{machineAddress(host)}</small>
                      <span className="cx-row-line">
                        <span className={`cx-state ${state.tone}`}>
                          {state.text}
                          {host.connected && host.uptime_seconds > 0 ? ` · ${formatUptime(host.uptime_seconds)}` : ''}
                          {!host.connected && host.reachable && host.latency_ms > 0 ? ` · ${host.latency_ms} ms` : ''}
                        </span>
                        {perm.visible && (
                          <button
                            type="button"
                            className={`cx-perm ${perm.on ? 'on' : ''} ${perm.muted ? 'muted' : ''}`}
                            aria-label={perm.label}
                            aria-pressed={perm.on}
                            title={perm.title}
                            disabled={pending}
                            onClick={() => void act(`ia:${host.id}`, () => connectionBridge().SetRemoteAIAccess?.(host.id, !host.ai_access))}
                          >
                            <Sparkles size={11} /> {perm.label}
                          </button>
                        )}
                      </span>
                    </span>
                    <span className="cx-row-actions">
                      {host.connected ? (
                        <button type="button" className="cx-ghost" disabled={pending} onClick={() => void act(`disconnect:${host.id}`, () => connectionBridge().DisconnectRemote?.(host.id))}>
                          {pending ? <Loader2 size={14} className="cx-spin" /> : <Unplug size={14} />}
                          Parar
                        </button>
                      ) : (
                        <button type="button" className="cx-primary" disabled={pending} onClick={() => void act(`connect:${host.id}`, () => connectionBridge().ConnectRemote?.(host.id))}>
                          {pending ? <Loader2 size={14} className="cx-spin" /> : <Plug size={14} />}
                          Conectar
                        </button>
                      )}
                      {host.source === 'manual' && (
                        confirmForget === host.id ? (
                          <button
                            type="button"
                            className="cx-danger"
                            disabled={pending}
                            onClick={() => void act(`remove:${host.id}`, () => connectionBridge().RemoveRemoteHost?.(host.id).then(() => setConfirmForget('')))}
                          >
                            <Trash2 size={13} /> Confirmar
                          </button>
                        ) : (
                          <button type="button" className="cx-icon" aria-label={`Quitar ${host.name}`} title="Quitar de la lista" onClick={() => setConfirmForget(host.id)}>
                            <Trash2 size={14} />
                          </button>
                        )
                      )}
                    </span>
                    {!host.connected && host.last_error && (
                      <p className="cx-facts"><span title={host.last_error}>{host.last_error}</span></p>
                    )}
                    {host.connected && (
                      <p className="cx-facts">
                        <span title={host.remote_hostname}><code>{host.remote_hostname || '—'}</code></span>
                        <span title={host.remote_home}>{host.remote_home || '—'}</span>
                        {host.source === 'manual' && <span>a mano</span>}
                      </p>
                    )}
                    {!host.key_exists && host.key_path && (
                      <p className="cx-facts"><span title={host.key_path}><KeyRound size={11} /> clave no encontrada</span></p>
                    )}
                  </li>
                )
              })}
            </ul>
          )}
          {hosts.length > 0 && (
            <p className="cx-hint" style={{ marginTop: 10 }}>
              La primera vez que conectes se acepta la clave del equipo (tofu) y queda guardada en <code>{state?.known_hosts_path ?? 'known_hosts'}</code>.
            </p>
          )}
        </section>

        <section className="cx-card" aria-label="Terminal remota">
          <div className="cx-card-head">
            <h2><Terminal size={15} /> Comandos</h2>
            <span className={`cx-count cx-count-right ${active?.connected ? 'ai' : ''}`}>
              {active?.connected ? active.name : 'sin conexión'}
            </span>
          </div>

          <textarea
            className="cx-term"
            value={command}
            rows={3}
            spellCheck={false}
            placeholder={active?.connected ? 'ls -la ~' : 'Conecta un equipo de la izquierda para escribir aquí'}
            onChange={(event) => setCommand(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
                event.preventDefault()
                void execute()
              }
            }}
          />

          <div className="cx-chips" aria-label="Comandos rápidos">
            {QUICK_COMMANDS.map((item) => (
              <button key={item} type="button" className="cx-chip" disabled={!active?.connected} onClick={() => setCommand(item)}>
                {item}
              </button>
            ))}
          </div>

          <div className="cx-actions-row" style={{ marginTop: 10 }}>
            <button
              type="button"
              className="cx-primary"
              onClick={() => void execute()}
              disabled={!active?.connected || !command.trim() || busy === `exec:${selectedHost}`}
            >
              {busy === `exec:${selectedHost}` ? <Loader2 size={15} className="cx-spin" /> : <Terminal size={15} />}
              Ejecutar en {active?.connected ? active.name : 'la máquina'}
            </button>
            {command && (
              <button type="button" className="cx-ghost" onClick={() => { setCommand(''); setResult(null) }}>
                <X size={14} /> Limpiar
              </button>
            )}
            <span className="cx-hint">Ctrl + Enter</span>
          </div>

          {result && (
            <div className={`cx-out ${result.ok ? '' : 'fail'}`}>
              <div className="cx-out-head">
                <code>{result.command}</code>
                <span>{result.ok ? 'exit 0' : `exit ${result.exit_code}`} · {result.duration_ms} ms</span>
              </div>
              <pre>{result.stdout || (result.ok ? '(sin salida)' : '')}</pre>
              {result.stderr && <pre className="err">{result.stderr}</pre>}
              {result.error && <pre className="err">{result.error}</pre>}
            </div>
          )}

          {!result && connectedHosts.length === 0 && (
            <p className="cx-hint" style={{ marginTop: 10 }}>
              Cuando una máquina esté conectada, aquí puedes mirar el disco, el GPU o los contenedores sin salir de Estarus.
            </p>
          )}
        </section>
      </div>
    </div>
  )
}
