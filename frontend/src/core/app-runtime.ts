import { listen, type UnlistenFn } from '@tauri-apps/api/event'

/**
 * La superficie de eventos sobre Tauri (`@tauri-apps/api/event`). Replica la
 * forma de la v2 de Wails: el callback recibe el payload directamente y
 * `EventsOn` devuelve una función de des-suscripción. Así los 38 sitios de
 * suscripción NO cambiaron (solo la fuente del objeto `runtime`).
 */
export function appRuntime(): {
  EventsOn?: (name: string, callback: (payload?: any) => void) => () => void
} {
  return {
    EventsOn: (name, callback) => {
      // `listen` es async: si el consumidor se da de baja antes de que llegue
      // el unlisten, lo llamamos en cuanto lo tengamos.
      let unlisten: UnlistenFn | undefined
      let disposed = false
      void listen(name, (event) => callback(event.payload as unknown)).then((fn) => {
        if (disposed) fn()
        else unlisten = fn
      })
      return () => {
        disposed = true
        unlisten?.()
      }
    },
  }
}
