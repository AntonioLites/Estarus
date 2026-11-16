/**
 * Renombres de páginas que ya no existen (S1/S2 del backlog de producto).
 * Los favoritos guardados, los intents del modelo y los intents de proyectos
 * pueden traer nombres viejos: esta es la ÚNICA tabla de traducción — antes
 * había tres copias del mismo saber (App, NewWorkspace y ProjectsView).
 * «automations» no va aquí: no es un renombre, es un redireccionamiento a una
 * pestaña de Ajustes y lo resuelve navigateFromWorkspace (App).
 */
export function normalizeLegacyPage(value: string): string | null {
  if (value === 'ai') return 'home'
  if (value === 'lab' || value === 'sparkdash' || value === 'bench') return 'monitor'
  return null
}
