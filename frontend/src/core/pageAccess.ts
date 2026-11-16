/**
 * Puerta de acceso a las páginas (P2.3/P2.4, revisada tras el aviso
 * «todas las herramientas deben de estar disponibles siempre»).
 *
 * Estarus es una app de escritorio monousuario: el asiento local es siempre
 * administrador (AccountStore.Start fija el rol) y ninguna página puede
 * quedar oculta por features de asiento. El control de acceso real de
 * Estarus Control vive en las claves/cuotas del gateway, no en esta capa;
 * la gestión de la consola Centralita (escribir el plano) sigue protegida
 * en el backend por requirePlaneAdmin.
 */

export type EntitlementsLike = { role: string; features: string[] }

/** Mapeo herramienta → módulo que requeriría en un futuro despliegue
 *  multiusuario. Hoy ninguna página local se peaja; se conserva como
 *  documentación y para la pantalla de Centralita. */
export const PAGE_REQUIRED_FEATURE: Record<string, string> = {
  leads: 'leads',
  video: 'video',
  empleo: 'empleo',
  usage: 'usage',
  monitor: 'monitor',
  centralita: 'centralita',
  library: 'library',
  projects: 'projects',
  spark: 'spark',
  github: 'github',
}

export function canAccessPage(_page: string, _ent: EntitlementsLike): boolean {
  // Herramientas siempre disponibles en el equipo local: ni el rol ni los
  // features del bridge pueden ocultar páginas.
  return true
}

/** El botón de conexiones (sidebar, Glance, riel del chat) se ofrece
 *  siempre: sin peaje local no hay puerta que esconder. */
export function canOpenConnectionPage(_kind: 'spark' | 'github', _ent: EntitlementsLike): boolean {
  return true
}
