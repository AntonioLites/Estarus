/**
 * El bridge entre el frontend y el backend Tauri.
 *
 * Cada método del interface de Wails se convierte en una llamada `invoke` de
 * Tauri con el nombre en snake_case. El Proxy intercepta la propiedad y
 * devuelve una función que llama al comando.
 */
import { invoke } from '@tauri-apps/api/core'

function camelToSnake(s: string): string {
  return s.replace(/([A-Z])/g, (_, c) => '_' + c.toLowerCase())
}

/**
 * Resuelve el bridge del service: un Proxy que intercepta cualquier
 * propiedad y devuelve una función que llama a `invoke`.
 *
 * Uso: `appBridge<IMyBridge>().MyMethod(args)` → `invoke('my_method', {args})`
 */
export function appBridge<T extends object = Record<string, unknown>>(): T {
  return new Proxy({} as T, {
    get(_target, prop: string) {
      return async (...args: unknown[]) => {
        const command = camelToSnake(prop)
        // Tauri pasa los argumentos como un objeto con los nombres de los
        // parámetros del comando. Si el frontend pasa un solo objeto, lo
        // enviamos tal cual; si pasa varios, los empaquetamos.
        if (args.length === 1 && typeof args[0] === 'object' && args[0] !== null) {
          return invoke(command, args[0] as Record<string, unknown>)
        }
        // Sin argumentos: invocar el comando pelado.
        if (args.length === 0) {
          return invoke(command)
        }
        // Varios argumentos posicionales: el caller debe pasar un objeto.
        return invoke(command, { args })
      }
    },
  })
}
