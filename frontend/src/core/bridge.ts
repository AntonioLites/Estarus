/**
 * El bridge entre el frontend y el backend Tauri.
 *
 * Cada método del interface de Wails se convierte en una llamada `invoke` de
 * Tauri con el nombre en snake_case. El Proxy intercepta la propiedad y
 * devuelve una función que llama al comando.
 */
import { invoke } from '@tauri-apps/api/core'

// Excepciones donde el snake_case canónico no reproduce el nombre del comando
// registrado en Rust (los acrónimos se escribían pegados en el Go original).
const SNAKE_EXCEPTIONS: Record<string, string> = {
  UseLMStudioModel: 'use_lmstudio_model',
  LoadLMStudioModel: 'load_lmstudio_model',
  StartLMStudioServer: 'start_lmstudio_server',
  SetGitHubToken: 'set_github_token',
  AddGitHubAccount: 'add_github_account',
  UseGitHubAccount: 'use_github_account',
  RemoveGitHubAccount: 'remove_github_account',
  SetGitHubAIAccess: 'set_github_ai_access',
  ImportGitHubProject: 'import_github_project',
  GetGitHubStatus: 'get_github_status',
  ConnectGitHub: 'connect_github',
  DisconnectGitHub: 'disconnect_github',
  ClearGitHubToken: 'clear_github_token',
  OpenGitHubTokenPage: 'open_github_token_page',
  ListGitHubAccounts: 'list_github_accounts',
  ListGitHubRepos: 'list_github_repos',
}

function camelToSnake(s: string): string {
  // CamelToSnake canónico (el que usa Tauri): separa las fronteras de
  // palabra sin romper los acrónimos: «AIB» → «aib», «AIBc» → «ai_bc».
  // La primera mayúscula NO lleva separador (GetCentralitaState →
  // get_centralita_state). Las excepciones de acrónimos irregulares van en
  // la tabla de arriba.
  if (SNAKE_EXCEPTIONS[s]) return SNAKE_EXCEPTIONS[s]
  return s
    .replace(/([A-Z]+)([A-Z][a-z])/g, (_, x: string, y: string) => x + '_' + y)
    .replace(/([a-z0-9])([A-Z])/g, (_, x: string, y: string) => x + '_' + y)
    .toLowerCase()
}

/**
 * Los nombres de los parámetros de cada comando, en el orden posicional con
 * el que el frontend llama al método del bridge. Tauri acepta claves camelCase
 * y las casa con los parámetros snake_case de Rust. Los métodos sin argumentos
 * no necesitan entrada.
 */
