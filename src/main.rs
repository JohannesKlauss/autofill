mod ts;
mod open_code;

use dashmap::DashMap;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tower_lsp_server::jsonrpc::Result;
use tower_lsp_server::ls_types::*;
use tower_lsp_server::{Client, LanguageServer, LspService, Server};
use crate::open_code::OpenCodeClient;
use crate::ts::TsEngine;

struct Backend {
    client: Client,
    documents: DashMap<Uri, String>,
    ts_engine: TsEngine,
    open_code_client: OpenCodeClient
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            documents: DashMap::new(),
            ts_engine: TsEngine,
            open_code_client: OpenCodeClient,
        }
    }
}

impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            server_info: Some(ServerInfo {
                name: "autofill-lsp".to_string(),
                version: Some("0.1.0".to_string())
            }),
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::FULL)),
                code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
                execute_command_provider: Some(ExecuteCommandOptions {
                    commands: vec!["opencode.implementFunction".to_string()],
                    ..Default::default()
                }),
                ..ServerCapabilities::default()
            }
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "server initialized!")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.documents.insert(params.text_document.uri, params.text_document.text);
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        if let Some(last) = params.content_changes.last() {
            self.documents.insert(params.text_document.uri, last.text.clone());
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        self.documents.remove(&params.text_document.uri);
    }

    async fn code_action(&self, params: CodeActionParams) -> Result<Option<Vec<CodeActionOrCommand>>> {
        let uri = params.text_document.uri.clone();
        let cursor = params.range.start;
        let Some(source_code) = self.documents.get(&uri).map(|e| e.value().clone()) else {
            return Ok(None)
        };

        if !self.ts_engine.cursor_is_in_function(&source_code, &cursor) {
            return Ok(None)
        }

        let action = CodeAction {
            title: "Implement function with OpenCode".to_string(),
            kind: Some(CodeActionKind::SOURCE),
            command: Some(Command {
                title: "Implement function with OpenCode".to_string(),
                command: "opencode.implementFunction".to_string(),
                arguments: Some(vec![
                    json!({"uri": uri, "position": cursor})
                ])
            }),
            ..CodeAction::default()
        };

        Ok(Some(vec![CodeActionOrCommand::CodeAction(action)]))
    }

    async fn execute_command(&self, params: ExecuteCommandParams) -> Result<Option<serde_json::Value>> {
        if params.command != "opencode.implementFunction" {
            return Ok(None);
        }

        let Some(arg0) = params.arguments.get(0) else { return Ok(None); };

        // parse args
        let uri: Uri = serde_json::from_value(arg0.get("uri").cloned().unwrap()).unwrap();
        let cursor: Position = serde_json::from_value(arg0.get("position").cloned().unwrap()).unwrap();

        let Some(source_code) = self.documents.get(&uri).map(|e| e.value().clone()) else {
            return Ok(None);
        };

        if !self.ts_engine.cursor_is_in_function(&source_code, &cursor) {
            return Ok(None);
        }

        let Ok(ctx) = self.ts_engine.create_function_context(uri.as_str(), &source_code, &cursor) else {
            return Ok(None);
        };

        self.client
            .log_message(MessageType::INFO, "Created context for function")
            .await;

        let mut child = self.open_code_client.generate_code(&ctx).unwrap();

        self.client
            .log_message(MessageType::INFO, "Generate code")
            .await;

        let stdout = child.stdout.take().unwrap();
        let mut reader = BufReader::new(stdout).lines();

        self.client
            .log_message(MessageType::INFO, "Get reader")
            .await;

        while let Some(line) = reader.next_line().await.unwrap() {
            self.client
                .log_message(MessageType::INFO, line)
                .await;
        }

        child.wait().await.expect("TODO: panic message");

        Ok(None)
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| Backend::new(client));
    Server::new(stdin, stdout, socket).serve(service).await;
}