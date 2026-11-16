import { appBridge } from '../core/bridge'
import { Component, useCallback, useEffect, useState, type ReactNode } from 'react'
import {
  AlertTriangle,
  LoaderCircle,
  Plus,
  Power,
  Radio,
  RefreshCw,
  Server,
  Shield,
  Square,
  Users,
} from 'lucide-react'

type Seat = {
  id: string
  name: string
  email: string
  role: string
  profile_id: string
  token_limit: number
  tokens_used: number
  expires_at: string
  stopped: boolean
  seat_token: string
  notes: string
  features: string[]
}

type WorkerModel = {
  id: string
  path: string
  size_bytes: number
  loaded: boolean
}

type Worker = {
  id: string
  name: string
  base_url: string
  model_id: string
  display_name: string
  enabled: boolean
  online: boolean
  last_seen: string
  note: string
  desired_model: string
  models: WorkerModel[]
  api_key?: string
  has_api_key?: boolean
  /** P3.2: las dos las pone el worker en el heartbeat, no la UI. */
  worker_version?: string
  worker_update?: string
}

type Profile = {
  id: string
  name: string
  worker_id: string
  model_id: string
  display_name: string
}

type SparkConnectionProfile = {
  id: string
  name: string
  base_url: string
  model_id: string
  display_name: string
  has_api_key: boolean
  key_hint: string
  email?: string
  active: boolean
}

type Plane = {
  hosting: boolean
  listen_addr: string
  public_url: string
  global_stop: boolean
  admin_token?: string
  seats: Seat[]
  workers: Worker[]
  profiles: Profile[]
  message: string
  seat_count: number
  worker_online: number
}

type Tab = 'estado' | 'asientos' | 'flota'

type Bridge = {
  GetCentralitaPlane?: () => Promise<Plane>
  StartCentralitaHost?: () => Promise<Plane>
  StopCentralitaHost?: () => Promise<Plane>
  SetCentralitaGlobalStop?: (stopped: boolean) => Promise<Plane>
  UpsertCentralitaSeat?: (seat: Seat) => Promise<Plane>
  DeleteCentralitaSeat?: (seatID: string) => Promise<Plane>
  ResetCentralitaSeatTokens?: (seatID: string) => Promise<Plane>
  RotateCentralitaSeatToken?: (seatID: string) => Promise<Plane>
  UpsertCentralitaWorker?: (worker: Worker) => Promise<Plane>
  DeleteCentralitaWorker?: (workerID: string) => Promise<Plane>
  UpsertCentralitaProfile?: (profile: Profile) => Promise<Plane>
  DeleteCentralitaProfile?: (profileID: string) => Promise<Plane>
  ProbeCentralitaWorkers?: () => Promise<Plane>
  SetCentralitaWorkerDesiredModel?: (workerID: string, modelID: string) => Promise<Plane>
  SetCentralitaListenAddr?: (addr: string) => Promise<Plane>
  GetCentralitaState?: () => Promise<{ spark_profiles?: SparkConnectionProfile[]; active_profile_id?: string }>
  SelectCentralitaSparkProfile?: (profileID: string) => Promise<{ spark_profiles?: SparkConnectionProfile[] }>
  DeleteCentralitaSparkProfile?: (profileID: string) => Promise<{ spark_profiles?: SparkConnectionProfile[] }>
  GetAccountState?: () => Promise<{ role: string; can_use_local_engines: boolean }>
}

const bridge = () => appBridge<Bridge>()

const TOOL_FEATURES: { id: string; label: string }[] = [
  { id: 'leads', label: 'Mapa de leads' },
  { id: 'video', label: 'Estudio de vídeo' },
  { id: 'empleo', label: 'Empleo' },
  { id: 'usage', label: 'Uso' },
  { id: 'monitor', label: 'Mesa de Pruebas' },
  { id: 'agent_tools', label: 'Herramientas del agente' },
]

const emptySeat = (): Seat => ({
  id: '',
  name: '',
  email: '',
  role: 'user',
  profile_id: '',
  token_limit: 0,
  tokens_used: 0,
  expires_at: '',
  stopped: false,
  seat_token: '',
  notes: '',
  features: ['chat'],
})