const COMMAND_PARAMS: Record<string, readonly string[]> = {
  // F8-II: agente
  SetWorkspaceRoot: ['path'],
  SetChatReasoningEnabled: ['enabled'],
  SetSandboxState: ['enabled'],
  // F8-III (parcial 1): asiento, IA local, plan, todos, logs
  SetAgentWorkspaceRoot: ['path'],
  GetPendingPlan: ['sessionId'],
  ResolveAgentPlanApproval: ['sessionId', 'turnId', 'approve'],
  ListSessionTodos: ['sessionId'],
  ReadSessionLog: ['sessionId', 'kind'],
  SetAIProvider: ['provider'],
  UseLMStudioModel: ['model'],
  LoadLMStudioModel: ['model', 'contextLength'],
  StartEstarusAIServer: ['model', 'contextLength', 'gpuLayers'],
  SetAgentCoreProfile: ['profile'],
  // apariencia, «Modificación», media y previews
  SetAppearanceGlass: ['on'],
  SetEditsEnabled: ['enabled'],
  ReadMediaDataURL: ['path'],
  OpenHTMLPreview: ['html', 'filename'],
  OpenExternalURL: ['url'],
  // F8-III (parcial 2): workspace, instrucciones, skills, hooks
  ListWorkspaceDir: ['path'],
  GetWorkspaceChanges: ['workingDir'],
  SetUserInstructions: ['text'],
  ReadSkill: ['name'],
  SetHooksEnabled: ['enabled'],
  // F8-III (parcial 3): conexiones — remoto, GitHub, proyectos
  ConnectRemote: ['hostID'],
  DisconnectRemote: ['hostID'],
  ProbeRemoteHost: ['hostID'],
  RunRemoteCommand: ['hostID', 'command'],
  AddRemoteHost: ['name', 'host', 'user', 'port', 'keyPath'],
  RemoveRemoteHost: ['hostID'],
  ResolveRemoteHostKey: ['id', 'trust'],
  SetRemoteAIAccess: ['hostID', 'enabled'],
  SetSessionRemoteTarget: ['sessionID', 'hostID', 'remotePath'],
  ClearSessionRemoteTarget: ['sessionID'],
  ListRemoteDir: ['hostID', 'dir'],
  GetRemoteGitStatus: ['hostID', 'dir'],
  SetGitHubToken: ['token'],
  AddGitHubAccount: ['token'],
  UseGitHubAccount: ['accountID'],
  RemoveGitHubAccount: ['accountID'],
  SetGitHubAIAccess: ['enabled'],
  GitProjectPull: ['projectID'],
  GitProjectPush: ['projectID', 'message'],
  ImportGitHubProject: ['repoURL', 'targetDir'],
  ActivateControl: ['key'],
  SetCentralitaConfig: ['baseUrl', 'apiKey', 'modelId', 'displayName'],
  // Centralita: wire, perfiles Spark, verificación y hub local
  SetCentralitaWire: ['wire'],
  SelectCentralitaSparkProfile: ['profileId'],
  DeleteCentralitaSparkProfile: ['profileId'],
  VerifyCentralitaConnection: ['baseUrl', 'apiKey'],
  SetEstarusHubSettings: ['contextLength', 'gpuLayers'],
  SaveModelConfig: ['doc'],
  // El plano de la consola Centralita (admin)
  SetCentralitaGlobalStop: ['stopped'],
  SetCentralitaListenAddr: ['addr'],
  UpsertCentralitaSeat: ['seat'],
  DeleteCentralitaSeat: ['seatId'],
  ResetCentralitaSeatTokens: ['seatId'],
  RotateCentralitaSeatToken: ['seatId'],
  UpsertCentralitaWorker: ['worker'],
  DeleteCentralitaWorker: ['workerId'],
  SetCentralitaWorkerDesiredModel: ['workerId', 'modelId'],
  UpsertCentralitaProfile: ['profile'],
  DeleteCentralitaProfile: ['profileId'],
  // F13: el chat — sesiones y turno
  GetCoworkSession: ['sessionId'],
  CreateCoworkSession: ['title', 'permission'],
  CreateNuevoSession: ['title'],
  RenameCoworkSession: ['sessionID', 'title'],
  ArchiveCoworkSession: ['sessionID'],
  RestoreCoworkSession: ['sessionID'],
  DeleteCoworkSessionPermanently: ['sessionID'],
  SetCoworkSessionTools: ['sessionID', 'tools'],
  SetCoworkSessionMode: ['sessionID', 'mode'],
  SetCoworkSessionPermission: ['sessionID', 'permission'],
  SetCoworkSessionGoalMode: ['sessionID', 'enabled'],
  SendCoworkMessage: ['sessionID', 'prompt', 'permission'],
  ResumeCanceledCoworkTurn: ['sessionID'],
  ReadSessionBitacora: ['sessionID'],
  // F14: las vistas
  SetPluginEnabled: ['name', 'enabled'],
  InstallPluginURL: ['url', 'sha256'],
  RemovePlugin: ['name'],
  AddMarketplace: ['name', 'url'],
  RemoveMarketplace: ['url'],
  RefreshMarketplace: ['name', 'url'],
  ListMarketplacePlugins: ['url'],
  SelectKnowledgeVault: ['path'],
  ReadKnowledgeNote: ['path'],
  SaveKnowledgeNote: ['path', 'content'],
  RenameKnowledgeNote: ['path', 'newTitle'],
  DeleteKnowledgeNote: ['path'],
  LinkKnowledgeMention: ['path', 'targetTitle'],
  SetClipboardText: ['text'],
  SetAutomationEnabled: ['id', 'enabled'],
  DeleteAutomation: ['id'],
  SaveEmpleoProfile: ['profile'],
  EvaluateJobListing: ['request'],
  UpdateEmpleoApplicationStatus: ['id', 'status'],
  DeleteEmpleoApplication: ['id'],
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
        // Posicional: zip de los argumentos con los nombres del comando.
        const params = COMMAND_PARAMS[prop]
        if (params && params.length > 0 && args.length === params.length) {
          const payload: Record<string, unknown> = {}
          params.forEach((name, i) => {
            payload[name] = args[i]
          })
          return invoke(command, payload)
        }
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
        // Varios argumentos posicionales sin tabla: el caller debe pasar un
        // objeto o añadir el método a COMMAND_PARAMS.
        return invoke(command, { args })
      }
    },
  })
}
