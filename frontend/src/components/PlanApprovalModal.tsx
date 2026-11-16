import { Check, ListChecks, X } from 'lucide-react'

export type PlanProposal = {
  objective?: string
  steps?: string[]
  files?: string[]
  raw?: string
}

/**
 * PlanApprovalCard se renderiza dentro del hilo de chat (estilo ZCode): el plan
 * se muestra inline, como parte de la conversación y al ancho del cuadro de
 * escribir, y los botones permanecen hasta que el usuario los acepta o rechaza.
 */
export function PlanApprovalCard({
  plan,
  onApprove,
  onReject,
}: {
  plan: PlanProposal
  onApprove?: () => void
  onReject?: () => void
}) {
  const steps = (plan.steps || []).filter(Boolean)
  const files = (plan.files || []).filter(Boolean)
  const approve = onApprove ?? (() => undefined)
  const reject = onReject ?? (() => undefined)
  return (
    <article className="plan-inline-card" role="region" aria-labelledby="plan-inline-title">
      <header className="plan-inline-header">
        <span className="plan-inline-herald" aria-hidden>
          <ListChecks size={20} />
        </span>
        <div>
          <strong id="plan-inline-title">Plan propuesto</strong>
          <p>Esperando tu aprobación: el agente no tocará archivos hasta que decidas.</p>
        </div>
      </header>

      {plan.objective ? (
        <p className="plan-inline-objective">{plan.objective}</p>
      ) : null}

      {steps.length > 0 && (
        <ol className="plan-inline-steps">
          {steps.map((step, index) => (
            <li key={index}>{step}</li>
          ))}
        </ol>
      )}

      {files.length > 0 && (
        <div className="plan-inline-files">
          <strong className="plan-section-title">Archivos</strong>
          <div className="plan-file-chips">
            {files.map((file, index) => (
              <code key={index} title={file}>{file}</code>
            ))}
          </div>
        </div>
      )}

      {plan.raw && !plan.objective && steps.length === 0 && files.length === 0 ? (
        <div className="plan-inline-raw">
          <pre>{plan.raw}</pre>
        </div>
      ) : null}

      <footer className="plan-inline-actions">
        <button type="button" className="approve" onClick={approve}>
          <Check size={15} />
          Aprobar y ejecutar
        </button>
        <button type="button" className="reject" onClick={reject}>
          <X size={15} />
          Rechazar
        </button>
      </footer>
    </article>
  )
}
