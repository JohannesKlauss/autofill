use tokio::process::{Child, ChildStdout, Command};
use crate::ts::FunctionContext;
use anyhow::Result;

pub struct OpenCodeClient;

impl OpenCodeClient {
    pub(crate) fn generate_code(&self, ctx: &FunctionContext) -> Result<Child> {
        let prompt = Self::build_prompt(ctx);

        Ok(Command::new("opencode")
            //.args(&["run", prompt.as_str(), "--file", ctx.file_path.to_str().unwrap()])
            .args(&["run", "Explain goroutines"])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?)
    }

    fn build_prompt(ctx: &FunctionContext) -> String {
        format!(
            r#"Implement the function body.

Rules:
- Output ONLY the code that goes INSIDE the function body.
- Do NOT include the function signature.
- Do NOT include Markdown fences.
- Use the existing imports and existing project conventions.

File: {file}
Language: {language}

Function signature:
{signature}

Relevant imports:
{imports}

Surrounding context:
{context}
"#,
            file = ctx.file_path.display(),
            language = ctx.language_id,
            signature = ctx.signature_text,
            imports = ctx.relevant_imports.join("\n"),
            context = ctx.surrounding_context,
        )
    }
}