//! Espejo 1:1 de `internal/estaruscore/rules/types_chat.go`.

use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatImageURL {
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatContentPart {
    #[serde(rename = "type")]
    pub part_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<ChatImageURL>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    pub parts: Vec<ChatContentPart>,
    pub name: String,
    pub tool_call_id: String,
    pub tool_calls: Vec<ChatToolCall>,
}

impl Serialize for ChatMessage {
    /// En el wire chat-completions el content de un tool_result debe seguir
    /// siendo string; los demás con partes van como array.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("role", &self.role)?;
        if !self.parts.is_empty() {
            if self.role == "tool" {
                map.serialize_entry("content", &self.text_content())?;
            } else {
                map.serialize_entry("content", &self.parts)?;
            }
        } else if !self.content.trim().is_empty() {
            map.serialize_entry("content", &self.content)?;
        }
        if !self.name.is_empty() {
            map.serialize_entry("name", &self.name)?;
        }
        if !self.tool_call_id.is_empty() {
            map.serialize_entry("tool_call_id", &self.tool_call_id)?;
        }
        if !self.tool_calls.is_empty() {
            map.serialize_entry("tool_calls", &self.tool_calls)?;
        }
        map.end()
    }
}

impl ChatMessage {
    pub fn text_content(&self) -> String {
        if !self.content.trim().is_empty() {
            return self.content.clone();
        }
        let mut partes: Vec<&str> = Vec::new();
        for part in &self.parts {
            if part.part_type == "text" {
                if let Some(t) = &part.text {
                    if !t.is_empty() {
                        partes.push(t);
                    }
                }
            }
        }
        partes.join("\n")
    }

    pub fn extra_vision_tokens(&self) -> i32 {
        let mut n = 0;
        for part in &self.parts {
            if part.part_type == "image_url" {
                n += 800;
            }
        }
        n
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub index: i32,
    pub function: ChatToolCallFunction,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChatToolCallFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatToolsResult {
    pub content: String,
    pub reasoning: String,
    pub tool_calls: Vec<ChatToolCall>,
    pub finish_reason: String,
    pub streamed_write_preview: bool,
    pub spark_diag: crate::sparkcontrol_diag::SparkControlDiag,
    /// runes que'l motor REALMENTE produxó esta ronda (conteñíu +
    /// razonamientu + args de les llamaes, midíes nel wire, non el testu que
    /// quedó tres los saneaos).
    pub generated_runes: i32,
    /// usu reportáu pol motor (bloque usage del wire) cuando esiste; 0 = non
    /// reportáu y el caller estima. Los graba SOLO el despachador.
    pub prompt_tokens: i32,
    pub completion_tokens: i32,
}

/// rexistru compartíu de mensaxe de conversación (treslladáu a core pa que
/// los predicíos puros d'intención de turnu operen sobre la historia ensin
/// ciclu).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CoworkMessage {
    pub id: String,
    /// user | assistant | tool
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    /// diffs/códigu UI; nun vuelve al modelo
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    /// preview UI de la ferramienta (comando/ruta); Acciones
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_title: Option<String>,
    /// data URLs UI (captures de screenshot/capture_app)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    pub created_at: String,
}

/// entrada de la llista de xeres (paridá ZCode tasks-index).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodoItem {
    pub content: String,
    /// pending | in_progress | completed
    pub status: String,
    pub priority: String,
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_message_marshal_json_ramas() {
        let tool = ChatMessage {
            role: "tool".to_string(),
            tool_call_id: "c1".to_string(),
            parts: vec![
                ChatContentPart {
                    part_type: "text".to_string(),
                    text: Some("hola".to_string()),
                    image_url: None,
                },
                ChatContentPart {
                    part_type: "image_url".to_string(),
                    text: None,
                    image_url: Some(ChatImageURL {
                        url: "data:image/png;base64,AAA".to_string(),
                    }),
                },
            ],
            ..Default::default()
        };
        let v = serde_json::to_value(&tool).unwrap();
        assert_eq!(v["content"], "hola");
        assert_eq!(v["tool_call_id"], "c1");
        assert!(v.get("parts").is_none());

        let user = ChatMessage {
            role: "user".to_string(),
            parts: vec![ChatContentPart {
                part_type: "text".to_string(),
                text: Some("uno".to_string()),
                image_url: None,
            }],
            ..Default::default()
        };
        let v = serde_json::to_value(&user).unwrap();
        let arr = v["content"].as_array().expect("array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["text"], "uno");

        let solo = ChatMessage {
            role: "assistant".to_string(),
            content: "  hola  ".to_string(),
            ..Default::default()
        };
        let v = serde_json::to_value(&solo).unwrap();
        assert_eq!(v["content"], "  hola  ");

        let vacio = ChatMessage {
            role: "user".to_string(),
            ..Default::default()
        };
        let v = serde_json::to_value(&vacio).unwrap();
        assert!(v.get("content").is_none());
        for k in ["name", "tool_call_id", "tool_calls"] {
            assert!(v.get(k).is_none(), "{k} no debe aparecer vacío");
        }

        let call = crate::tool_parse::build_chat_tool_call("read_file", r#"{"path":"a"}"#, 0);
        let nombrado = ChatMessage {
            role: "assistant".to_string(),
            name: "modelo".to_string(),
            tool_calls: vec![call],
            ..Default::default()
        };
        let v = serde_json::to_value(&nombrado).unwrap();
        assert_eq!(v["name"], "modelo");
        let llamadas = v["tool_calls"].as_array().expect("array");
        assert_eq!(llamadas.len(), 1);
    }

    #[test]
    fn test_chat_message_text_content_y_extra_vision_tokens() {
        let plano = ChatMessage {
            content: " plano ".to_string(),
            ..Default::default()
        };
        assert_eq!(plano.text_content(), " plano ");
        let m = ChatMessage {
            parts: vec![
                ChatContentPart {
                    part_type: "text".to_string(),
                    text: Some("uno".to_string()),
                    image_url: None,
                },
                ChatContentPart {
                    part_type: "image_url".to_string(),
                    text: None,
                    image_url: Some(ChatImageURL {
                        url: "x".to_string(),
                    }),
                },
                ChatContentPart {
                    part_type: "text".to_string(),
                    text: None,
                    image_url: None,
                },
                ChatContentPart {
                    part_type: "text".to_string(),
                    text: Some("dos".to_string()),
                    image_url: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(m.text_content(), "uno\ndos");
        assert_eq!(ChatMessage::default().text_content(), "");
        assert_eq!(m.extra_vision_tokens(), 800);
        let dos = ChatMessage {
            parts: vec![
                ChatContentPart {
                    part_type: "image_url".to_string(),
                    text: None,
                    image_url: None,
                },
                ChatContentPart {
                    part_type: "image_url".to_string(),
                    text: None,
                    image_url: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(dos.extra_vision_tokens(), 1600);
        let solo = ChatMessage {
            content: "solo texto".to_string(),
            ..Default::default()
        };
        assert_eq!(solo.extra_vision_tokens(), 0);
    }
}
