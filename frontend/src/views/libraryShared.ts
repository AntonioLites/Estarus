/** Piezas comunes de la Biblioteca: tipos, puente y colores por tipo de nota.
 *  Las comparten la vista clásica (LibraryView) y la Constelación (StellarLibrary). */

import { appBridge } from '../core/bridge'

export type KnowledgeNode = {
  id: string
  title: string
  path: string
  folder: string
  kind: string
  tags: string[]
  aliases?: string[]
  modified: string
  size: number
  preview: string
}
export type KnowledgeEdge = { source: string; target: string }
export type KnowledgeMention = { source: string; target: string }
export type KnowledgeGraph = { vault_path: string; nodes: KnowledgeNode[]; edges: KnowledgeEdge[]; mentions?: KnowledgeMention[] }
export type KnowledgeDocument = { path: string; title: string; content: string }

/** Manija que las vistas le regalan a la portada para el quick switcher. */
export type LibraryOpenApi = {
  open: (node: KnowledgeNode) => void
  openTitle: (raw: string) => void
}

export type KnowledgeBridge = {
  GetKnowledgeGraph: () => Promise<KnowledgeGraph>
  SelectKnowledgeVault: () => Promise<KnowledgeGraph>
  ReadKnowledgeNote: (path: string) => Promise<KnowledgeDocument>
  SaveKnowledgeNote: (path: string, content: string) => Promise<void>
  CreateKnowledgeNote: (request: { title: string; folder: string; kind: string; content: string }) => Promise<KnowledgeDocument>
  OpenKnowledgeInObsidian: (path: string) => Promise<void>
  // Renombra y reescribe los [[enlaces]] entrantes (cascada al estilo Obsidian).
  RenameKnowledgeNote?: (path: string, newTitle: string) => Promise<KnowledgeDocument>
  // Muevi la nota a «.Trash» de la bóveda (borrado recuperable, no Obsidian).
  DeleteKnowledgeNote?: (path: string) => Promise<void>
  // Convierte la primera mención pelada de `targetTitle` na nota nun [[enllaz]] real.
  LinkKnowledgeMention?: (path: string, targetTitle: string) => Promise<void>
  // Escribe testo plano nel portapapeles pel camín nativo de Windows
  // (OpenClipboard/SetClipboardData). Hace falta cuando WebView2 nun cuenta
  // el clic como activación de usuario y el API asíncrono nun llega.
  SetClipboardText?: (text: string) => Promise<void>
  // Abre (o crea si falta) la nota del día na carpeta «Diario», al estilo
  // «Daily notes» de Obsidian: un fichero por jornada, nomáo cola data ISO.
  OpenDailyNote?: () => Promise<KnowledgeDocument>
  // Cifres globales de la bóveda (ficheros .md visibles, pallabres y
  // caracteres no-blancos) pa la barra de estado de la Biblioteca.
  GetVaultStats?: () => Promise<VaultStats>
}

/** Lo que cuenta GetVaultStats: les tres cifres de la barra de estado. */
export type VaultStats = { files: number; words: number; chars: number }

export function knowledgeBridge(): KnowledgeBridge | undefined {
  return appBridge<KnowledgeBridge>()
}

export const kindColors: Record<string, string> = {
  core: '#ffffff',
  persona: '#f2bb54',
  proyecto: '#8c72ff',
  modulo: '#ff7d67',
  ia: '#51d9b5',
  biblioteca: '#78a1ff',
  coleccion: '#d991ff',
  video: '#ff8b76',
  lead: '#5ee0bd',
  nota: '#9ca7bd',
}

export function colorForKind(kind: string) {
  return kindColors[kind] || '#9ca7bd'
}

export function hashValue(value: string) {
  let hash = 2166136261
  for (let index = 0; index < value.length; index++) {
    hash ^= value.charCodeAt(index)
    hash = Math.imul(hash, 16777619)
  }
  return Math.abs(hash)
}