const emptyWorker = (): Worker => ({
  id: '',
  name: '',
  base_url: 'http://100.120.239.48:8888/v1',
  model_id: 'nvidia/Qwen3.6-27B-NVFP4',
  display_name: '',
  enabled: true,
  online: false,
  last_seen: '',
  note: '',
  desired_model: '',
  models: [],
  api_key: '',
  has_api_key: false,
})

function asArray<T>(value: unknown): T[] {
  return Array.isArray(value) ? (value as T[]) : []
}

function formatBytes(value: number) {
  if (!Number.isFinite(value) || value <= 0) return ''
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let size = value
  let idx = 0
  while (size >= 1024 && idx < units.length - 1) {
    size /= 1024
    idx += 1
  }
  return `${size.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`
}

function normalizePlane(raw: unknown): Plane {
  const value = (raw && typeof raw === 'object' ? raw : {}) as Partial<Plane>
  const seats = asArray<Seat>(value.seats).map((seat) => ({
    ...emptySeat(),
    ...seat,
    token_limit: Number(seat.token_limit) || 0,
    tokens_used: Number(seat.tokens_used) || 0,
    stopped: Boolean(seat.stopped),
    features: asArray<string>(seat.features).length ? asArray<string>(seat.features) : ['chat'],
  }))
  const workers = asArray<Worker>(value.workers).map((worker) => ({
    ...emptyWorker(),
    ...worker,
    enabled: worker.enabled !== false,
    online: Boolean(worker.online),
    desired_model: String(worker.desired_model || ''),
    api_key: '',
    has_api_key: Boolean(worker.has_api_key),
    models: asArray<WorkerModel>(worker.models).map((model) => ({
      id: String(model.id || ''),
      path: String(model.path || ''),
      size_bytes: Number(model.size_bytes) || 0,
      loaded: Boolean(model.loaded),
    })),
  }))
  const profiles = asArray<Profile>(value.profiles).map((profile) => ({
    id: String(profile.id || ''),
    name: String(profile.name || ''),
    worker_id: String(profile.worker_id || ''),
    model_id: String(profile.model_id || ''),
    display_name: String(profile.display_name || ''),
  }))
  return {
    hosting: Boolean(value.hosting),
    listen_addr: String(value.listen_addr || ''),
    public_url: String(value.public_url || ''),
    global_stop: Boolean(value.global_stop),
    admin_token: String(value.admin_token || ''),
    seats,
    workers,
    profiles,
    message: String(value.message || ''),
    seat_count: Number.isFinite(Number(value.seat_count)) ? Number(value.seat_count) : seats.length,
    worker_online: Number.isFinite(Number(value.worker_online))
      ? Number(value.worker_online)
      : workers.filter((w) => w.online && w.enabled).length,
  }
}

class CentralitaErrorBoundary extends Component<{ children: ReactNode }, { error: string }> {
  state = { error: '' }

  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error.message : String(error) }
  }

  render() {
    if (this.state.error) {
      return (
        <div className="centralita-view">
          <header className="page-hero">
            <span className="page-icon"><Radio size={27} /></span>
            <div>
              <span>Control plane</span>
              <h1>Centralita</h1>
              <p>No se pudo renderizar la consola. Reinicia Estarus o vuelve a Herramientas.</p>
            </div>
          </header>
          <p className="centralita-error" role="alert">{this.state.error}</p>
        </div>
      )
    }
    return this.props.children
  }
}

