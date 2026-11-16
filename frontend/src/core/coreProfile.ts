/** Perfiles del motor que entiende el puente (GetAgentCoreProfile / SetAgentCoreProfile). */
export type EngineProfile = 'red' | 'confianza'

/**
 * Normaliza el perfil devuelto por el puente: «confianza»/«trust» (con
 * espacios o mayúsculas) cuentan como confianza; el resto (vacío, «red» o
 * desconocido) es red. Espejo del `coreProfileTrustMode` del backend.
 */
export function normalizeProfile(value: string | null | undefined): EngineProfile {
  const v = String(value ?? '').trim().toLowerCase()
  return v === 'confianza' || v === 'trust' ? 'confianza' : 'red'
}
