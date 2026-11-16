import { appBridge } from '../core/bridge'
import { normalizeProfile, type EngineProfile } from '../core/coreProfile'
import { useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import {
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Cloud,
  FolderOpen,
  RefreshCw,
  Search,
  Settings2,
} from 'lucide-react'

export type HubModel = {
  key: string
  name: string
  loaded: boolean
  context_length: number
  size_bytes?: number
  quantization?: string
  publisher?: string
  layer_count?: number
}

export type HubAIState = {
  lmstudio_installed?: boolean
  lmstudio_running: boolean
  estarus_installed?: boolean
  estarus_running?: boolean
  active_provider?: string
  active_model: string
  models: HubModel[]
  estarus_models?: HubModel[]
  lmstudio_models?: HubModel[]
  hub_context?: number
  hub_gpu_layers?: number
  hub_auto_gpu?: boolean
  applied_context?: number
  engine_note?: string
  runtime_kind?: string
  message: string
  account_role?: string
  can_use_local_engines?: boolean
  assigned_chip?: string
  centralita_configured?: boolean
  centralita_display_name?: string
  telemetry?: {
    ram_total_mib?: number
    ram_free_mib?: number
    ram_used_mib?: number
    vram_total_mib?: number
    vram_used_mib?: number
    gpu_name?: string
    gpu_utilization?: number
    temperature_c?: number
    tokens_per_second?: number
    tokens_estimated?: boolean
    message?: string
  }
}

type SparkConnectionProfile = {
  id: string
  name: string
  base_url: string
  model_id: string
  display_name: string
  wire?: string
  has_api_key: boolean
  key_hint: string
  email?: string
  account_id?: string
  active: boolean
}

type CentralitaState = {
  configured: boolean
  base_url: string
  model_id: string
  display_name: string
  wire?: string
  has_api_key: boolean
  healthy: boolean
  message: string
  assigned_chip: string
  active_profile_id?: string
  spark_profiles?: SparkConnectionProfile[]
}

type SparkAccountStatus = {
  id?: string
  name?: string
  email?: string
  tokens_used?: number
  token_budget?: number
  remaining?: number
  unlimited?: boolean
  active?: boolean
  models?: string[]
  model?: string
  display_name?: string
  model_labels?: Record<string, string>
  owned_by?: string
  infer_ready?: boolean
  openai_base_url?: string
  message?: string
  quota_exceeded?: boolean
  healthy?: boolean
  has_api_key?: boolean
  base_url?: string
}

export type SystemResources = {
  ram_total_mib: number
  ram_free_mib: number
  ram_used_mib: number
  gpu_name: string
  vram_total_mib: number
  vram_used_mib: number
  gpu_utilization: number
  temperature_c: number
  estarus_running: boolean
  lmstudio_running: boolean
  active_model: string
  active_provider: string
  hub_context: number
  hub_gpu_layers: number
  model_size_bytes: number
  runtime_kind: string
  fit_hint: string
  message: string
  hub_auto_gpu?: boolean
  hub_manual_gpu_layers?: number
  applied_context?: number
  applied_gpu_layers?: number
  applied_total_layers?: number
  engine_threads?: number
  engine_note?: string
}

type Bridge = {
  GetLocalAIState: () => Promise<HubAIState>
  StartLMStudioServer: () => Promise<HubAIState>
  EnsureEstarusAIRuntime?: () => Promise<HubAIState>
  ImportEstarusModel?: () => Promise<HubAIState>
  StartEstarusAIServer?: (modelKey: string, contextLength: number, gpuLayers: number) => Promise<HubAIState>
  StopEstarusAIServer?: () => Promise<HubAIState>
  SetEstarusHubSettings?: (contextLength: number, gpuLayers: number) => Promise<HubAIState>
  LoadLMStudioModel: (modelKey: string, contextLength: number) => Promise<HubAIState>
  UseLMStudioModel: (modelKey: string) => Promise<HubAIState>
  SetAIProvider?: (provider: string) => Promise<HubAIState>
  OpenEstarusModelsFolder?: () => Promise<void>
  GetEstarusModelsDir?: () => Promise<string>
  GetSystemResources?: () => Promise<SystemResources>
  GetCentralitaState?: () => Promise<CentralitaState>
  SetCentralitaConfig?: (baseURL: string, apiKey: string, modelID: string, displayName: string) => Promise<CentralitaState>
  SetCentralitaWire?: (wire: string) => Promise<CentralitaState>
  ClearCentralitaAPIKey?: () => Promise<CentralitaState>
  SelectCentralitaSparkProfile?: (profileID: string) => Promise<CentralitaState>
  DeleteCentralitaSparkProfile?: (profileID: string) => Promise<CentralitaState>
  GetSparkAccountStatus?: () => Promise<SparkAccountStatus>
  SyncSparkAccount?: () => Promise<SparkAccountStatus>
  UseCentralitaProvider?: () => Promise<HubAIState>
  GetModelConfigs?: () => Promise<ModelConfigsDoc>
  SaveModelConfig?: (doc: ModelConfigsDoc) => Promise<void>
  GetActiveModelConfig?: () => Promise<ActiveModelConfigInfo>
  GetAgentCoreProfile?: () => Promise<string>
  SetAgentCoreProfile?: (profile: string) => Promise<ActiveModelConfigInfo>
}

export type ModelEntryCfg = {
  context_window?: number
  max_output_tokens?: number
  reasoning?: { enabled: boolean; variants?: string[]; default_variant?: string }
  tools?: { enabled?: string[]; disable?: string[] }
  vision?: boolean
}

export type ModelProviderCfg = {
  name: string
  kind: string
  options?: Record<string, unknown>
  enabled: boolean
  models?: Record<string, ModelEntryCfg>
}

export type ModelConfigsDoc = {
  providers: Record<string, ModelProviderCfg>
  active_provider_id?: string
  active_model?: string
}

export type ActiveModelConfigInfo = {
  provider_id: string
  provider_name: string
  model: string
  context_window: number
  max_output_tokens: number
  reasoning_enabled: boolean
  reasoning_variant?: string
  tools_enabled?: string[]
  vision?: boolean
  configured: boolean
}

const bridge = () => appBridge<Bridge>()

// Contratu d'etiqueta del modelu activu: el mesmu que'n Go (`sparkVisibleLabel`).
// Gana la etiqueta fresca del catálogu (`model_labels[model]`), depués la
// `display_name` de la respuesta y, si vien vacía, `owned_by`. El `fallback`
// (nome persistíu nel perfil) ye lo cabero, non lo primero.
function sparkPrettyName(account?: SparkAccountStatus | null, fallback = '') {
  const model = account?.model?.trim() || ''
  const fromMap = model ? account?.model_labels?.[model]?.trim() : ''
  if (fromMap) return fromMap
  const named = account?.display_name?.trim()
  if (named) return named
  const owned = account?.owned_by?.trim()
  if (owned) return owned
  // Catálogo presente con la entrada vacía: el id fresco de la gateway es la
  // etiqueta más reciente (mismo cuarto paso que `sparkVisibleLabel` en Go).
  if (account?.model_labels && model) return model
  return fallback
}

function formatMiB(mib?: number) {
  if (mib == null || mib < 0) return '—'
  if (mib >= 1024) return `${(mib / 1024).toFixed(1)} GiB`
  return `${Math.round(mib)} MiB`
}

function shortName(value: string) {
  const base = value.split(/[/\\]/).pop() || value
  return base.length > 42 ? `${base.slice(0, 40)}…` : base
}

function sameModelKey(a?: string, b?: string) {
  if (!a || !b) return false
  return a.replace(/\\/g, '/').toLowerCase() === b.replace(/\\/g, '/').toLowerCase()
}

/** LM Studio-style estimated footprint for THIS load plan (MiB), not system-wide nvidia-smi. */
function estimateGpuRamMiB(modelBytes: number, layers: number, maxLayers: number, ctx: number) {
  const safeMax = Math.max(maxLayers, 1)
  const frac = Math.max(0, Math.min(1, layers / safeMax))
  const modelMiB = Math.max(0, modelBytes / (1024 * 1024))
  // Weights on GPU + small CUDA overhead; remainder stays in system RAM.
  const gpuWeights = modelMiB * frac * 1.06
  const ramWeights = modelMiB * (1 - frac) * 1.08
  // KV cache grows with context × layers (rough GQA transformer heuristic).
  const kvScale = Math.max(0.45, modelMiB / (8 * 1024))
  const kv = (ctx / 1024) * Math.max(layers, 1) * 0.11 * kvScale
  const gpuKv = kv * (frac > 0 ? Math.max(0.55, frac) : 0)
  const ramKv = kv - gpuKv
  return {
    gpu: gpuWeights + gpuKv,
    ram: ramWeights + ramKv + 400,
  }
}

function clampPct(value: number) {
  return Math.max(0, Math.min(100, value))
}

function LoadMeter({
  label,
  valueLabel,
  pct,
  note,
}: {
  label: string
  valueLabel: string
  pct: number
  note?: string
}) {
  const fill = clampPct(pct)
  return (
    <div className="load-card">
      <div>
        <span>{label}</span>
        <strong>
          <em className="now">{valueLabel}</em>
        </strong>
      </div>
      <div className="meter dual" title={`${Math.round(fill)}%`}>
        <i className="meter-now" style={{ width: `${fill}%` }} />
      </div>
      {note && <small>{note}</small>}
    </div>
  )
}

export function ModelHubPanel({
  localAI,
  busy,
  loadProgress,
  modelsDir,
  openSettings = false,
  ignoreRef,
  onClose,
  onState,
  onError,
  onBusy,
  onModelsDir,
  onOpenControl,
}: {
  localAI: HubAIState | null
  busy: boolean
  loadProgress?: { percent: number; message: string } | null
  modelsDir: string
  openSettings?: boolean
  ignoreRef?: RefObject<HTMLElement | null>
  onClose: () => void
  onState: (state: HubAIState) => void
  onError: (message: string) => void
  onBusy: (value: boolean) => void
  onModelsDir: (dir: string) => void
  /** P3a: abre la vista «Estarus Control» (onboarding + saldo de tokens). */
  onOpenControl?: () => void
}) {
  const rootRef = useRef<HTMLDivElement>(null)
  const [query, setQuery] = useState('')
  const [view, setView] = useState<'list' | 'settings'>(openSettings ? 'settings' : 'list')
  const [ctx, setCtx] = useState(localAI?.hub_context || 4096)
  const [autoTune, setAutoTune] = useState(localAI?.hub_auto_gpu ?? true)
  const [gpuLayers, setGpuLayers] = useState(Math.max(0, localAI?.hub_gpu_layers ?? 0))
  const [resources, setResources] = useState<SystemResources | null>(null)
  const [pendingKey, setPendingKey] = useState('')
  const [estarusOpen, setEstarusOpen] = useState(true)
  const [lmOpen, setLmOpen] = useState(true)
  const [centralURL, setCentralURL] = useState('')
  const [centralKey, setCentralKey] = useState('')
  const [centralHasKey, setCentralHasKey] = useState(false)
  const [centralWire, setCentralWire] = useState('openai-compatible')
  const [sparkProfiles, setSparkProfiles] = useState<SparkConnectionProfile[]>([])
  const [sparkAccount, setSparkAccount] = useState<SparkAccountStatus | null>(null)
  const [settingsBusy, setSettingsBusy] = useState(false)
  const [settingsNote, setSettingsNote] = useState('')
  const [coreProfile, setCoreProfile] = useState<EngineProfile>('red')
  const canLocal = Boolean(localAI?.can_use_local_engines)
  const usingSpark = (localAI?.active_provider || '') === 'centralita'
  const uiLocked = busy || settingsBusy

  const runSettings = async (label: string, work: () => Promise<void>) => {
    setSettingsBusy(true)
    setSettingsNote(label)
    try {
      await work()
    } finally {
      setSettingsBusy(false)
      setSettingsNote('')
    }
  }

  const refreshSparkAccount = async () => {
    try {
      const status = await bridge()?.GetSparkAccountStatus?.()
      if (status) setSparkAccount(status)
    } catch {
      // ignore transient poll errors
    }
  }

  const refreshCoreProfile = async () => {
    try {
      const raw = await bridge()?.GetAgentCoreProfile?.()
      setCoreProfile(normalizeProfile(raw))
    } catch {
      // ignore transient poll errors
    }
  }

  const applyCoreProfile = (next: EngineProfile) => {
    void runSettings('Aplicando modo…', async () => {
      try {
        await bridge()?.SetAgentCoreProfile?.(next)
        setCoreProfile(next)
      } catch (reason) {
        onError(String(reason))
        // El guardado falló: volver a leer para que el conmutador muestre el valor real.
        await refreshCoreProfile()
      }
    })
  }

  useEffect(() => {
    if (view !== 'settings') return
    void refreshCoreProfile()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view, localAI?.active_provider, localAI?.active_model])

  useEffect(() => {
    setView(openSettings ? 'settings' : 'list')
  }, [openSettings])

  useEffect(() => {
    if (busy) return
    setCtx(localAI?.hub_context || 4096)
    setAutoTune(localAI?.hub_auto_gpu ?? true)
    const stored = localAI?.hub_gpu_layers ?? 0
    if (stored >= 0) setGpuLayers(stored)
  }, [localAI?.hub_context, localAI?.hub_gpu_layers, localAI?.hub_auto_gpu, busy])

  useEffect(() => {
    const onPointer = (event: MouseEvent) => {
      if (busy) return
      const node = rootRef.current
      const ignore = ignoreRef?.current
      if (!node) return
      if (!(event.target instanceof Node)) return
      if (node.contains(event.target)) return
      if (ignore && ignore.contains(event.target)) return
      onClose()
    }
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !busy) onClose()
    }
    document.addEventListener('mousedown', onPointer)
    document.addEventListener('keydown', onKey)
    return () => {
      document.removeEventListener('mousedown', onPointer)
      document.removeEventListener('keydown', onKey)
    }
  }, [onClose, ignoreRef, busy])

  useEffect(() => {
    if (view !== 'settings') return
    bridge()?.GetSystemResources?.().then(setResources).catch(() => undefined)
    bridge()?.GetCentralitaState?.().then((state) => {
      if (!state) return
      setCentralURL(state.base_url || '')
      setCentralHasKey(Boolean(state.has_api_key))
      setCentralWire(state.wire || 'openai-compatible')
      setSparkProfiles(state.spark_profiles || [])
    }).catch(() => undefined)
    void refreshSparkAccount()
  }, [view])

  useEffect(() => {
    if (localAI?.active_provider !== 'centralita' && view !== 'settings') return
    void refreshSparkAccount()
    const timer = window.setInterval(() => { void refreshSparkAccount() }, 20000)
    return () => window.clearInterval(timer)
  }, [localAI?.active_provider, view, centralURL])

  const estarusModels = useMemo(() => {
    const list = localAI?.estarus_models || (localAI?.active_provider === 'estarus' ? localAI.models : []) || []
    const q = query.trim().toLowerCase()
    if (!q) return list
    return list.filter((m) => (m.name || m.key).toLowerCase().includes(q))
  }, [localAI, query])

  const lmModels = useMemo(() => {
    const list = localAI?.lmstudio_models || (localAI?.active_provider === 'lmstudio' ? localAI.models : []) || []
    const q = query.trim().toLowerCase()
    if (!q) return list
    return list.filter((m) => (m.name || m.key).toLowerCase().includes(q))
  }, [localAI, query])

  const refresh = async () => {
    try {
      onBusy(true)
      if (localAI?.centralita_configured) {
        await bridge()?.SyncSparkAccount?.().catch(() => undefined)
      }
      const state = await bridge()?.GetLocalAIState()
      if (state) onState(state)
      await refreshSparkAccount()
    } catch (reason) {
      onError(String(reason))
    } finally {
      onBusy(false)
    }
  }

  const activate = async (provider: 'estarus' | 'lmstudio', model: HubModel) => {
    try {
      onBusy(true)
      setPendingKey(model.key)
      if (provider === 'estarus') {
        // Optimistic: show selection immediately in parent chip / list.
        onState({
          ...(localAI || {
            lmstudio_running: false,
            active_model: '',
            models: [],
            message: '',
          }),
          active_provider: 'estarus',
          active_model: model.key,
          estarus_models: localAI?.estarus_models || localAI?.models || [],
        })
        if (!localAI?.estarus_installed) {
          const installed = await bridge()?.EnsureEstarusAIRuntime?.()
          if (installed) onState(installed)
        }
        const next = await bridge()?.StartEstarusAIServer?.(model.key, ctx, autoTune ? -1 : gpuLayers)
        if (next) onState(next)
      } else {
        await bridge()?.SetAIProvider?.('lmstudio')
        const context = Math.min(model.context_length || ctx || 8192, model.context_length || 262144)
        const next = model.loaded
          ? await bridge()?.UseLMStudioModel(model.key)
          : await bridge()?.LoadLMStudioModel(model.key, context)
        if (next) onState(next)
      }
      onClose()
    } catch (reason) {
      onError(String(reason))
    } finally {
      setPendingKey('')
      onBusy(false)
    }
  }

  const saveSettings = async () => {
    try {
      onBusy(true)
      const kind = (resources?.runtime_kind || localAI?.runtime_kind || '').toLowerCase()
      const layers = autoTune ? -1 : (kind === 'cuda' ? gpuLayers : 0)
      const next = await bridge()?.SetEstarusHubSettings?.(ctx, layers)
      if (next) onState(next)
      if (localAI?.active_provider === 'estarus' && localAI.active_model) {
        const reloaded = await bridge()?.StartEstarusAIServer?.(localAI.active_model, ctx, layers)
        if (reloaded) onState(reloaded)
      }
      const res = await bridge()?.GetSystemResources?.()
      if (res) setResources(res)
      setView('list')
    } catch (reason) {
      onError(String(reason))
    } finally {
      onBusy(false)
    }
  }

  const active = localAI?.active_model || ''
  const tel = localAI?.telemetry
  const vramTotal = resources?.vram_total_mib ?? tel?.vram_total_mib ?? 0
  const vramUsed = resources?.vram_used_mib ?? tel?.vram_used_mib ?? 0
  const ramTotal = resources?.ram_total_mib ?? tel?.ram_total_mib ?? 0
  const gpuLabel = tel?.gpu_name || resources?.gpu_name || 'CPU / sin NVIDIA'

  const activeModelMeta = useMemo(() => {
    const list = [
      ...(localAI?.estarus_models || []),
      ...(localAI?.lmstudio_models || []),
      ...(localAI?.models || []),
    ]
    return list.find((item) => item.key === active) || null
  }, [localAI, active])

  useEffect(() => {
    const layers = activeModelMeta?.layer_count
      || estimateLayersClient(activeModelMeta?.name || active || '', activeModelMeta?.size_bytes || 0)
    if (layers > 0 && gpuLayers > layers) setGpuLayers(layers)
  }, [active, activeModelMeta, gpuLayers])

  const modelBytes = activeModelMeta?.size_bytes || resources?.model_size_bytes || 0
  // LM Studio max offload = transformer layers of THIS model (from GGUF), not a fixed 99.
  const maxLayers = Math.max(1, activeModelMeta?.layer_count || estimateLayersClient(activeModelMeta?.name || active, modelBytes))
  const maxContext = Math.max(
    2048,
    activeModelMeta?.context_length || estimateContextClient(activeModelMeta?.name || active) || 32768,
  )
  const runtimeKind = (resources?.runtime_kind || localAI?.runtime_kind || '').toLowerCase()
  const cudaRuntime = runtimeKind === 'cuda'

  useEffect(() => {
    if (ctx > maxContext) setCtx(maxContext)
  }, [ctx, maxContext])

  const appliedLayers = resources?.applied_gpu_layers ?? 0
  const planLayers = autoTune
    ? (appliedLayers > 0 ? appliedLayers : (cudaRuntime ? maxLayers : 0))
    : (cudaRuntime ? gpuLayers : 0)
  const planCtx = autoTune ? (resources?.applied_context || ctx) : ctx
  const planned = estimateGpuRamMiB(modelBytes, planLayers, maxLayers, planCtx)
  const gpuEst = planned.gpu
  const ramEst = planned.ram

  return (
    <div className={`model-popover ${busy ? 'is-loading' : ''}`} ref={rootRef} role="dialog" aria-label="Modelos">
      {busy && (
        <div className="hub-load-banner" aria-live="polite">
          <div className="hub-load-meta">
            <strong>{loadProgress?.message || 'Cargando modelo…'}</strong>
            <span>{Math.max(0, Math.min(100, loadProgress?.percent ?? 8))}%</span>
          </div>
          <div className="hub-load-track">
            <i style={{ width: `${Math.max(4, Math.min(100, loadProgress?.percent ?? 8))}%` }} />
          </div>
        </div>
      )}
      {settingsBusy && !busy && (
        <div className="hub-load-banner settings-busy" aria-live="polite">
          <div className="hub-load-meta">
            <strong>{settingsNote || 'Aplicando…'}</strong>
          </div>
        </div>
      )}
      {view === 'list' ? (
        <>
          <label className="model-search">
            <Search size={14} />
            <input
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Buscar modelos"
              autoFocus
              disabled={busy}
            />
          </label>

          <div className="model-group-scroll">
            <section className="model-group open">
              <header>
                <button type="button" className="group-toggle" aria-expanded>
                  <ChevronDown size={12} />
                  <span>CENTRALITA</span>
                  <small>{localAI?.centralita_configured ? 'lista' : '—'}</small>
                </button>
              </header>
              <button
                type="button"
                className={localAI?.active_provider === 'centralita' ? 'selected' : ''}
                disabled={busy || !localAI?.centralita_configured}
                onClick={() => {
                  onBusy(true)
                  bridge()?.UseCentralitaProvider?.()
                    .then(onState)
                    .then(() => refreshSparkAccount())
                    .catch((reason) => onError(String(reason)))
                    .finally(() => onBusy(false))
                }}
              >
                <span className="model-row-text">
                  <strong>{localAI?.assigned_chip || localAI?.centralita_display_name || sparkPrettyName(sparkAccount, 'IA Central')}</strong>
                  {sparkAccount?.healthy && (
                    <small>
                      {sparkAccount.unlimited
                        ? '∞ tokens'
                        : `${sparkAccount.remaining ?? '—'} restantes`}
                      {!sparkAccount.infer_ready ? ' · sin motor' : ''}
                      {sparkAccount.quota_exceeded ? ' · cuota agotada' : ''}
                    </small>
                  )}
                </span>
                {localAI?.active_provider === 'centralita' && <Check size={15} />}
              </button>
              {sparkAccount?.quota_exceeded && (
                <p className="empty-group">Cuota Spark agotada (remaining 0). Revisa la key en ajustes o el panel Usuarios.</p>
              )}
              {!localAI?.centralita_configured && (
                <p className="empty-group">
                  Configura URL y API key en «{canLocal ? 'Editar ajustes' : 'Conectar IA'}».
                </p>
              )}
            </section>

            {canLocal && (
              <>
                <section className={`model-group ${estarusOpen ? 'open' : 'closed'}`}>
                  <header>
                    <button
                      type="button"
                      className="group-toggle"
                      onClick={() => setEstarusOpen((value) => !value)}
                      aria-expanded={estarusOpen}
                    >
                      {estarusOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                      <span>ESTARUS LOCAL{localAI?.runtime_kind ? ` · ${localAI.runtime_kind.toUpperCase()}` : ''}</span>
                      <small>{estarusModels.length}</small>
                    </button>
                  </header>
                  {estarusOpen && estarusModels.map((model) => {
                    const selected = sameModelKey(active, model.key) && (localAI?.active_provider || 'estarus') === 'estarus'
                    const loadingThis = busy && sameModelKey(pendingKey, model.key)
                    const loaded = model.loaded || (Boolean(localAI?.estarus_running) && selected)
                    return (
                      <button
                        key={`e-${model.key}`}
                        type="button"
                        className={`${selected ? 'selected' : ''} ${loadingThis ? 'loading' : ''}`}
                        disabled={busy}
                        onClick={() => void activate('estarus', model)}
                      >
                        <span className="model-row-text">
                          <strong title={model.name || model.key}>{shortName(model.name || model.key)}</strong>
                        </span>
                        {loadingThis && <span className="pill-soft">…</span>}
                        {!loadingThis && selected && loaded && <Check size={15} />}
                        {!loadingThis && selected && !loaded && <span className="pill-soft">elegido</span>}
                        {!loadingThis && !selected && loaded && <span className="pill-soft">activo</span>}
                      </button>
                    )
                  })}
                  {estarusOpen && !estarusModels.length && (
                    <p className="empty-group">Sin GGUF. Usa «Editar ajustes» para importar.</p>
                  )}
                </section>

                <section className={`model-group ${lmOpen ? 'open' : 'closed'}`}>
                  <header>
                    <button
                      type="button"
                      className="group-toggle"
                      onClick={() => setLmOpen((value) => !value)}
                      aria-expanded={lmOpen}
                    >
                      {lmOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                      <span>LM STUDIO</span>
                      <small>{lmModels.length}</small>
                    </button>
                  </header>
                  {lmOpen && !localAI?.lmstudio_running && localAI?.lmstudio_installed && (
                    <button
                      type="button"
                      className="inline-action"
                      disabled={busy}
                      onClick={() => {
                        onBusy(true)
                        bridge()?.StartLMStudioServer().then(onState).catch((reason) => onError(String(reason))).finally(() => onBusy(false))
                      }}
                    >
                      Iniciar servidor
                    </button>
                  )}
                  {lmOpen && lmModels.map((model) => {
                    const selected = sameModelKey(active, model.key) && localAI?.active_provider === 'lmstudio'
                    return (
                      <button
                        key={`l-${model.key}`}
                        type="button"
                        className={selected ? 'selected' : ''}
                        disabled={busy}
                        onClick={() => void activate('lmstudio', model)}
                      >
                        <span className="model-row-text">
                          <strong title={model.name || model.key}>{shortName(model.name || model.key)}</strong>
                        </span>
                        {selected && <Check size={15} />}
                        {!selected && model.loaded && <span className="pill-soft">activo</span>}
                      </button>
                    )
                  })}
                  {lmOpen && !lmModels.length && <p className="empty-group">No hay modelos en LM Studio.</p>}
                </section>
              </>
            )}
          </div>

          <footer className="model-picker-foot">
            <button type="button" disabled={busy} onClick={() => void refresh()}>
              <RefreshCw size={14} /> Actualizar
            </button>
            {onOpenControl && (
              <button type="button" disabled={busy} onClick={() => { onClose(); onOpenControl() }}>
                <Cloud size={14} /> Estarus Control
              </button>
            )}
            <button type="button" disabled={busy} onClick={() => setView('settings')}>
              <Settings2 size={14} /> {canLocal ? 'Editar ajustes' : 'Conectar IA'}
            </button>
          </footer>
        </>
      ) : (
        <div className="hub-settings slim">
          <button type="button" className="settings-back" onClick={() => setView('list')}>
            <ChevronLeft size={16} /> Modelos
          </button>

          <p className="setting-note hub-role-line">
            Rol: <strong>{localAI?.account_role === 'admin' ? 'Administrador' : 'Usuario'}</strong>
          </p>

          <section className="hub-section">
            <header>
              <h3>Spark / Centralita</h3>
              <small>Chat vía :8888 · no ComfyUI</small>
            </header>
            {localAI?.assigned_chip && (
              <p className="hub-chip-preview" title={localAI.assigned_chip}>
                Chip: <strong>{localAI.assigned_chip}</strong>
              </p>
            )}
            <label className="slim-field">
              <span>URL base</span>
              <input value={centralURL} onChange={(e) => setCentralURL(e.target.value)} placeholder="http://100.120.239.48:8888/v1" disabled={uiLocked} />
            </label>
            <label className="slim-field">
              <span>Tipo de conexión (protocolo)</span>
              <select
                value={centralWire}
                disabled={uiLocked}
                onChange={(e) => {
                  const next = e.target.value
                  setCentralWire(next)
                  void runSettings('Aplicando…', async () => {
                    try {
                      const cfg = await bridge()?.SetCentralitaWire?.(next)
                      if (cfg) setCentralWire(cfg.wire || next)
                      const state = await bridge()?.GetLocalAIState?.()
                      if (state) onState(state)
                    } catch (reason) {
                      onError(String(reason))
                    }
                  })
                }}
              >
                <option value="openai-compatible">Compatible con OpenAI</option>
                <option value="anthropic">Anthropic (Claude)</option>
                <option value="openai">OpenAI (responses)</option>
              </select>
            </label>
            <label className="slim-field">
              <span>API key (sk-spark-…)</span>
              <input
                type="password"
                value={centralKey}
                onChange={(e) => setCentralKey(e.target.value)}
                placeholder={centralHasKey || sparkAccount?.has_api_key ? '•••••••• (vacío = mantener)' : 'Obligatoria si Spark exige Bearer'}
                disabled={uiLocked}
                autoComplete="off"
              />
            </label>
            {(centralHasKey || sparkAccount?.has_api_key) && (
              <p className="centralita-hint">
                Key guardada.{' '}
                <button
                  type="button"
                  className="linkish"
                  disabled={uiLocked}
                  onClick={() => {
                    void runSettings('Quitando API key…', async () => {
                      try {
                        const cfg = await bridge()?.ClearCentralitaAPIKey?.()
                        if (cfg) {
                          setCentralHasKey(Boolean(cfg.has_api_key))
                          setSparkProfiles(cfg.spark_profiles || [])
                        }
                        setCentralKey('')
                        const state = await bridge()?.GetLocalAIState?.()
                        if (state) onState(state)
                        await refreshSparkAccount()
                      } catch (reason) {
                        onError(String(reason))
                      }
                    })
                  }}
                >
                  Quitar
                </button>
              </p>
            )}
            <p className="centralita-hint">
              Modelo y nombre se toman del Spark. Cada API key distinta se guarda como perfil.
            </p>
            {sparkProfiles.length > 0 && (
              <div className="spark-profile-list">
                {sparkProfiles.map((profile) => (
                  <article key={profile.id} className={profile.active ? 'active' : ''}>
                    <button
                      type="button"
                      className="spark-profile-pick"
                      disabled={uiLocked || profile.active}
                      onClick={() => {
                        void runSettings('Cambiando perfil Spark…', async () => {
                          try {
                            const cfg = await bridge()?.SelectCentralitaSparkProfile?.(profile.id)
                            if (cfg) {
                              setCentralURL(cfg.base_url || '')
                              setCentralHasKey(Boolean(cfg.has_api_key))
                              setSparkProfiles(cfg.spark_profiles || [])
                            }
                            const state = await bridge()?.GetLocalAIState?.()
                            if (state) onState(state)
                            await refreshSparkAccount()
                          } catch (reason) {
                            onError(String(reason))
                          }
                        })
                      }}
                    >
                      <strong>{profile.name || 'Cuenta Spark'}</strong>
                      <small>
                        {profile.key_hint || (profile.has_api_key ? 'key' : 'sin key')}
                        {profile.model_id ? ` · ${profile.model_id.split(/[/\\]/).pop()}` : ''}
                        {profile.wire ? ` · ${profile.wire}` : ''}
                        {profile.active ? ' · activo' : ''}
                      </small>
                    </button>
                    <button
                      type="button"
                      className="ghost-action danger-lite"
                      disabled={uiLocked}
                      title="Eliminar perfil"
                      onClick={() => {
                        if (!window.confirm(`¿Eliminar el perfil «${profile.name}»?`)) return
                        void runSettings('Eliminando perfil…', async () => {
                          try {
                            const cfg = await bridge()?.DeleteCentralitaSparkProfile?.(profile.id)
                            if (cfg) {
                              setCentralURL(cfg.base_url || '')
                              setCentralHasKey(Boolean(cfg.has_api_key))
                              setSparkProfiles(cfg.spark_profiles || [])
                            }
                            const state = await bridge()?.GetLocalAIState?.()
                            if (state) onState(state)
                            await refreshSparkAccount()
                          } catch (reason) {
                            onError(String(reason))
                          }
                        })
                      }}
                    >
                      Eliminar
                    </button>
                  </article>
                ))}
              </div>
            )}
            <div className="hub-section-actions">
              <button
                type="button"
                className="apply-action"
                disabled={uiLocked || !centralURL.trim()}
                onClick={() => {
                  void runSettings('Guardando Centralita / Spark…', async () => {
                    try {
                      const cfg = await bridge()?.SetCentralitaConfig?.(centralURL.trim(), centralKey.trim(), '', '')
                      if (cfg) {
                        setCentralHasKey(Boolean(cfg.has_api_key))
                        setSparkProfiles(cfg.spark_profiles || [])
                        setCentralURL(cfg.base_url || centralURL)
                      }
                      setCentralKey('')
                      const state = await bridge()?.GetLocalAIState?.()
                      if (state) onState(state)
                      await refreshSparkAccount()
                    } catch (reason) {
                      onError(String(reason))
                    }
                  })
                }}
              >
                Guardar
              </button>
              <button
                type="button"
                className="ghost-action"
                disabled={uiLocked}
                onClick={() => {
                  void runSettings('Sincronizando cuenta Spark…', async () => {
                    try {
                      const status = await bridge()?.SyncSparkAccount?.()
                      if (status) {
                        setSparkAccount(status)
                        const cfg = await bridge()?.GetCentralitaState?.()
                        if (cfg) {
                          setSparkProfiles(cfg.spark_profiles || [])
                          setCentralHasKey(Boolean(cfg.has_api_key))
                        }
                        const state = await bridge()?.GetLocalAIState?.()
                        if (state) onState(state)
                        if (status.quota_exceeded) onError(status.message || 'Cuota agotada')
                      }
                    } catch (reason) {
                      onError(String(reason))
                    }
                  })
                }}
              >
                Sincronizar
              </button>
            </div>
            {sparkAccount && (
              <div className={`spark-account-card ${sparkAccount.quota_exceeded ? 'quota-out' : ''} ${!sparkAccount.infer_ready ? 'no-engine' : ''}`}>
                <strong>
                  Estado Spark · {sparkPrettyName(
                    sparkAccount,
                    sparkAccount.model
                      || localAI?.active_model
                      || localAI?.centralita_display_name
                      || localAI?.assigned_chip
                      || '—',
                  )}
                </strong>
                <small>{sparkAccount.message || '—'}</small>
                <div className="spark-account-grid">
                  <span>Motor</span>
                  <span>{sparkAccount.infer_ready ? 'Listo' : 'Sin motor'}</span>
                  <span>Tokens</span>
                  <span>
                    {sparkAccount.unlimited
                      ? '∞'
                      : `${sparkAccount.remaining ?? '—'} rest. · ${sparkAccount.tokens_used ?? 0}${sparkAccount.token_budget ? `/${sparkAccount.token_budget}` : ''}`}
                  </span>
                </div>
                {sparkAccount.quota_exceeded && (
                  <em>Cuota agotada (429). Recarga key en Usuarios del Spark.</em>
                )}
              </div>
            )}
            {/* «Config por IA» va dientro d'esta mesma tarxeta: continúa la
                ficha del proveedor activu ensin abrir una segunda sección. */}
            <ModelConfigByAI
              provider={localAI?.active_provider ?? ''}
              model={localAI?.active_model ?? ''}
            />
          </section>

          {canLocal && !usingSpark && (
              <section className="hub-section">
                <header>
                  <h3>Motor local (GGUF)</h3>
                  <small>Solo modelos en este PC</small>
                </header>

                <LoadMeter
                  label="GPU estimada"
                  valueLabel={`${formatMiB(gpuEst)} / ${formatMiB(vramTotal || undefined)}`}
                  pct={vramTotal ? (gpuEst / vramTotal) * 100 : 0}
                  note={vramTotal ? `${gpuLabel} · uso actual: ${formatMiB(vramUsed)}.` : 'Sin VRAM detectada.'}
                />

                <LoadMeter
                  label="RAM estimada"
                  valueLabel={`${formatMiB(ramEst)} / ${formatMiB(ramTotal || undefined)}`}
                  pct={ramTotal ? (ramEst / ramTotal) * 100 : 0}
                  note={resources?.fit_hint || 'Pesos fuera de GPU + KV + overhead.'}
                />

                <label className="slim-check">
                  <input type="checkbox" checked={autoTune} onChange={(event) => setAutoTune(event.target.checked)} />
                  <span>
                    <strong>Ajuste automático</strong>
                    <small>Reparte capas/contexto según VRAM libre.</small>
                  </span>
                </label>

                {autoTune ? (
                  <p className="setting-note">
                    {resources?.engine_note || `Al cargar el modelo · motor: ${cudaRuntime ? 'CUDA' : 'CPU'}.`}
                  </p>
                ) : (
                  <>
                    <label className="slim-field">
                      <span>Contexto · {ctx.toLocaleString('es-ES')} / {maxContext.toLocaleString('es-ES')}</span>
                      <input type="range" min={2048} max={maxContext} step={contextStep(maxContext)} value={Math.min(ctx, maxContext)} onChange={(e) => setCtx(Number(e.target.value))} />
                    </label>
                    {cudaRuntime ? (
                      <label className="slim-field">
                        <span>Capas GPU · {gpuLayers} / {maxLayers}</span>
                        <input type="range" min={0} max={maxLayers} step={1} value={Math.min(gpuLayers, maxLayers)} disabled={vramTotal <= 0 && maxLayers <= 0} onChange={(e) => setGpuLayers(Number(e.target.value))} />
                      </label>
                    ) : (
                      <p className="empty-group" style={{ margin: '0.35rem 0 0.6rem' }}>
                        GPU desactivada (motor CPU). Usa «Reinstalar motor» para CUDA.
                      </p>
                    )}
                  </>
                )}

                <div className="settings-actions">
                  <button type="button" className="ghost-action" disabled={busy} onClick={() => {
                    onBusy(true)
                    bridge()?.EnsureEstarusAIRuntime?.().then((state) => {
                      if (state) onState(state)
                      return bridge()?.GetSystemResources?.()
                    }).then((res) => {
                      if (res) setResources(res)
                    }).catch((reason) => onError(String(reason))).finally(() => onBusy(false))
                  }}>
                    Reinstalar motor
                  </button>
                  <button type="button" className="ghost-action" disabled={busy} onClick={() => {
                    onBusy(true)
                    bridge()?.ImportEstarusModel?.().then((state) => {
                      if (state) onState(state)
                      bridge()?.GetEstarusModelsDir?.().then(onModelsDir).catch(() => undefined)
                    }).catch((reason) => onError(String(reason))).finally(() => onBusy(false))
                  }}>
                    Importar GGUF
                  </button>
                  <button type="button" className="ghost-action" onClick={() => bridge()?.OpenEstarusModelsFolder?.().catch((reason) => onError(String(reason)))}>
                    <FolderOpen size={14} /> Carpeta
                  </button>
                </div>
                {modelsDir && <p className="models-dir-hint" title={modelsDir}>{modelsDir}</p>}

                <button type="button" className="apply-action" disabled={busy} onClick={() => void saveSettings()}>
                  Aplicar motor local
                </button>
              </section>
          )}
          <section className="hub-section">
            <header>
              <h3>Modo del motor</h3>
              <small>Para el modelo activo</small>
            </header>
            <div className="set-seg" role="radiogroup" aria-label="Modo del motor">
              <button
                type="button"
                role="radio"
                aria-checked={coreProfile === 'red'}
                className={coreProfile === 'red' ? 'selected' : ''}
                disabled={uiLocked || !localAI?.active_model}
                title="Redes de rescate activas: reescrituras, tope de razonamiento y empujadas de herramienta (para modelos pequeños)"
                onClick={() => applyCoreProfile('red')}
              >
                Red
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={coreProfile === 'confianza'}
                className={coreProfile === 'confianza' ? 'selected' : ''}
                disabled={uiLocked || !localAI?.active_model}
                title="El motor apenas interviene (para modelos grandes). Árbitro, fusibles y permisos siguen activos."
                onClick={() => applyCoreProfile('confianza')}
              >
                Confianza
              </button>
            </div>
            <p className="setting-note">
              {!localAI?.active_model
                ? 'Carga o selecciona un modelo para elegir el modo.'
                : coreProfile === 'confianza'
                  ? 'Confianza: el motor responde directo al modelo (modelos grandes). Árbitro, fusibles y permisos siguen activos.'
                  : 'Red (por defecto): el motor añade sus redes de rescate. Recomendado para modelos pequeños.'}
            </p>
          </section>
        </div>
      )}
    </div>
  )
}
function providerAliasKey(cfg: ModelProviderCfg): string | undefined {
  const opts = cfg.options || {}
  for (const key of ['provider_key', 'providerKey']) {
    if (typeof opts[key] === 'string' && (opts[key] as string).trim()) return (opts[key] as string).trim()
  }
  return undefined
}

// ModelConfigByAI: sección «Config por IA» — per proveedor+modelo (paridad ZCode
// v2/config.json): contextWindow, maxOutputTokens, razonamiento y herramientas.
function ModelConfigByAI({ provider, model }: { provider: string; model: string }) {
  const [active, setActive] = useState<ActiveModelConfigInfo | null>(null)
  const [ctx, setCtx] = useState(0)
  const [maxOut, setMaxOut] = useState(0)
  const [reasoning, setReasoning] = useState(true)
  const [variant, setVariant] = useState('high')
  const [toolsOn, setToolsOn] = useState('')
  const [toolsOff, setToolsOff] = useState('')
  const [vision, setVision] = useState(true)
  const [editing, setEditing] = useState(false)
  const [savedMsg, setSavedMsg] = useState('')
  const [error, setError] = useState('')

  useEffect(() => {
    void bridge()?.GetActiveModelConfig?.().then((info) => {
      setActive(info)
      if (info) {
        setCtx(info.context_window)
        setMaxOut(info.max_output_tokens)
        setReasoning(info.reasoning_enabled)
        setVariant(info.reasoning_variant || 'high')
        setToolsOn((info.tools_enabled || []).join(', '))
        setVision(info.vision !== false)
      }
    }).catch(() => undefined)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider, model])

  const startEdit = () => {
    if (!active) return
    setEditing(true)
    setSavedMsg('')
    setError('')
  }

  const saveConfig = async () => {
    if (!active) { setError('Sin configuración activa.'); return }
    try {
      const current = (await bridge()?.GetModelConfigs?.()) || { providers: {} }
      const providers = { ...(current.providers || {}) }
      // Localiza el proveedor activo (por provider_key/name); si falta, se crea.
      let provID = Object.keys(providers).find((id) => {
        const cfg = providers[id]
        if (!cfg) return false
        const alias = providerAliasKey(cfg)
        return alias === active.provider_id || cfg.name === active.provider_id || id === active.provider_id
      })
      const providerName = active.provider_name || active.provider_id
      const providerKind = provID ? providers[provID].kind : 'openai-compatible'
      const providerEnabled = provID ? providers[provID].enabled : true
      const providerOptions = provID ? providers[provID].options || {} : { provider_key: active.provider_id }
      if (!provID) {
        provID = 'prov-' + active.provider_id
        providers[provID] = {
          name: providerName,
          kind: providerKind,
          options: providerOptions,
          enabled: providerEnabled,
          models: {},
        }
      }
      const prov = providers[provID]
      const models = { ...(prov.models || {}) }
      const entry: ModelEntryCfg = {
        context_window: ctx > 0 ? ctx : undefined,
        max_output_tokens: maxOut > 0 ? maxOut : undefined,
        reasoning: { enabled: reasoning, variants: ['low', 'high', 'max'], default_variant: variant },
        tools: {
          enabled: toolsOn.split(',').map((s) => s.trim()).filter(Boolean),
          disable: toolsOff.split(',').map((s) => s.trim()).filter(Boolean),
        },
        vision,
      }
      models[active.model || 'default'] = entry
      prov.models = models
      const docNext: ModelConfigsDoc = {
        ...(current || {}),
        providers,
        active_provider_id: active.provider_id,
        active_model: active.model,
      }
      await bridge()?.SaveModelConfig?.(docNext)
      setSavedMsg('Config de «' + (active.model || 'modelo') + '» guardada. Se aplica en el próximo turno.')
      setEditing(false)
    } catch (reason) {
      setError(String(reason))
    }
  }

  const removeConfig = async () => {
    if (!active) { return }
    try {
      const current = (await bridge()?.GetModelConfigs?.()) || { providers: {} }
      const providers = { ...(current.providers || {}) }
      for (const id of Object.keys(providers)) {
        const cfg = providers[id]
        const alias = providerAliasKey(cfg)
        if ((alias === active.provider_id || cfg.name === active.provider_id || id === active.provider_id) && cfg.models) {
          const models = { ...cfg.models }
          delete models[active.model]
          cfg.models = models
        }
      }
      await bridge()?.SaveModelConfig?.({ ...current, providers })
      const fresh = await bridge()?.GetActiveModelConfig?.()
      setActive(fresh || null)
      setSavedMsg('Config quitada: se vuelve a los valores automáticos.')
    } catch (reason) {
      setError(String(reason))
    }
  }

  return (
    <div className="model-config-ai">
      <header>
        <h3>Config por IA</h3>
        <small>Per proveedor+modelo · paridad ZCode v2/config.json</small>
      </header>

      <div className="model-config-active">
        <span>Proveedor</span><strong>{active?.provider_name || provider || '—'}</strong>
        <span>Modelo</span><strong title={active?.model || model || ''}>{active?.model || model || '—'}</strong>
        <span>Estado</span>
        <strong>{active?.configured ? `Configurado (recuerda ${active.context_window ? active.context_window.toLocaleString('es-ES') : '—'} palabras a la vez)` : 'Sin config (valores automáticos)'}</strong>
      </div>

      {!editing ? (
        <div className="settings-actions">
          <button type="button" className="apply-action" onClick={startEdit} disabled={!active}>
            Editar config
          </button>
          {active?.configured && (
            <button type="button" className="ghost-action" onClick={() => void removeConfig()}>
              Quitar config
            </button>
          )}
        </div>
      ) : (
        <div className="model-config-fields">
          <label className="slim-field">
            <span>Memoria de la conversación (0 = automático)</span>
            <input type="number" value={ctx || ''} min={0} placeholder="0 = automático" onChange={(e) => setCtx(Number(e.target.value))} />
          </label>
          <label className="slim-field">
            <span>Longitud máxima de la respuesta (0 = automático)</span>
            <input type="number" value={maxOut || ''} min={0} placeholder="0 = automático" onChange={(e) => setMaxOut(Number(e.target.value))} />
          </label>
          <label className="slim-check">
            <input type="checkbox" checked={reasoning} onChange={(e) => setReasoning(e.target.checked)} />
            <span><strong>Respuesta razonada</strong><small>Esta opción manda sobre el ajuste general del modelo.</small></span>
          </label>
          <label className="slim-check">
            <input type="checkbox" checked={vision} onChange={(e) => setVision(e.target.checked)} />
            <span><strong>Modelo con visión</strong><small>Recibe las capturas de pantalla del control del ordenador dentro del contexto.</small></span>
          </label>
          <label className="slim-field">
            <span>Variante de razonamiento</span>
            <select value={variant} onChange={(e) => setVariant(e.target.value)} disabled={!reasoning}>
              <option value="low">low</option>
              <option value="high">high</option>
              <option value="max">max</option>
            </select>
          </label>
          <label className="slim-field">
            <span>Solo estas herramientas (separadas por coma)</span>
            <input value={toolsOn} onChange={(e) => setToolsOn(e.target.value)} placeholder="vacío = todas" />
          </label>
          <label className="slim-field">
            <span>Herramientas bloqueadas (nombres separados por coma)</span>
            <input value={toolsOff} onChange={(e) => setToolsOff(e.target.value)} placeholder="ej.: run_powershell, web_search" />
          </label>
          <div className="settings-actions">
            <button type="button" className="apply-action" onClick={() => void saveConfig()}>Guardar</button>
            <button type="button" className="ghost-action" onClick={() => setEditing(false)}>Cancelar</button>
          </div>
        </div>
      )}
      {savedMsg && <p className="setting-note model-config-saved">{savedMsg}</p>}
      {error && <p className="setting-note model-config-error">{error}</p>}
    </div>
  )
}

function estimateLayersClient(name: string, sizeBytes: number) {
  const lower = name.toLowerCase()
  const match = lower.match(/(\d+(?:\.\d+)?)\s*b\b/)
  if (match) {
    const params = Number(match[1])
    if (params >= 27) return 65
    if (params >= 14) return 41
    if (params >= 7) return 33
    if (params >= 3) return 27
  }
  if (sizeBytes > 14 * 1024 * 1024 * 1024) return 65
  if (sizeBytes > 7 * 1024 * 1024 * 1024) return 41
  return 33
}

function estimateContextClient(name: string) {
  const lower = name.toLowerCase()
  if (lower.includes('262144') || lower.includes('256k')) return 262144
  if (lower.includes('131072') || lower.includes('128k')) return 131072
  if (lower.includes('65536') || lower.includes('64k')) return 65536
  if (lower.includes('32768') || lower.includes('32k')) return 32768
  return 32768
}

function contextStep(maxContext: number) {
  if (maxContext >= 131072) return 4096
  if (maxContext >= 65536) return 2048
  return 1024
}
