import { Events } from '@wailsio/runtime'

/**
 * Replica la superficie de v2 `runtime.EventsOn` (callback recibe el payload
 * directamente) sobre el runtime oficial de Wails v3, donde el callback recibe
 * un objeto `event` con la carga en `event.data`. Así los 38 sitios de
 * suscripción NO cambian (solo la fuente del objeto `runtime`).
 */
export function wailsRuntime(): {
  EventsOn?: (name: string, callback: (payload?: any) => void) => () => void
} {
  return {
    EventsOn: (name, callback) => Events.On(name, (event) => callback(event.data)),
  }
}
