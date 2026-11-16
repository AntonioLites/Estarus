import { useEffect, useState } from 'react'
import { Cloud, Server } from 'lucide-react'
import {
  connectionSnapshot,
  subscribeConnections,
  type GitHubStatusInfo,
  type RemoteStateInfo,
  type ControlConnectionInfo,
} from '../core/connections'
import '../styles/connections.css'

export type ConnectionPage = 'spark' | 'github' | 'control'

export type ConnectionStatus = {
  remote: RemoteStateInfo | null
  github: GitHubStatusInfo | null
  control: ControlConnectionInfo | null
  sparkState: string
  sparkHint: string
  githubState: string
  githubHint: string
  controlState: string
  controlHint: string
}

/**
 * Estado vivo de los dos conectores. El sondeo es COMPARTIDO: sidebar, pastilla
 * Glance y riel del chat se suscriben al mismo, así que Tailscale se consulta
 * una vez cada 30 s (y al momento tras conectar/desconectar).
 */
export function useConnectionStatus(): ConnectionStatus {
  const [state, setState] = useState(connectionSnapshot)

  useEffect(() => subscribeConnections(setState), [])

  const remote = state.remote
  const github = state.github
  const control = state.control

  const connectedHosts = (remote?.hosts ?? []).filter((host) => host.connected)
  const reachableHosts = (remote?.hosts ?? []).filter((host) => host.reachable)
  const tailscaleOn = Boolean(remote?.tailscale?.running)
  const controlOn = Boolean(control?.configured && control?.has_api_key)

  return {
    remote,
    github,
    control,
    sparkState: connectedHosts.length ? 'on' : tailscaleOn && reachableHosts.length ? 'mid' : '',
    sparkHint: connectedHosts.length
      ? connectedHosts[0].name
      : tailscaleOn
        ? reachableHosts.length ? `${reachableHosts.length} disponible${reachableHosts.length === 1 ? '' : 's'}` : 'tailnet activo'
        : 'Tailscale apagado',
    githubState: github?.connected ? 'on' : '',
    githubHint: github?.connected ? github.login || 'conectado' : 'sin conectar',
    controlState: controlOn ? (control?.healthy ? 'on' : 'mid') : '',
    controlHint: controlOn
      ? control?.healthy
        ? 'conectado'
        : 'sin responder'
      : 'sin conectar',
  }
}

/** Botones del sidebar clásico: grupo «Conexiones» con testigo de estado.
 *  GitHub ya no está aquí — se abre desde Herramientas, como las demás. */
export function ConnectionButtons({
  page,
  collapsed,
  onNavigate,
  canSpark = true,
}: {
  page: string
  collapsed: boolean
  onNavigate: (page: ConnectionPage) => void
  canSpark?: boolean
}) {
  const { sparkState, sparkHint, controlState, controlHint } = useConnectionStatus()

  // P2.4: sin el feature `spark` del asiento la entrada no se ofrece (el
  // backend también cierra la puerta, pero no hay que enseñar un botón muerto).
  // «Estarus Control» es conexión núcleo: siempre se ofrece (conectar la IA
  // remota es la puerta de entrada del producto, no un módulo).
  const items: Array<{ id: ConnectionPage; label: string; icon: typeof Server; state: string; hint: string }> = [
    { id: 'control' as ConnectionPage, label: 'Control', icon: Cloud, state: controlState, hint: controlHint },
    ...(canSpark ? [{ id: 'spark' as ConnectionPage, label: 'SSH', icon: Server, state: sparkState, hint: sparkHint }] : []),
  ]

  if (!items.length) return null

  return (
    <nav className="connection-nav" aria-label="Conexiones">
      {!collapsed && <span className="nav-label">Conexiones</span>}
      {items.map((item) => {
        const Icon = item.icon
        return (
          <button
            key={item.id}
            type="button"
            className={page === item.id ? 'active' : ''}
            onClick={() => onNavigate(item.id)}
            title={collapsed ? `${item.label}: ${item.hint}` : item.label}
            aria-label={`${item.label} — ${item.hint}`}
            aria-current={page === item.id ? 'page' : undefined}
          >
            <span className="nav-ico"><Icon size={18} /></span>
            {!collapsed && <span className="connection-nav-text">{item.label}</span>}
            <span className={`conn-dot connection-dot ${item.state}`} />
            {!collapsed && <small className="connection-hint">{item.hint}</small>}
          </button>
        )
      })}
    </nav>
  )
}

/** El conector SSH, en formato compacto para el dock del modo Glance.
 *  (GitHub se abrió fuera: vive en Herramientas.) */
export function GlanceConnectionButtons({
  page,
  onNavigate,
  guardClick,
  canSpark = true,
}: {
  page: string
  onNavigate: (page: ConnectionPage) => void
  guardClick?: (event: { preventDefault: () => void; stopPropagation: () => void }) => boolean
  canSpark?: boolean
}) {
  const { sparkState, sparkHint, controlState, controlHint } = useConnectionStatus()

  const items: Array<{ id: ConnectionPage; label: string; icon: typeof Server; state: string; hint: string }> = [
    { id: 'control' as ConnectionPage, label: 'Control', icon: Cloud, state: controlState, hint: controlHint },
    ...(canSpark ? [{ id: 'spark' as ConnectionPage, label: 'SSH', icon: Server, state: sparkState, hint: sparkHint }] : []),
  ]

  return (
    <>
      {items.map((item) => {
        const Icon = item.icon
        return (
          <button
            key={`glance-${item.id}`}
            type="button"
            className={`glance-conn-btn ${page === item.id ? 'active' : ''}`}
            data-tip={`${item.label}: ${item.hint}`}
            data-tip-edge="end"
            data-label={item.label}
            aria-label={`${item.label} — ${item.hint}`}
            aria-current={page === item.id ? 'page' : undefined}
            onClick={(event) => {
              if (guardClick?.(event)) return
              onNavigate(item.id)
            }}
          >
            <Icon size={15} />
            <span className="glance-conn-label btn-label">{item.label}</span>
            <span className={`conn-dot glance-conn-dot ${item.state}`} />
          </button>
        )
      })}
    </>
  )
}
