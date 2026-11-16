import { useCallback, useEffect, useRef, useState } from 'react'
import {
  BadgeCheck,
  CircleAlert,
  Cloud,
  Gauge,
  KeyRound,
  LoaderCircle,
  PlugZap,
  RefreshCw,
  Settings2,
  ShieldAlert,
  WifiOff,
} from 'lucide-react'
import { appBridge } from '../core/bridge'
import {
  controlUsageSummary,
  VERIFY_REASON_HINTS,
  type ControlAccountLike,
} from '../core/controlAccount'
import '../styles/control-account.css'

type CentralitaStateInfo = {
  configured: boolean
  base_url: string
  model_id: string
  display_name: string
  has_api_key: boolean
  healthy: boolean
  message: string
  active_profile_id: string
}

type VerifyResult = {
  ok: boolean
  reason: string
  message: string
  base_url: string
  account_name: string
  account_email: string
  models: string[]
  model_count: number
  tokens_used: number
  token_budget: number
  remaining: number
  unlimited: boolean
  unlimited_until: string
  active: boolean
}

type Bridge = {
  GetCentralitaState?: () => Promise<CentralitaStateInfo>
  GetSparkAccountStatus?: () => Promise<ControlAccountLike & { base_url?: string; model?: string; models?: string[] }>
  SyncSparkAccount?: () => Promise<ControlAccountLike & { base_url?: string; model?: string; models?: string[] }>
  VerifyCentralitaConnection?: (baseURL: string, apiKey: string) => Promise<VerifyResult>
  SetCentralitaConfig?: (baseURL: string, apiKey: string, modelID: string, displayName: string) => Promise<CentralitaStateInfo>
  UseCentralitaProvider?: () => Promise<unknown>
}

const bridge = () => appBridge<Bridge>()

function shortModelName(id: string) {
  const clean = id.split(/[\\/]/).pop() || id
  return clean.length > 28 ? `${clean.slice(0, 27)}…` : clean
}

