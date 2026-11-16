/**
 * El taller remoto, compartido entre el chat (dueño de la sesión) y los paneles
 * laterales. El chat publica el destino cuando cambia (ssh_target de la sesión)
 * y los manejadores que aplican «Usar aquí» / «Usar en un chat»; el lateral del
 * chat puede así enseñar las carpetas del equipo y pedir el cambio sin bajar
 * hasta App ni duplicar el estado.
 */

export type RemoteWorkshopContext = {
  sessionID: string
  hostID: string
  hostName: string
  dir: string
}

/** Resumen de una máquina SSH para los paneles que no tienen el estado entero. */
export type RemoteHostSummary = {
  id: string
  name: string
  connected: boolean
  aiAccess: boolean
}

let context: RemoteWorkshopContext | null = null
let pickHandler: ((hostID: string, dir: string) => void) | null = null
let hosts: RemoteHostSummary[] = []
const watchers = new Set<(next: RemoteWorkshopContext | null) => void>()
const hostWatchers = new Set<(next: RemoteHostSummary[]) => void>()
const filesTabWatchers = new Set<() => void>()

function sameContext(a: RemoteWorkshopContext | null, b: RemoteWorkshopContext | null): boolean {
  if (a === b) return true
  if (!a || !b) return false
  return a.sessionID === b.sessionID && a.hostID === b.hostID && a.dir === b.dir
}

export function setRemoteWorkshopContext(next: RemoteWorkshopContext | null): void {
  if (sameContext(context, next)) return
  context = next
  watchers.forEach((emit) => emit(context))
}

export function subscribeRemoteWorkshopContext(emit: (next: RemoteWorkshopContext | null) => void): () => void {
  watchers.add(emit)
  emit(context)
  return () => {
    watchers.delete(emit)
  }
}

/** El chat registra quién aplica «Usar aquí» desde el explorador (o null al desmontar). */
export function setRemoteWorkshopPickHandler(handler: ((hostID: string, dir: string) => void) | null): void {
  pickHandler = handler
}

/** El explorador remoto pide trabajar en esa carpeta del equipo. */
export function requestRemoteWorkshopHere(hostID: string, dir: string): void {
  pickHandler?.(hostID, dir)
}

/** El chat publica las máquinas (conectadas primero); null al desmontar. */
export function updateRemoteHosts(next: RemoteHostSummary[] | null): void {
  hosts = next ?? []
  hostWatchers.forEach((emit) => emit(hosts))
}

export function subscribeRemoteHosts(emit: (next: RemoteHostSummary[]) => void): () => void {
  hostWatchers.add(emit)
  emit(hosts)
  return () => {
    hostWatchers.delete(emit)
  }
}

/** Pedir al lateral que salte a la pestaña «Archivos». */
export function requestFilesTabOpen(): void {
  filesTabWatchers.forEach((emit) => emit())
}

export function subscribeFilesTabOpen(emit: () => void): () => void {
  filesTabWatchers.add(emit)
  return () => {
    filesTabWatchers.delete(emit)
  }
}

/** Última carpeta usada por máquina: al reabrir el taller se vuelve a ella. */
export function rememberRemoteDir(hostID: string, dir: string): void {
  if (hostID && dir) localStorage.setItem(`estarus_remote_last_dir::${hostID}`, dir)
}

export function lastRemoteDir(hostID: string): string {
  return localStorage.getItem(`estarus_remote_last_dir::${hostID}`) || ''
}