function CentralitaViewInner() {
  const [tab, setTab] = useState<Tab>('estado')
  const [plane, setPlane] = useState<Plane | null>(null)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [loading, setLoading] = useState(true)
  const [denied, setDenied] = useState(false)
  // P2.3: un asiento con el feature `centralita` ve el panel en modo lectura
  // (el backend ya le devuelve el snapshot sin secretos). La gestión sigue
  // siendo admin-only en los dos lados: aquí se ocultan las acciones, en el
  // backend todos los métodos de escritura empiezan por requirePlaneAdmin.
  const [readOnly, setReadOnly] = useState(false)
  const [draftSeat, setDraftSeat] = useState<Seat>(emptySeat())
  const [draftWorker, setDraftWorker] = useState<Worker>(emptyWorker())
  const [listenDraft, setListenDraft] = useState('127.0.0.1:39300')
  const [sparkProfiles, setSparkProfiles] = useState<SparkConnectionProfile[]>([])

  const applyPlane = useCallback((raw: unknown) => {
    const next = normalizePlane(raw)
    setPlane(next)
    if (next.listen_addr) setListenDraft(next.listen_addr)
  }, [])

  const refreshSparkProfiles = useCallback(async () => {
    try {
      const state = await bridge()?.GetCentralitaState?.()
      setSparkProfiles(state?.spark_profiles || [])
    } catch {
      /* ignore */
    }
  }, [])

  const refresh = useCallback(async () => {
    const api = bridge()
    if (!api?.GetCentralitaPlane) {
      setError('No se pudo conectar con el servicio interno de Estarus. Cierra la aplicación y vuelve a abrirla; si sigue sin funcionar, avisa con una captura de este mensaje.')
      setLoading(false)
      return
    }
    try {
      const account = await api.GetAccountState?.()
      setReadOnly(Boolean(account && account.role !== 'admin'))
      setDenied(false)
      const next = await api.GetCentralitaPlane()
      applyPlane(next)
      await refreshSparkProfiles()
      setError('')
    } catch (reason) {
      const msg = String(reason)
      // Sin el feature concedido, GetCentralitaPlane devuelve el error del
      // peaje (o el antiguo de administración): la vista es de acceso negado.
      if (msg.toLowerCase().includes('administrador') || msg.toLowerCase().includes('activado')) setDenied(true)
      setError(msg)
    } finally {
      setLoading(false)
    }
  }, [applyPlane, refreshSparkProfiles])

  useEffect(() => {
    void refresh()
    const id = window.setInterval(() => { void refresh() }, 12000)
    return () => window.clearInterval(id)
  }, [refresh])

  const run = async (action: () => Promise<unknown> | undefined) => {
    setBusy(true)
    setError('')
    try {
      const next = await action()
      if (next) applyPlane(next)
    } catch (reason) {
      setError(String(reason))
    } finally {
      setBusy(false)
    }
  }

  if (denied) {
    return (
      <div className="centralita-view">
        <header className="page-hero">
          <span className="page-icon"><Shield size={27} /></span>
          <div>
            <span>Centralita</span>
            <h1>Acceso restringido</h1>
            <p>Esta consola solo está disponible para administradores de Estarus.</p>
          </div>
        </header>
      </div>
    )
  }

  const seats = plane?.seats ?? []
  const workers = plane?.workers ?? []
  const profiles = plane?.profiles ?? []

  return (
    <div className="centralita-view">
      <header className="page-hero">
        <span className="page-icon"><Radio size={27} /></span>
        <div>
          <span>Control plane</span>
          <h1>Centralita</h1>
          <p>{plane?.message || 'Gestiona asientos, workers y paradas de emergencia.'}</p>
        </div>
      </header>

      <div className="centralita-toolbar">
        <div className="centralita-tabs" role="tablist">
          <button type="button" className={tab === 'estado' ? 'active' : ''} onClick={() => setTab('estado')}>Estado</button>
          {!readOnly && <button type="button" className={tab === 'asientos' ? 'active' : ''} onClick={() => setTab('asientos')}>Asientos</button>}
          {!readOnly && <button type="button" className={tab === 'flota' ? 'active' : ''} onClick={() => setTab('flota')}>Flota</button>}
        </div>
        {!readOnly && (
        <div className="centralita-actions">
          <button type="button" disabled={busy} onClick={() => void refresh()}>
            <RefreshCw size={14} /> Actualizar
          </button>
          {plane?.hosting ? (
            <button type="button" className="danger" disabled={busy} onClick={() => void run(() => bridge()?.StopCentralitaHost?.())}>
              <Square size={14} /> Parar host
            </button>
          ) : (
            <button type="button" className="primary" disabled={busy} onClick={() => void run(() => bridge()?.StartCentralitaHost?.())}>
              <Power size={14} /> Arrancar host
            </button>
          )}
          <button
            type="button"
            className={plane?.global_stop ? 'primary' : 'danger'}
            disabled={busy}
            onClick={() => void run(() => bridge()?.SetCentralitaGlobalStop?.(!plane?.global_stop))}
          >
            <AlertTriangle size={14} />
            {plane?.global_stop ? 'Quitar stop global' : 'Stop global'}
          </button>
        </div>
        )}
      </div>

      {error && <p className="centralita-error">{error}</p>}
      {(busy || loading) && (
        <p className="centralita-busy"><LoaderCircle className="spin" size={14} /> {loading ? 'Cargando…' : 'Trabajando…'}</p>
      )}

      {tab === 'estado' && (
        <>
          <div className="centralita-grid">
            <article>
              <strong>Host</strong>
              <p>{plane?.hosting ? 'En marcha' : 'Detenido'}</p>
              <small>{plane?.public_url || '—'}</small>
            </article>
            <article>
              <strong>Asientos</strong>
              <p>{plane?.seat_count ?? seats.length}</p>
              <small>Clientes / usuarios gestionados</small>
            </article>
            <article>
              <strong>Workers privados</strong>
              <p>{plane?.worker_online ?? 0}</p>
              <small>de {workers.length} registrados</small>
            </article>
            <article className={plane?.global_stop ? 'warn' : ''}>
              <strong>Emergencia</strong>
              <p>{plane?.global_stop ? 'STOP GLOBAL' : 'Normal'}</p>
              <small>Corta toda la inferencia al instante</small>
            </article>
          </div>
          {plane && !readOnly && (
            <section className="centralita-form centralita-setup-card">
              <header>
                <h2>Conectar un Spark</h2>
              </header>
              <p className="centralita-hint">
                Para que el Spark (otra máquina) llegue a esta Centralita, escucha en <code>0.0.0.0:39300</code> (no solo 127.0.0.1) y abre el puerto en el firewall de Windows. Guía: <code>docs/tecnico/SPARK.md</code>.
              </p>
              <label>Escucha del host
                <input value={listenDraft} onChange={(e) => setListenDraft(e.target.value)} placeholder="0.0.0.0:39300" disabled={busy || Boolean(plane.hosting)} />
              </label>
              <div className="form-actions">
                <button
                  type="button"
                  disabled={busy || Boolean(plane.hosting) || !listenDraft.trim()}
                  onClick={() => void run(() => bridge()?.SetCentralitaListenAddr?.(listenDraft.trim()))}
                >
                  Guardar escucha
                </button>
              </div>
              {plane.admin_token && (
                <>
                  <small>Admin token (worker Spark → ESTARUS_ADMIN_TOKEN)</small>
                  <small className="mono">{plane.admin_token}</small>
                </>
              )}
              <small className="mono">URL pública: {plane.public_url || '—'}</small>
            </section>
          )}
          {!readOnly && (
          <section className="centralita-form">
            <header>
              <h2>Cuentas Spark (API keys)</h2>
            </header>
            <p className="centralita-hint">
              Perfiles guardados al conectar desde el Hub. Cada key distinta es una cuenta; puedes activar o eliminar.
            </p>
            <div className="centralita-list spark-account-list">
              {sparkProfiles.map((profile) => (
                <article key={profile.id} className={profile.active ? 'active-profile' : ''}>
                  <div>
                    <strong>{profile.name || 'Cuenta Spark'}</strong>
                    <small>
                      {profile.key_hint || (profile.has_api_key ? 'key' : 'sin key')}
                      {profile.email ? ` · ${profile.email}` : ''}
                      {profile.model_id ? ` · ${profile.model_id}` : ''}
                      {profile.active ? ' · activa' : ''}
                    </small>
                    <small className="mono">{profile.base_url || '—'}</small>
                  </div>
                  <div className="row-actions">
                    <button
                      type="button"
                      disabled={busy || profile.active}
                      onClick={() => void run(async () => {
                        await bridge()?.SelectCentralitaSparkProfile?.(profile.id)
                        await refreshSparkProfiles()
                        return plane
                      })}
                    >
                      Usar
                    </button>
                    <button
                      type="button"
                      className="danger"
                      disabled={busy}
                      onClick={() => {
                        if (!window.confirm(`¿Eliminar «${profile.name}»?`)) return
                        void run(async () => {
                          await bridge()?.DeleteCentralitaSparkProfile?.(profile.id)
                          await refreshSparkProfiles()
                          return plane
                        })
                      }}
                    >
                      Eliminar
                    </button>
                  </div>
                </article>
              ))}
              {!sparkProfiles.length && <p className="empty-group">Aún no hay cuentas. Guarda una URL + API key en el Hub → Conectar IA.</p>}
            </div>
          </section>
          )}
        </>
      )}

      {!readOnly && tab === 'asientos' && (
        <div className="centralita-split">
          <section>
            <header>
              <Users size={16} />
              <h2>Asientos</h2>
            </header>
            <div className="centralita-list">
              {seats.map((seat) => (
                <article key={seat.id || seat.seat_token || seat.name} className={seat.stopped ? 'stopped' : ''}>
                  <div>
                    <strong>{seat.name || 'Sin nombre'}</strong>
                    <small>{seat.email || 'sin email'} · {seat.role || 'user'} · {seat.tokens_used}/{seat.token_limit || '∞'} tokens</small>
                    <small>tools: {(seat.features || []).filter((f) => f !== 'chat').join(', ') || 'solo chat'}</small>
                    <small className="mono">token: {seat.seat_token || '—'}</small>
                    {seat.expires_at && <small>caduca: {seat.expires_at}</small>}
                  </div>
                  <div className="row-actions">
                    <button type="button" disabled={busy || !seat.id} onClick={() => setDraftSeat(seat)}>Editar</button>
                    <button type="button" disabled={busy || !seat.id} onClick={() => void run(() => bridge()?.UpsertCentralitaSeat?.({ ...seat, stopped: !seat.stopped }))}>
                      {seat.stopped ? 'Reanudar' : 'Stop'}
                    </button>
                    <button type="button" disabled={busy || !seat.id} onClick={() => void run(() => bridge()?.ResetCentralitaSeatTokens?.(seat.id))}>Reset tokens</button>
                    <button type="button" disabled={busy || !seat.id} onClick={() => void run(() => bridge()?.RotateCentralitaSeatToken?.(seat.id))}>Nuevo token</button>
                    <button type="button" className="danger" disabled={busy || !seat.id} onClick={() => void run(() => bridge()?.DeleteCentralitaSeat?.(seat.id))}>Borrar</button>
                  </div>
                </article>
              ))}
              {!seats.length && <p className="empty-group">Aún no hay asientos.</p>}
            </div>
          </section>
          <section className="centralita-form">
            <header>
              <Plus size={16} />
              <h2>{draftSeat.id ? 'Editar asiento' : 'Nuevo asiento'}</h2>
            </header>
            <label>Nombre<input value={draftSeat.name} onChange={(e) => setDraftSeat({ ...draftSeat, name: e.target.value })} /></label>
            <label>Email<input value={draftSeat.email} onChange={(e) => setDraftSeat({ ...draftSeat, email: e.target.value })} /></label>
            <label>Rol
              <select value={draftSeat.role} onChange={(e) => setDraftSeat({ ...draftSeat, role: e.target.value })}>
                <option value="user">Usuario</option>
                <option value="admin">Administrador</option>
              </select>
            </label>
            <label>Perfil IA
              <select value={draftSeat.profile_id} onChange={(e) => setDraftSeat({ ...draftSeat, profile_id: e.target.value })}>
                <option value="">(por defecto)</option>
                {profiles.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
            </label>
            <label>Gasto máximo de palabras (0 = sin límite)<input type="number" min={0} value={draftSeat.token_limit} onChange={(e) => setDraftSeat({ ...draftSeat, token_limit: Number(e.target.value) || 0 })} /></label>
            <label>Caducidad (fecha, p. ej.: 2026-12-31)<input value={draftSeat.expires_at} onChange={(e) => setDraftSeat({ ...draftSeat, expires_at: e.target.value })} placeholder="2026-12-31" /></label>
            <label>Notas<input value={draftSeat.notes} onChange={(e) => setDraftSeat({ ...draftSeat, notes: e.target.value })} /></label>
            <fieldset className="seat-features">
              <legend>Herramientas permitidas</legend>
              <p className="centralita-hint">Por defecto solo chat. Marca lo que este asiento puede usar: su Estarus lo verá en ≤60 s y Herramientas le ofrecerá descargar el módulo.</p>
              {TOOL_FEATURES.map((feat) => {
                const on = (draftSeat.features || []).includes(feat.id)
                return (
                  <label key={feat.id} className="seat-feature-row">
                    <input
                      type="checkbox"
                      checked={on}
                      onChange={(e) => {
                        const next = new Set(draftSeat.features || ['chat'])
                        next.add('chat')
                        if (e.target.checked) next.add(feat.id)
                        else next.delete(feat.id)
                        setDraftSeat({ ...draftSeat, features: Array.from(next) })
                      }}
                    />
                    <span>{feat.label}</span>
                  </label>
                )
              })}
            </fieldset>
            <div className="form-actions">
              <button type="button" className="primary" disabled={busy || !draftSeat.name.trim()} onClick={() => void run(async () => {
                const next = await bridge()?.UpsertCentralitaSeat?.(draftSeat)
                setDraftSeat(emptySeat())
                return next
              })}>
                Guardar asiento
              </button>
              <button type="button" disabled={busy} onClick={() => setDraftSeat(emptySeat())}>Limpiar</button>
            </div>
          </section>
        </div>
      )}

      {!readOnly && tab === 'flota' && (
        <div className="centralita-split">
          <section>
            <header>
              <Server size={16} />
              <h2>Workers</h2>
              <button type="button" disabled={busy} onClick={() => void run(() => bridge()?.ProbeCentralitaWorkers?.())}>
                <Radio size={14} /> Probar
              </button>
            </header>
            <div className="centralita-list">
              {workers.map((worker) => (
                <article key={worker.id || worker.base_url || worker.name}>
                  <div>
                    <strong>
                      {worker.name || 'Worker'} {worker.online ? '· online' : '· offline'} · privado
                    </strong>
                    <small>{worker.display_name || worker.model_id || '—'}</small>
                    <small className="mono">{worker.base_url || '—'}</small>
                    <small>
                      {worker.base_url}
                      {worker.has_api_key ? ' · key Spark' : ' · sin key (abierto)'}
                    </small>
                    {/* P3.2: ciclo de vida del worker — lo que reporta el heartbeat. */}
                    {worker.worker_version ? (
                      <small>
                        worker {worker.worker_version}
                        {worker.worker_update ? ` · pendiente ${worker.worker_update} (update_worker.sh)` : ' · al día'}
                      </small>
                    ) : null}
                    {worker.models.length > 0 && (
                      <div className="worker-models">
                        {worker.models.map((model) => (
                          <button
                            key={`${worker.id}-${model.id}`}
                            type="button"
                            className={model.loaded || worker.desired_model === model.id || worker.model_id === model.id ? 'on' : ''}
                            disabled={busy || !worker.id}
                            onClick={() => void run(() => bridge()?.SetCentralitaWorkerDesiredModel?.(worker.id, model.id))}
                            title={model.path}
                          >
                            {model.id}{model.loaded ? ' · cargado' : ''}{formatBytes(model.size_bytes) ? ` · ${formatBytes(model.size_bytes)}` : ''}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                  <div className="row-actions">
                    <button type="button" disabled={busy || !worker.id} onClick={() => setDraftWorker(worker)}>Editar</button>
                    <button type="button" disabled={busy || !worker.id} onClick={() => void run(() => bridge()?.UpsertCentralitaWorker?.({ ...worker, enabled: !worker.enabled }))}>
                      {worker.enabled ? 'Desactivar' : 'Activar'}
                    </button>
                    <button type="button" className="danger" disabled={busy || !worker.id} onClick={() => void run(() => bridge()?.DeleteCentralitaWorker?.(worker.id))}>Borrar</button>
                  </div>
                </article>
              ))}
              {!workers.length && <p className="empty-group">Instala el worker en el Spark (`workers/spark`) o añade un endpoint OpenAI-compatible.</p>}
            </div>
            <div className="centralita-profiles">
              <h3>Perfiles de IA</h3>
              {profiles.map((profile) => (
                <div key={profile.id || profile.name} className="profile-row">
                  <span>{profile.name || 'Perfil'}</span>
                  <select
                    value={profile.worker_id}
                    disabled={busy || !profile.id}
                    onChange={(e) => {
                      const workerID = e.target.value
                      const worker = workers.find((w) => w.id === workerID)
                      void run(() => bridge()?.UpsertCentralitaProfile?.({
                        ...profile,
                        worker_id: workerID,
                        model_id: worker?.model_id || profile.model_id,
                        display_name: worker?.display_name || profile.display_name,
                      }))
                    }}
                  >
                    <option value="">Sin worker</option>
                    {workers.map((w) => <option key={w.id} value={w.id}>{w.name}</option>)}
                  </select>
                  <button
                    type="button"
                    className="danger"
                    disabled={busy || !profile.id || profiles.length <= 1}
                    title={profiles.length <= 1 ? 'Debe quedar al menos un perfil' : 'Eliminar perfil'}
                    onClick={() => {
                      if (!window.confirm(`¿Eliminar el perfil «${profile.name}»?`)) return
                      void run(() => bridge()?.DeleteCentralitaProfile?.(profile.id))
                    }}
                  >
                    Eliminar
                  </button>
                </div>
              ))}
              {!profiles.length && <p className="empty-group">Sin perfiles todavía.</p>}
            </div>
          </section>
          <section className="centralita-form">
            <header>
              <Plus size={16} />
              <h2>{draftWorker.id ? 'Editar worker' : 'Nuevo worker'}</h2>
            </header>
            <label>Nombre<input value={draftWorker.name} onChange={(e) => setDraftWorker({ ...draftWorker, name: e.target.value })} placeholder="Spark-01" /></label>
            <label>URL base<input value={draftWorker.base_url} onChange={(e) => setDraftWorker({ ...draftWorker, base_url: e.target.value })} placeholder="http://100.120.239.48:8888/v1" /></label>
            <label>Model ID<input value={draftWorker.model_id} onChange={(e) => setDraftWorker({ ...draftWorker, model_id: e.target.value })} placeholder="nvidia/Qwen3.6-27B-NVFP4" /></label>
            <label>Nombre visible<input value={draftWorker.display_name} onChange={(e) => setDraftWorker({ ...draftWorker, display_name: e.target.value })} placeholder="Llama 70B" /></label>
            <label>
              API key Spark (sk-spark-…)
              <input
                type="password"
                value={draftWorker.api_key || ''}
                onChange={(e) => setDraftWorker({ ...draftWorker, api_key: e.target.value })}
                placeholder={draftWorker.has_api_key ? '•••••••• (dejar vacío para mantener)' : 'Opcional · vacío = tráfico abierto'}
                autoComplete="off"
              />
            </label>
            {draftWorker.has_api_key && (
              <p className="centralita-hint">
                Este worker ya tiene key guardada.
                {' '}
                <button
                  type="button"
                  className="linkish"
                  disabled={busy}
                  onClick={() => setDraftWorker({ ...draftWorker, api_key: '__clear__' })}
                >
                  Quitar key
                </button>
              </p>
            )}
            <label>Nota<input value={draftWorker.note} onChange={(e) => setDraftWorker({ ...draftWorker, note: e.target.value })} /></label>
            <p className="centralita-hint">Proxy chat reenvía Authorization: Bearer &lt;api_key&gt; al Spark :8888. Sin key = modo abierto.</p>
            <div className="form-actions">
              <button type="button" className="primary" disabled={busy || !draftWorker.name.trim() || !draftWorker.base_url.trim()} onClick={() => void run(async () => {
                const next = await bridge()?.UpsertCentralitaWorker?.(draftWorker)
                setDraftWorker(emptyWorker())
                return next
              })}>
                Guardar worker
              </button>
              <button type="button" disabled={busy} onClick={() => setDraftWorker(emptyWorker())}>Limpiar</button>
            </div>
          </section>
        </div>
      )}
    </div>
  )
}

export default function CentralitaView() {
  return (
    <CentralitaErrorBoundary>
      <CentralitaViewInner />
    </CentralitaErrorBoundary>
  )
}
