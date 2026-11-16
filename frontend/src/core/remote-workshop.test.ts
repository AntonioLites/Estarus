import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  lastRemoteDir,
  rememberRemoteDir,
  requestFilesTabOpen,
  requestRemoteWorkshopHere,
  setRemoteWorkshopContext,
  setRemoteWorkshopPickHandler,
  subscribeFilesTabOpen,
  subscribeRemoteHosts,
  subscribeRemoteWorkshopContext,
  updateRemoteHosts,
} from './remote-workshop'

// El entorno node de vitest no trae localStorage: uno mínimo en memoria.
const memoryStore = new Map<string, string>()
vi.stubGlobal('localStorage', {
  getItem: (key: string) => memoryStore.get(key) ?? null,
  setItem: (key: string, value: string) => void memoryStore.set(key, value),
  removeItem: (key: string) => void memoryStore.delete(key),
})

afterEach(() => {
  setRemoteWorkshopContext(null)
  setRemoteWorkshopPickHandler(null)
  updateRemoteHosts(null)
})

describe('remote-workshop store', () => {
  it('publica el contexto y avisa a los suscriptores', () => {
    const seen: Array<string | null> = []
    const off = subscribeRemoteWorkshopContext((next) => seen.push(next?.hostID ?? null))
    setRemoteWorkshopContext({ sessionID: 's1', hostID: 'h1', hostName: 'Nano', dir: '/srv' })
    setRemoteWorkshopContext({ sessionID: 's1', hostID: 'h1', hostName: 'Nano', dir: '/srv' })
    expect(seen).toEqual([null, 'h1']) // el duplicado no re-emita
    setRemoteWorkshopContext(null)
    expect(seen).toEqual([null, 'h1', null])
    off()
  })

  it('enruta «Usar aquí» con máquina y carpeta', () => {
    const calls: Array<[string, string]> = []
    setRemoteWorkshopPickHandler((hostID, dir) => calls.push([hostID, dir]))
    requestRemoteWorkshopHere('h2', '/srv/app')
    requestRemoteWorkshopHere('h2', '/srv/app2')
    expect(calls).toEqual([['h2', '/srv/app'], ['h2', '/srv/app2']])
    setRemoteWorkshopPickHandler(null)
    requestRemoteWorkshopHere('h2', '/nada') // sin handler: no lanza
  })

  it('mantiene la lista de máquinas conectadas', () => {
    const seen: number[] = []
    const off = subscribeRemoteHosts((hosts) => seen.push(hosts.length))
    updateRemoteHosts([
      { id: 'h1', name: 'Nano', connected: true, aiAccess: true },
      { id: 'h2', name: 'VPS', connected: true, aiAccess: false },
    ])
    expect(seen).toEqual([0, 2])
    updateRemoteHosts(null) // al desmontar el chat: lista vacía
    expect(seen).toEqual([0, 2, 0])
    off()
  })

  it('avisa cuando piden abrir la pestaña Archivos', () => {
    const onOpen = vi.fn()
    const off = subscribeFilesTabOpen(onOpen)
    requestFilesTabOpen()
    expect(onOpen).toHaveBeenCalledTimes(1)
    off()
    requestFilesTabOpen()
    expect(onOpen).toHaveBeenCalledTimes(1)
  })

  it('recuerda la última carpeta por máquina', () => {
    expect(lastRemoteDir('h1')).toBe('')
    rememberRemoteDir('h1', '/home/antonio/proyecto')
    expect(lastRemoteDir('h1')).toBe('/home/antonio/proyecto')
    rememberRemoteDir('h1', '') // vacío: no pisa lo guardado
    expect(lastRemoteDir('h1')).toBe('/home/antonio/proyecto')
  })
})