export default function EstarusControlView() {
  const [state, setState] = useState<CentralitaStateInfo | null>(null)
  const [account, setAccount] = useState<(ControlAccountLike & { base_url?: string; model?: string; models?: string[] }) | null>(null)
  const [url, setUrl] = useState('')
  const [key, setKey] = useState('')
  const [editing, setEditing] = useState(false)
  const [busy, setBusy] = useState('')
  const [check, setCheck] = useState<VerifyResult | null>(null)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const alive = useRef(true)

  useEffect(() => {
    alive.current = true
    return () => { alive.current = false }
  }, [])

  const refresh = useCallback(async () => {
    const api = bridge()
    try {
      const next = await api?.GetCentralitaState?.()
      if (!alive.current || !next) return
      setState(next)
      setUrl((current) => current || next.base_url || '')
      if (next.configured && next.has_api_key) {
        const status = await api?.SyncSparkAccount?.()
        if (alive.current && status) setAccount(status)
      } else if (alive.current) {
        setAccount(null)
      }
    } catch (reason) {
      if (alive.current) setError(String(reason).replace(/^Error:\s*/i, ''))
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const connected = Boolean(state?.configured && state?.has_api_key)
  const showForm = editing || !connected

  const runCheck = async () => {
    if (busy) return
    setBusy('check')
    setError('')
    setNotice('')
    setCheck(null)
    try {
      const result = await bridge()?.VerifyCentralitaConnection?.(url.trim(), key.trim())
      if (!alive.current || !result) return
      setCheck(result)
      if (!result.ok) setError(result.message || VERIFY_REASON_HINTS[result.reason] || 'No se pudo verificar la conexión.')
    } catch (reason) {
      if (alive.current) setError(String(reason).replace(/^Error:\s*/i, ''))
    } finally {
      if (alive.current) setBusy('')
    }
  }

  const runConnect = async () => {
    if (busy || !check?.ok) return
    setBusy('connect')
    setError('')
    try {
      const api = bridge()
      const cfg = await api?.SetCentralitaConfig?.(check.base_url || url.trim(), key.trim(), '', '')
      if (cfg) setState(cfg)
      await api?.UseCentralitaProvider?.()
      const status = await api?.SyncSparkAccount?.()
      if (alive.current && status) setAccount(status)
      setKey('')
      setCheck(null)
      setEditing(false)
      setNotice('Conectado a Estarus Control. La IA remote está activa.')
    } catch (reason) {
      if (alive.current) setError(String(reason).replace(/^Error:\s*/i, ''))
    } finally {
      if (alive.current) setBusy('')
    }
  }

  const summary = account ? controlUsageSummary(account) : null
  const models = account?.models?.length ? account.models : check?.models || []

  return (
    <div className="control-view">
      <header className="page-hero">
        <span className="page-icon"><Cloud size={27} /></span>
        <div>
          <span>IA remota</span>
          <h1>Estarus Control</h1>
          <p>
            {connected
              ? 'Tu copia está conectada a Estarus Control. Aquí ves tu saldo de tokens y el estado de la cuenta.'
              : 'Conecta tu copia con Estarus Control usando la clave que te dio tu administrador.'}
          </p>
        </div>
      </header>

      {error && (
        <p className="control-alert danger" role="alert">
          <CircleAlert size={15} /> {error}
        </p>
      )}
      {notice && !error && (
        <p className="control-alert ok" role="status">
          <BadgeCheck size={15} /> {notice}
        </p>
      )}

      {showForm ? (
        <section className="control-card control-connect">
          <h2><KeyRound size={16} /> Conectar con Estarus Control</h2>
          <p className="control-sub">
            Pide a tu administrador la URL de la gateway y tu clave personal (<code>sk-spark-…</code>).
            «Comprobar» verifica en vivo que la URL responde y la clave es válida antes de guardar nada.
          </p>
          <label className="control-field">
            <span>URL de Estarus Control</span>
            <input
              type="text"
              value={url}
              placeholder="spark.tudominio.com"
              spellCheck={false}
              onChange={(event) => { setUrl(event.target.value); setCheck(null) }}
            />
          </label>
          <label className="control-field">
            <span>API key</span>
            <input
              type="password"
              value={key}
              placeholder="sk-spark-…"
              spellCheck={false}
              onChange={(event) => { setKey(event.target.value); setCheck(null) }}
            />
          </label>
          {check && (
            <div className={`control-check ${check.ok ? 'ok' : 'bad'}`}>
              {check.ok ? <BadgeCheck size={15} /> : <ShieldAlert size={15} />}
              <span>{check.message || VERIFY_REASON_HINTS[check.reason] || ''}</span>
              {check.ok && check.model_count > 0 && (
                <small>{check.model_count} {check.model_count === 1 ? 'modelo' : 'modelos'} disponibles</small>
              )}
            </div>
          )}
          <div className="control-actions">
            <button
              type="button"
              className="ghost-action"
              disabled={Boolean(busy) || !url.trim()}
              onClick={() => void runCheck()}
            >
              {busy === 'check' ? <LoaderCircle size={14} className="spin" /> : <PlugZap size={14} />} Comprobar
            </button>
            <button
              type="button"
              className="apply-action"
              disabled={Boolean(busy) || !check?.ok}
              onClick={() => void runConnect()}
            >
              {busy === 'connect' ? <LoaderCircle size={14} className="spin" /> : <Cloud size={14} />} Conectar
            </button>
            {connected && (
              <button type="button" className="ghost-action" disabled={Boolean(busy)} onClick={() => { setEditing(false); setCheck(null); setError('') }}>
                Cancelar
              </button>
            )}
          </div>
        </section>
      ) : (
        <>
          <section className="control-card control-usage">
            <header>
              <h2><Gauge size={16} /> Tu cuenta</h2>
              <button type="button" className="ghost-action" disabled={Boolean(busy)} onClick={() => void refresh()}>
                {busy === 'refresh' ? <LoaderCircle size={14} className="spin" /> : <RefreshCw size={14} />} Actualizar
              </button>
            </header>
            {account ? (
              <>
                <div className="control-account-row">
                  <strong>{account.name || account.base_url || 'Cuenta'}</strong>
                  <span className={`control-pill ${summary?.tone || 'ok'}`}>{summary?.statusLabel || ''}</span>
                </div>
                {summary && !account.unlimited && (
                  <div className="control-meter" role="img" aria-label={`${summary.percentUsed}% del presupuesto usado`}>
                    <div
                      className={`control-meter-fill ${summary.tone}`}
                      style={{ width: `${Math.max(2, summary.percentUsed)}%` }}
                    />
                  </div>
                )}
                <div className="control-stats">
                  <div>
                    <span>Tokens usados</span>
                    <strong>{summary?.usedLabel || '—'}</strong>
                  </div>
                  <div>
                    <span>Presupuesto</span>
                    <strong>{account.unlimited ? 'Ilimitado' : summary?.budgetLabel || '—'}</strong>
                  </div>
                  <div>
                    <span>Restan</span>
                    <strong>{summary?.remainingLabel || '—'}</strong>
                  </div>
                  <div>
                    <span>Caducidad</span>
                    <strong>{summary?.expiryLabel || (account.unlimited ? 'Sin límite' : '—')}</strong>
                  </div>
                </div>
                <p className="control-foot-note">
                  <Cloud size={13} /> {account.base_url || state?.base_url || ''}
                  {account.model ? ` · ${shortModelName(account.model)}` : ''}
                </p>
              </>
            ) : state?.configured ? (
              <p className="control-sub"><WifiOff size={14} /> La gateway no responde todavía. Pulsa «Actualizar» para reintentar.</p>
            ) : (
              <p className="control-sub">Sin cuenta activa todavía.</p>
            )}
            <div className="control-actions">
              <button
                type="button"
                className="ghost-action"
                disabled={Boolean(busy)}
                onClick={() => { setBusy('refresh'); void refresh().finally(() => { if (alive.current) setBusy('') }) }}
              >
                <RefreshCw size={14} /> Comprobar de nuevo
              </button>
              <button type="button" className="ghost-action" disabled={Boolean(busy)} onClick={() => { setEditing(true); setCheck(null); setError(''); setNotice('') }}>
                <Settings2 size={14} /> Cambiar conexión
              </button>
            </div>
          </section>

          {models.length > 0 && (
            <section className="control-card">
              <h2>Modelos disponibles</h2>
              <div className="control-models">
                {models.map((model) => (
                  <span key={model} className="control-model-chip" title={model}>{shortModelName(model)}</span>
                ))}
              </div>
            </section>
          )}
        </>
      )}
    </div>
  )
}
