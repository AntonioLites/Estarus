import * as AppBindings from '../../bindings/estarus.local/core/internal/estarus/app'

/**
 * Resuelve el servicio App ligado de Wails v3 (bindings generadas por
 * `wails3 generate bindings`). En v3 ya no hay `window.go`: los métodos se
 * invocan via `Call.ByID` expuesto por @wailsio/runtime.
 */
export function appBridge<T = Record<string, unknown>>(): T | undefined {
  return (AppBindings as unknown) as T
}
