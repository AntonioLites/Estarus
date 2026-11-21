/**
 * El updater sobre el plugin oficial de Tauri (`tauri-plugin-updater`):
 * comprobar, descargar con progreso, instalar y relanzar. El endpoint y la
 * clave pública minisign viven en `tauri.conf.json`; el manifiesto firmado
 * (`latest.json`) cuelga del release «latest» del repo.
 *
 * El interruptor de auto-actualización al abrir Estarus vive en localStorage
 * (`estarus_auto_update`): ON por defecto; Ajustes lo apaga para quien
 * prefiera mirar a mano (píldora del topbar → Ajustes).
 */
import { check, type Update } from '@tauri-apps/plugin-updater'
import { relaunch } from '@tauri-apps/plugin-process'

const AUTO_UPDATE_KEY = 'estarus_auto_update'

/** ¿Hay update publicado distinto de la versión instalada? */
export type UpdateInfo = {
  version: string
  notes: string
  /** Baja el instalador (progreso real por trozos) y lo ejecuta. */
  apply: (onProgress: (percent: number) => void) => Promise<void>
}

export async function checkForUpdate(): Promise<UpdateInfo | null> {
  const update: Update | null = await check()
  if (!update) return null
  const notes = (update.body || '').trim()
  return {
    version: update.version,
    notes,
    apply: async (onProgress) => {
      let total = 0
      let downloaded = 0
      await update.downloadAndInstall((event) => {
        switch (event.event) {
          case 'Started':
            total = event.data.contentLength ?? 0
            downloaded = 0
            onProgress(0)
            break
          case 'Progress':
            downloaded += event.data.chunkLength ?? 0
            if (total > 0) {
              onProgress(Math.min(100, Math.round((downloaded * 100) / total)))
            }
            break
          case 'Finished':
            onProgress(100)
            break
        }
      })
    },
  }
}

/** Relanza Estarus tras instalar (el instalador cierra la app antes). */
export function relaunchApp(): Promise<void> {
  return relaunch()
}

/** El interruptor de Ajustes: ON por defecto. */
export function isAutoUpdateEnabled(): boolean {
  try {
    return localStorage.getItem(AUTO_UPDATE_KEY) !== '0'
  } catch {
    return true
  }
}

export function setAutoUpdateEnabled(on: boolean) {
  try {
    localStorage.setItem(AUTO_UPDATE_KEY, on ? '1' : '0')
  } catch {
    /* almacenamiento no disponible: el interruptor no persiste */
  }
}
