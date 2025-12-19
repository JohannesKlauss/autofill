use std::path::PathBuf;
use tower_lsp_server::ls_types::{Position, Range};
use tree_sitter::{Node, Parser, Point};
use anyhow::Result;

pub struct FunctionContext {
    pub file_path: PathBuf,
    pub language_id: String,

    pub signature_text: String,

    pub body_replace_range: Range,

    pub relevant_imports: Vec<String>,
    pub surrounding_context: String,
}

pub struct TsEngine;

impl TsEngine {
    fn create_parser() -> Parser {
        let mut parser = Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            .expect("Error loading typescript grammar");
        parser
    }

    pub fn cursor_is_in_function(&self, source_code: &str, cursor: &Position) -> bool {
        println!("Test from debugger");

        let Some(tree) = Self::create_parser().parse(source_code, None) else {
            return false;
        };

        let root_node = tree.root_node();

        let target = Point {
            row: cursor.line as usize,
            column: cursor.character as usize,
        };

        let Some(mut node) = root_node.descendant_for_point_range(target, target) else {
            return false
        };

        while let Some(parent) = node.parent() {
            match node.kind() {
                "function" | "function_declaration" | "arrow_function" => return self.function_is_empty(&node, source_code),
                _ => node = parent
            }
        }

        false
    }

    pub fn create_function_context(&self, file_path: &str, source_code: &str, cursor: &Position) -> Result<FunctionContext> {
        let tree = Self::create_parser().parse(source_code, None)
            .ok_or_else(|| anyhow::anyhow!("Failed to parse source code"))?;

        let root_node = tree.root_node();

        let target = Point {
            row: cursor.line as usize,
            column: cursor.character as usize,
        };

        let mut node = root_node.descendant_for_point_range(target, target)
            .ok_or_else(|| anyhow::anyhow!("No node found at cursor position"))?;

        // Find the function node
        let mut function_node = None;
        while let Some(parent) = node.parent() {
            match node.kind() {
                "function" | "function_declaration" | "arrow_function" => {
                    function_node = Some(node);
                    break;
                }
                _ => node = parent
            }
        }

        let function_node = function_node
            .ok_or_else(|| anyhow::anyhow!("Cursor is not in a function"))?;

        // Extract signature
        let signature_start = function_node.start_byte();
        let body_node = function_node.child_by_field_name("body")
            .ok_or_else(|| anyhow::anyhow!("Function has no body"))?;
        let signature_end = body_node.start_byte();
        let signature_text = source_code[signature_start..signature_end].trim().to_string();

        // Calculate body replace range (interior of the block)
        let body_start = body_node.start_position();
        let body_end = body_node.end_position();

        let body_replace_range = if body_node.kind() == "statement_block" {
            // For statement blocks, exclude the braces
            Range {
                start: Position {
                    line: body_start.row as u32,
                    character: (body_start.column + 1) as u32,
                },
                end: Position {
                    line: body_end.row as u32,
                    character: (body_end.column.saturating_sub(1)) as u32,
                },
            }
        } else {
            Range {
                start: Position {
                    line: body_start.row as u32,
                    character: body_start.column as u32,
                },
                end: Position {
                    line: body_end.row as u32,
                    character: body_end.column as u32,
                },
            }
        };

        // Extract imports
        let mut relevant_imports = Vec::new();
        let mut cursor = root_node.walk();
        for child in root_node.children(&mut cursor) {
            if child.kind() == "import_statement" {
                let import_text = &source_code[child.byte_range()];
                relevant_imports.push(import_text.to_string());
            }
        }

        // Extract surrounding context (siblings and parent context)
        let mut surrounding_context = String::new();
        if let Some(parent) = function_node.parent() {
            let parent_text = &source_code[parent.byte_range()];
            let lines: Vec<&str> = parent_text.lines().collect();
            surrounding_context = lines.iter()
                .take(10.min(lines.len()))
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
        }

        Ok(FunctionContext {
            file_path: PathBuf::from(file_path),
            language_id: "typescript".to_string(),
            signature_text,
            body_replace_range,
            relevant_imports,
            surrounding_context,
        })
    }

    fn function_is_empty(&self, node: &Node, source_code: &str) -> bool {
        if let Some(body) = node.child_by_field_name("body") {
            return Self::is_block_empty(&body, source_code);
        }

        false
    }

    fn is_block_empty(block_node: &Node, source_code: &str) -> bool {
        if block_node.kind() != "statement_block" {
            return false;
        }

        let mut cursor = block_node.walk();
        let children: Vec<_> = block_node.children(&mut cursor).collect();

        for child in children {
            match child.kind() {
                "{" | "}" => continue,
                _ => {
                    let text = &source_code[child.byte_range()];

                    if !text.trim().is_empty() {
                        return false;
                    }
                }
            }
        }

        true
    }
}