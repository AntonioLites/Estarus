import { useCallback, useEffect, useState } from 'react'
import { ArrowRight, Bot, CalendarClock, CheckCircle2, Clock3, FileText, Pencil, Play, Plus, RefreshCw, ShieldCheck, Sparkles, Trash2, Workflow, XCircle } from 'lucide-react'
import '../styles/automations.css'
import { appBridge as wailsApp } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'

type AutomationRun = { at: string; trigger: string; status: string; message: string }
type Automation = { id: string; name: string; description: string; kind: string; action: string; prompt: string; model: string; cron: string; max_runs: number; enabled: boolean; last_run: string; last_status: string; last_message: string; next_run: string; run_count: number; running: boolean; history: AutomationRun[]; steps: string[]; trigger: string; action_label: string; created_at: string }
type AutomationRequest = { name: string; description: string; kind: string; action: string; prompt: string; model: string; cron: string; max_runs: number }
type AutomationBridge = {
  GetAutomations: () => Promise<Automation[]>
  SetAutomationEnabled: (id: string, enabled: boolean) => Promise<Automation[]>
  RunAutomation: (id: string) => Promise<Automation>
  CreateAutomation: (req: AutomationRequest) => Promise<Automation[]>
  UpdateAutomation: (id: string, req: AutomationRequest) => Promise<Automation[]>
  DeleteAutomation: (id: string) => Promise<Automation[]>
}
const appBridge = () => wailsApp<AutomationBridge>()

const cronPresets: Array<{ label: string; cron: string }> = [
  { label: 'Cada 20 minutos', cron: '*/20 * * * *' },
  { label: 'Cada hora', cron: '0 * * * *' },
  { label: 'Cada mañana a las 09:00', cron: '0 9 * * *' },
  { label: 'De lunes a viernes a las 09:00', cron: '0 9 * * 1-5' },
  { label: 'El día 1 de cada mes a las 09:00', cron: '0 9 1 * *' },
  { label: 'Manual (que yo lo lanza)', cron: '' },
]

