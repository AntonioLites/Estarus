//! El seam del proveedor del lazo, port de
//! `Estarus/internal/estarus/agent_provider_adapter.go`: la frontera entre
//! orquestación y un proveedor OpenAI-compatible concreto. Los tests pueden
//! sustituirlo sin acoplar la política del turno a los detalles HTTP/SSE.
//!
//! El proveedor activo (HTTP/SSE sobre los wires) va con F6; aquí solo el
//! contrato que el lazo consume.

use estarus_rules::chat_result::ChatResult;
use estarus_rules::types_chat::{ChatMessage, ChatToolsResult};

use super::turn_context::TurnContext;

/// `agentProviderAdapter`.
pub trait ProviderAdapter {
    /// `Complete`: una llamada sin herramientas.
    fn complete(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        temperature: f64,
        max_tokens: i32,
    ) -> Result<ChatResult, String>;

    /// `CompleteTools`: una llamada con la superficie de herramientas del
    /// turno (`tools = []` sin herramientas; `tool_choice` vacío = auto).
    #[allow(clippy::too_many_arguments)] // misma forma que el Go (7 parámetros + self)
    fn complete_tools(
        &mut self,
        ctx: &TurnContext,
        model: &str,
        messages: &[ChatMessage],
        tools: &[serde_json::Value],
        temperature: f64,
        max_tokens: i32,
        tool_choice: &str,
    ) -> Result<ChatToolsResult, String>;
}
