import { useEffect, useMemo, useRef, useState, type RefObject } from 'react'
import { Check, Cloud, Cpu, LoaderCircle, Search, Settings2 } from 'lucide-react'
import { appBridge } from '../core/bridge'
import { formatUserError } from '../core/workspaceShared'
import { normalizeProfile, type EngineProfile } from '../core/coreProfile'
import type { ActiveModelConfigInfo, HubAIState, HubModel } from '../views/ModelHubPanel'
import '../styles/model-quick-picker.css'

// Selector rápido de modelo estilo Cursor: buscador arriba, la nube primero,
// grupos por motor debajo y «Gestionar» al fondo para el panel completo.
// El chip del composer lo abre; el panel pesado (ModelHubPanel) queda a un
// click para quien quiera memoria/GPU/config por IA.

type PickerBridge = {
  EnsureEstarusAIRuntime?: () => Promise<HubAIState>
  StartEstarusAIServer?: (model: string, ctx: number, layers: number) => Promise<HubAIState>
  SetAIProvider?: (provider: string) => Promise<HubAIState>
  UseCentralitaProvider?: () => Promise<HubAIState>
  UseLMStudioModel?: (model: string) => Promise<HubAIState>
  LoadLMStudioModel?: (model: string, ctx: number) => Promise<HubAIState>
  GetAgentCoreProfile?: () => Promise<string>
  SetAgentCoreProfile?: (profile: string) => Promise<ActiveModelConfigInfo>
}

const bridge = () => appBridge<PickerBridge>()