function fmtDateTime(value?: string): string {
  if (!value) return '—'
  try {
    const d = new Date(value)
    const pt = new Intl.DateTimeFormat('es-ES', { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit' })
    return pt.format(d)
  } catch {
    return value
  }
}

// fmtCron traduce los horarios típicos a lenguaje humano (y muestra el crudo
// si es uno raro). «*/20 * * * *» no le dice nada a nadie.
function fmtCron(cron: string): string {
  const known: Array<[RegExp, (m: RegExpMatchArray) => string]> = [
    [/^\*\/([1-9]\d*) \* \* \* \*$/, (m) => `Cada ${m[1]} minutos`],
    [/^0 \* \* \* \*$/, () => 'Cada hora en punto'],
    [/^\* \* \* \* \*$/, () => 'Cada minuto'],
    [/^(\d{1,2}) (\d{1,2}) \* \* \*$/, (m) => `Cada día a las ${m[2].padStart(2, '0')}:${m[1].padStart(2, '0')}`],
    [/^(\d{1,2}) (\d{1,2}) \* \* ([1-7])$/, (m) => {
      const dias = ['lunes', 'martes', 'miércoles', 'jueves', 'viernes', 'sábado', 'domingo']
      return `Cada ${dias[Number(m[3]) - 1] || 'día'} a las ${m[2].padStart(2, '0')}:${m[1].padStart(2, '0')}`
    }],
  ]
  for (const [pattern, render] of known) {
    const m = cron.trim().match(pattern)
    if (m) return render(m)
  }
  return `Horario: ${cron}`
}

function emptyRequest(item?: Automation): AutomationRequest {
  if (!item) return { name: '', description: '', kind: 'bot', action: 'updates.check', prompt: '', model: '', cron: '*/20 * * * *', max_runs: 0 }

  return {
    name: item.name,
    description: item.description,
    kind: item.kind,
    action: item.action,
    prompt: item.prompt,
    model: item.model,
    cron: item.cron,
    max_runs: item.max_runs,
  }
}

export default function AutomationsView() {
  const [items, setItems] = useState<Automation[]>([])
  const [running, setRunning] = useState('')
  const [error, setError] = useState('')
  const [editing, setEditing] = useState<{ item?: Automation; draft: AutomationRequest } | null>(null)

  const reload = useCallback(() => {
    appBridge()?.GetAutomations().then(setItems).catch((reason) => setError(String(reason)))
  }, [])

  useEffect(() => { reload() }, [reload])

  // Refresco en vivo tras ejecuciones de horario (Go emite `automations:changed`).
  useEffect(() => {
    const runtime = wailsRuntime()
    const off = runtime?.EventsOn?.('automations:changed', reload)
    return () => { off?.() }
  }, [reload])

  const toggle = async (item: Automation) => {
    try { const next = await appBridge()?.SetAutomationEnabled(item.id, !item.enabled); if (next) setItems(next) } catch (reason) { setError(String(reason)) }
  }
  const run = async (item: Automation) => {
    setRunning(item.id); setError('')
    try { const updated = await appBridge()?.RunAutomation(item.id); if (updated) setItems((current) => current.map((entry) => entry.id === updated.id ? updated : entry)) } catch (reason) {
      setError(String(reason)); appBridge()?.GetAutomations().then(setItems)
    } finally { setRunning('') }
  }
  const remove = async (item: Automation) => {
    if (!window.confirm(`Borrar «${item.name}»? Se perderá su historial.`)) return
    try { const next = await appBridge()?.DeleteAutomation(item.id); if (next) setItems(next) } catch (reason) { setError(String(reason)) }
  }
  const save = async () => {
    if (!editing) return
    setError('')
    const req = editing.draft
    if (!req.name.trim()) { setError('Pónle un nombre a la automatización.'); return }
    try {
      const next = editing.item
        ? await appBridge()?.UpdateAutomation(editing.item.id, req)
        : await appBridge()?.CreateAutomation(req)
      if (next) { setItems(next); setEditing(null) }
    } catch (reason) { setError(String(reason)) }
  }

  const activeCount = items.filter((item) => item.enabled).length
  const totalRuns = items.reduce((sum, item) => sum + (item.run_count || 0), 0)

  return <div className="automations-view">
    <header className="automation-hero">
      <div className="automation-hero-icon btn-back-icon"><Workflow size={27} /></div>
      <div><h1>Automatizaciones</h1><p>Encargos que Estarus hace solo: los preparas una vez y se ejecutan a su hora o cuando quieras.</p></div>
      <div className="automation-safety"><ShieldCheck size={17} /><span><strong>Todo queda registrado</strong><small>Cada ejecución guarda su resultado</small></span></div>
    </header>

    <div className="automation-toolbar">
      <div className="automation-summary">
        <div><Sparkles size={18} /><span><strong>{activeCount}</strong><small>{activeCount === 1 ? 'automatización activa' : 'automatizaciones activas'}</small></span></div>
        <div><CheckCircle2 size={18} /><span><strong>{Number.isFinite(totalRuns) ? totalRuns : 0}</strong><small>veces ejecutadas</small></span></div>
        <div><CalendarClock size={18} /><span><strong>Horario o a mano</strong><small>cómo se ponen en marcha</small></span></div>
      </div>
      <button className="automation-create-btn" onClick={() => setEditing({ draft: emptyRequest() })}><Plus size={17} />Nueva automatización</button>
    </div>

    {error && <div className="automation-error"><XCircle size={16} />{error}</div>}
    <section className="automation-grid">
      {items.map((item) => <article className={`automation-card ${item.enabled ? 'enabled' : ''}`} key={item.id}>
        <header>
          <span className="automation-kind">{item.kind === 'bot' ? <Bot size={18} /> : <FileText size={18} />}</span>
          <div><span>{item.kind === 'bot' ? 'Bot con IA' : (item.action_label || item.action)}</span><h2>{item.name}</h2></div>
          <button className={`automation-switch ${item.enabled ? 'on' : ''}`} onClick={() => toggle(item)} aria-label={item.enabled ? 'Desactivar' : 'Activar'}><i /></button>
        </header>
        <p>{item.description}</p>
        {item.kind === 'bot' && <div className="automation-prompt"><strong>Prompt</strong><span>{item.prompt}</span></div>}
        {item.cron && <div className="automation-schedule"><Clock3 size={14} /><span>{fmtCron(item.cron)}</span><span className="next-run"><CalendarClock size={14} />Próxima: {fmtDateTime(item.next_run)}</span></div>}
        <div className="automation-flow">{item.steps.map((step, index) => <div key={step}><span>{index + 1}</span><strong>{step}</strong>{index < item.steps.length - 1 && <ArrowRight size={15} />}</div>)}</div>
        {(item.history?.length > 0) && <div className="automation-history"><strong>Historial</strong>{item.history.slice(-4).reverse().map((run) => <div key={run.at}><span className={run.status}><i />{run.status === 'completed' ? 'Completada' : 'Con error'}</span><small>{fmtDateTime(run.at)} · {run.message}</small></div>)}</div>}
        <footer>
          <div>{item.last_run ? <><span className={item.last_status === 'error' ? 'error' : 'completed'}><i />{item.last_status === 'error' ? 'Con error' : 'Completada'}</span><small>{item.last_message}</small></> : <><span><i />Sin ejecutar</span><small>Lista para su primera prueba</small></>}</div>
          <div className="automation-actions">
            <button className="icon-btn" onClick={() => setEditing({ item, draft: emptyRequest(item) })} aria-label="Editar"><Pencil size={15} /></button>
            <button className="icon-btn danger" onClick={() => remove(item)} aria-label="Borrar"><Trash2 size={15} /></button>
          </div>
          <button className="run-btn" onClick={() => run(item)} disabled={running === item.id}>{running === item.id ? <RefreshCw className="spin" size={16} /> : <Play size={16} />} Ejecutar ahora</button>
        </footer>
      </article>)}
    </section>
    {items.length === 0 && <div className="automation-empty">No hay automatizaciones todavía. Crea tu primera con «Nueva automatización».</div>}
    <div className="automation-note"><strong>¿Cómo funcionan?</strong><p>Se ejecutan en tu equipo con tu hora local, tantas veces como quieras. Hay dos tipos: <strong>acciones de Estarus</strong> (como crear la nota diaria o buscar actualizaciones) y <strong>bots con IA</strong> (le mandan un mensaje a la IA y guardan su respuesta en el historial del chat).</p></div>

    {editing && <div className="automation-gate-backdrop" role="dialog" aria-modal="true" aria-labelledby="automation-editor-title" onMouseDown={(event) => { if (event.target === event.currentTarget) setEditing(null) }}>
      <div className="automation-gate">
        <div className="permission-gate-head">
          <span className="permission-gate-icon" aria-hidden><Workflow size={18} /></span>
          <div><strong id="automation-editor-title">{editing.item ? 'Editar automatización' : 'Nueva automatización'}</strong><p>{editing.item ? 'Ajusta los datos; el cambio se aplica al guardar.' : 'Define un flujo: una acción local o un bot con la IA.'}</p></div>
        </div>
        <div className="automation-form">
          <label className="slim-field"><span>Nombre *</span><input value={editing.draft.name} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, name: event.target.value } })} placeholder="Resumen diaria" autoFocus /></label>
          <label className="slim-field"><span>Descripción</span><input value={editing.draft.description} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, description: event.target.value } })} placeholder="Para qué sirve este flujo" /></label>
          <label className="slim-field"><span>Tipo</span>
            <select value={editing.draft.kind} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, kind: event.target.value } })}>
              <option value="bot">Bot con IA — manda un mensaje a la IA y guarda la respuesta</option>
              <option value="action">Acción local — acción de Estarus verificable</option>
            </select>
          </label>
          {editing.draft.kind === 'bot' ? <>
            <label className="slim-field"><span>Mensaje para la IA *</span><textarea value={editing.draft.prompt} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, prompt: event.target.value } })} rows={4} placeholder="Resume los leads de la semana en una nota." /></label>
            <label className="slim-field"><span>Modelo (déjalo vacío para usar el actual)</span><input value={editing.draft.model} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, model: event.target.value } })} placeholder="vacío = el modelo que estés usando" /></label>
          </> : <>
            <label className="slim-field"><span>Acción local</span>
              <select value={editing.draft.action} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, action: event.target.value } })}>
                <option value="updates.check">Verificar actualizaciones (updates.check)</option>
                <option value="knowledge.daily-note">Nota diaria (knowledge.daily-note)</option>
              </select>
            </label>
          </>}
          <label className="slim-field"><span>Horario</span>
            <select value={cronPresets.some((p) => p.cron === editing.draft.cron) ? editing.draft.cron : '__custom'} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, cron: event.target.value === '__custom' ? editing.draft.cron || '0 9 * * *' : event.target.value } })}>
              {cronPresets.map((preset) => <option key={preset.label} value={preset.cron}>{preset.label}</option>)}
              <option value="__custom">Otro horario…</option>
            </select>
          </label>
          {!cronPresets.some((p) => p.cron === editing.draft.cron) && <label className="slim-field"><span>Horario a medida — patrón «minuto hora día mes semana»</span><input value={editing.draft.cron} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, cron: event.target.value } })} placeholder="*/20 * * * *  (cada 20 minutos)" /></label>}
          <label className="slim-field"><span>Máximo de ejecuciones (0 = ilimitado)</span><input type="number" min={0} value={editing.draft.max_runs} onChange={(event) => setEditing({ ...editing, draft: { ...editing.draft, max_runs: Math.max(0, Number(event.target.value) || 0) } })} /></label>
        </div>
        <div className="permission-gate-actions">
          <button className="deny" onClick={() => setEditing(null)}>Cancelar</button>
          <button className="allow" onClick={save}>{editing.item ? 'Guardar cambios' : 'Crear automatización'}</button>
        </div>
      </div>
    </div>}
  </div>
}
