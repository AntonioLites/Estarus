// Sidecar de Pi para Estarus. Lo lanza Estarus.exe como proceso hijo (node) y
// le pasa 1 JSON por stdin, responde 1 JSON por stdout. Usa el paquete fijado
// @earendil-works/pi-ai (la capa unificada de wires de Pi), no el bucle.
// El lazo de turnos lo pone Estarus (core_turn.rs); aquí solo la llamada.
import { complete } from "@earendil-works/pi-ai/compat";

const raw = await new Promise((resolve) => {
  let buf = "";
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (c) => (buf += c));
  process.stdin.on("end", () => resolve(buf));
});

const req = JSON.parse(raw);

// Pi trabaja con (model, context, options). El model lo construimos desde el
// baseUrl + id para que el wire sea OpenAI-compatible (Ollama / LM Studio / …).
// `input`/`reasoning`/los límites son obligatorios: la SDK los lee sin guardas.
const model = {
  id: req.model,
  name: req.model,
  api: "openai-completions",
  provider: "openai",
  baseUrl: req.server_url,
  apiKey: req.auth || undefined,
  input: ["text"],
  reasoning: req.reasoning_enabled !== false,
  contextWindow: req.context_window || 32000,
  maxTokens: req.max_tokens || 4096,
  cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
};
const context = {
  systemPrompt: undefined,
  messages: req.messages || [],
  // `normalizeContext` lee las tools de `context.tools` (las mete en el mensaje
  // de sistema inicial); `options.tools` la SDK lo ignora. Por eso van aquí.
  tools: (req.tools && req.tools.length) ? req.tools : undefined,
};
const options = {
  temperature: req.temperature,
  maxTokens: req.max_tokens,
  // `getClientApiKey` quiere un string no vacío: si no hay token, uno literal
  // para los motores locales (Ollama / LM Studio) que no lo validan.
  apiKey: req.auth || "not-needed",
};
if (req.tools && req.tools.length) {
  options.toolChoice = req.tool_choice || "auto";
}

const msg = await complete(model, context, options);

// Aplanamos la forma de Pi (content = bloques) a chat-completions, que es lo
// que parsea el lazo de Estarus (parse_chat_completions_result).
let content = "";
let reasoning = "";
const toolCalls = [];
for (const block of msg?.content ?? []) {
  if (block?.type === "text") content += block.text ?? "";
  else if (block?.type === "thinking") reasoning += block.thinking ?? block.text ?? "";
  else if (block?.type === "toolCall")
    toolCalls.push({
      id: block.id || `call_${toolCalls.length}`,
      type: "function",
      function: {
        name: block.name,
        arguments:
          typeof block.arguments === "string"
            ? block.arguments
            : JSON.stringify(block.arguments ?? {}),
      },
    });
}

// `parse_chat_completions_result` y el `PiResponse` del provider leen
// `usage.prompt_tokens`/`completion_tokens`; la forma nativa de Pi es
// `input`/`output`. Los mapeamos para no perder el conteo.
const u = msg?.usage ?? {};
const out = {
  choices: [
    {
      message: { role: "assistant", content, reasoning_content: reasoning, tool_calls: toolCalls },
      finish_reason: msg?.stopReason ?? "stop",
    },
  ],
  usage: {
    prompt_tokens: u.input ?? 0,
    completion_tokens: u.output ?? 0,
  },
};

process.stdout.write(JSON.stringify(out));