export function ModelQuickPicker({
  localAI,
  busy,
  ignoreRef,
  onState,
  onBusy,
  onError,
  onManage,
  onClose,
}: {
  localAI: HubAIState | null
  busy: boolean
  ignoreRef?: RefObject<HTMLElement | null>
  onState: (state: HubAIState) => void
  onBusy: (value: boolean) => void
  onError: (message: string) => void
  onManage: () => void
  onClose: () => void
}) {
  const rootRef = useRef<HTMLDivElement>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState('')
  const [pendingKey, setPendingKey] = useState('')
  const [coreProfile, setCoreProfile] = useState<EngineProfile>('red')

  useEffect(() => {
    inputRef.current?.focus()
  }, [])

  useEffect(() => {
    let cancelled = false
    bridge()?.GetAgentCoreProfile?.()
      .then((raw) => { if (!cancelled) setCoreProfile(normalizeProfile(raw)) })
      .catch(() => undefined)
    return () => { cancelled = true }
  }, [localAI?.active_provider, localAI?.active_model])

  const applyCoreProfile = (next: EngineProfile) => {
    if (!localAI?.active_model || busy) return
    void (async () => {
      onBusy(true)
      setCoreProfile(next)
      try {
        await bridge()?.SetAgentCoreProfile?.(next)
      } catch (reason) {
        onError(formatUserError(reason))
        // El guardado falló: volver a leer para que el conmutador muestre el valor real.
        try {
          const raw = await bridge()?.GetAgentCoreProfile?.()
          setCoreProfile(normalizeProfile(raw))
        } catch {
          setCoreProfile('red')
        }
      } finally {
        onBusy(false)
      }
    })()
  }

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        onClose()
      }
    }
    // Click fuera del picker Y fuera del wrap del chip (el chip hace toggle:
    // sin esta excepción lo reabriría justo después de cerrarlo).
    const onDown = (event: MouseEvent) => {
      const target = event.target as Node
      if (rootRef.current && !rootRef.current.contains(target)) {
        if (ignoreRef?.current && ignoreRef.current.contains(target)) return
        onClose()
      }
    }
    window.addEventListener('keydown', onKey, true)
    const timer = window.setTimeout(() => document.addEventListener('mousedown', onDown), 0)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      window.clearTimeout(timer)
      document.removeEventListener('mousedown', onDown)
    }
  }, [onClose, ignoreRef])

  const q = query.trim().toLowerCase()
  const filter = useMemo(() => (list: HubModel[]) => {
    if (!q) return list
    return list.filter((m) => (m.name || m.key).toLowerCase().includes(q))
  }, [q])

  const estarusList = filter(localAI?.estarus_models || localAI?.models || [])
  const lmList = filter(localAI?.lmstudio_models || [])
  const sparkOK = Boolean(localAI?.centralita_configured)
  const sparkVisible = !q || 'ia central'.includes(q) || 'centralita'.includes(q) || 'nube'.includes(q)
  const activeProvider = localAI?.active_provider || ''
  const activeModel = localAI?.active_model || ''
  // Mismos defaults que ModelHubPanel: respetan la memoria/GPU ya guardadas.
  const ctx = localAI?.hub_context || 4096
  const autoTune = localAI?.hub_auto_gpu ?? true
  const gpuLayers = Math.max(0, localAI?.hub_gpu_layers ?? 0)

  const activate = async (provider: 'estarus' | 'lmstudio', model: HubModel) => {
    try {
      onBusy(true)
      setPendingKey(model.key)
      if (provider === 'estarus') {
        onState({
          ...(localAI || { lmstudio_running: false, active_model: '', models: [], message: '' }),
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
          ? await bridge()?.UseLMStudioModel?.(model.key)
          : await bridge()?.LoadLMStudioModel?.(model.key, context)
        if (next) onState(next)
      }
      onClose()
    } catch (reason) {
      onError(formatUserError(reason))
    } finally {
      setPendingKey('')
      onBusy(false)
    }
  }

  const useSpark = async () => {
    try {
      onBusy(true)
      setPendingKey('centralita')
      const next = await bridge()?.UseCentralitaProvider?.()
      if (next) onState(next)
      onClose()
    } catch (reason) {
      onError(formatUserError(reason))
    } finally {
      setPendingKey('')
      onBusy(false)
    }
  }

  const renderModel = (provider: 'estarus' | 'lmstudio', model: HubModel) => {
    const selected = activeProvider === provider && activeModel === model.key
    const pending = pendingKey === model.key
    return (
      <button
        key={`${provider}-${model.key}`}
        type="button"
        className={`mqp-item ${selected ? 'selected' : ''}`}
        disabled={busy || pending}
        onClick={() => void activate(provider, model)}
      >
        <span className="mqp-item-text">
          <strong>{model.name || model.key}</strong>
          {model.quantization || model.publisher ? (
            <small>{[model.publisher, model.quantization].filter(Boolean).join(' · ')}</small>
          ) : null}
        </span>
        {pending ? <LoaderCircle className="spin" size={14} /> : selected ? <Check size={15} /> : null}
      </button>
    )
  }

  const nothing = !sparkVisible && estarusList.length === 0 && lmList.length === 0

  return (
    <div className="model-quick-picker" ref={rootRef} role="menu" aria-label="Elegir modelo">
      <label className="mqp-search">
        <Search size={14} />
        <input
          ref={inputRef}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          placeholder="Buscar modelo…"
          disabled={busy}
        />
      </label>

      {activeModel && activeProvider !== 'centralita' && (
        <div className="mqp-mode" role="radiogroup" aria-label="Modo del motor">
          <span className="mqp-mode-label">Modo del motor</span>
          <div className="mqp-mode-seg">
            <button
              type="button"
              role="radio"
              aria-checked={coreProfile === 'red'}
              className={coreProfile === 'red' ? 'selected' : ''}
              disabled={busy}
              title="Redes de rescate activas (recomendado para modelos pequeños)"
              onClick={() => applyCoreProfile('red')}
            >
              Red
            </button>
            <button
              type="button"
              role="radio"
              aria-checked={coreProfile === 'confianza'}
              className={coreProfile === 'confianza' ? 'selected' : ''}
              disabled={busy}
              title="El motor apenas interviene (modelos grandes). Árbitro, fusibles y permisos siguen activos."
              onClick={() => applyCoreProfile('confianza')}
            >
              Confianza
            </button>
          </div>
        </div>
      )}

      <div className="mqp-list">
        {sparkVisible && (
          <>
            <span className="mqp-section">Recomendado</span>
            <button
              type="button"
              className={`mqp-item ${activeProvider === 'centralita' ? 'selected' : ''}`}
              disabled={busy || !sparkOK || pendingKey === 'centralita'}
              data-tip={sparkOK ? 'El modelo de tu cuenta, siempre actualizado' : 'Configura IA Central en Ajustes'}
              onClick={() => void useSpark()}
            >
              <span className="mqp-item-text">
                <strong><Cloud size={13} /> IA Central</strong>
                <small>{sparkOK ? 'Sin instalación · tokens de tu cuenta' : 'Sin configurar'}</small>
              </span>
              {pendingKey === 'centralita' ? <LoaderCircle className="spin" size={14} /> : activeProvider === 'centralita' ? <Check size={15} /> : null}
            </button>
          </>
        )}

        {estarusList.length > 0 && (
          <>
            <span className="mqp-section"><Cpu size={11} /> Motor Estarus</span>
            {estarusList.map((model) => renderModel('estarus', model))}
          </>
        )}

        {lmList.length > 0 && (
          <>
            <span className="mqp-section">LM Studio</span>
            {lmList.map((model) => renderModel('lmstudio', model))}
          </>
        )}

        {nothing && <p className="mqp-empty">Ningún modelo coincide con tu búsqueda.</p>}
      </div>

      <div className="mqp-manage">
        <button type="button" onClick={onManage} disabled={busy}>
          <Settings2 size={14} />
          <span>Gestionar modelos y memoria…</span>
        </button>
      </div>
    </div>
  )
}
