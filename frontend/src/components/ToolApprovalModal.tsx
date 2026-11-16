import { ShieldAlert } from 'lucide-react'

export type ToolApprovalRequest = {
  id: string
  name: string
  title: string
  paths?: string[]
  summary?: string
  // R28: dueño de la aprobación (viaja en el payload del evento, vía
  // emitTurnEvent). Al cambiar de chat se sabe así si la tarjeta pertenece a
  // la sesión que se abre o a la que se deja atrás.
  session_id?: string
}

export function ToolApprovalModal({
  request,
  onAllow,
  onAllowTurn,
  onAllowAlways,
  onDeny,
}: {
  request: ToolApprovalRequest
  onAllow: () => void
  onAllowTurn: () => void
  onAllowAlways?: () => void
  onDeny: () => void
}) {
  const paths = (request.paths || []).filter(Boolean)
  return (
    <div
      className="permission-gate-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="tool-approval-title"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onDeny()
      }}
    >
      <div className="permission-gate">
        <div className="permission-gate-head">
          <span className="permission-gate-icon" aria-hidden>
            <ShieldAlert size={18} />
          </span>
          <div>
            <strong id="tool-approval-title">{request.title || request.name}</strong>
            <p>El agente pide permiso: {request.title || 'usar una herramienta'}. Revisa la ruta antes de continuar.</p>
          </div>
        </div>
        {request.summary && <p className="tool-approval-summary">{request.summary}</p>}
        {paths.length > 0 && (
          <ul className="permission-gate-list">
            {paths.map((path) => (
              <li key={path} title={path}>{path}</li>
            ))}
          </ul>
        )}
        <div className="permission-gate-actions">
          <button type="button" className="allow" onClick={onAllow}>
            Permitir esta herramienta
          </button>
          <button type="button" className="remember" onClick={onAllowTurn}>
            Permitir el resto del turno
          </button>
          {onAllowAlways ? (
            <button
              type="button"
              className="remember"
              data-tip="No volverá a preguntar esta herramienta en este proyecto (se guarda en la lista de permisos)"
              onClick={onAllowAlways}
            >
              Siempre en este proyecto
            </button>
          ) : null}
          <button type="button" className="deny" onClick={onDeny}>
            Denegar
          </button>
        </div>
      </div>
    </div>
  )
}
