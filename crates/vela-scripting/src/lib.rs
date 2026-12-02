//! Lua gameplay scripting runtime.

use mlua::{Lua, LuaOptions, StdLib};
use vela_core::EntityId;
use vela_scene::Transform;

#[derive(Debug, thiserror::Error)]
pub enum ScriptError {
    #[error("Lua error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("script error at line {line}: {message}")]
    Runtime { line: u32, message: String },
}

pub struct ScriptRuntime {
    lua: Lua,
}

impl Default for ScriptRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptRuntime {
    pub fn new() -> Self {
        let lua = Lua::new_with(StdLib::ALL_SAFE, LuaOptions::default()).expect("Lua runtime");
        Self { lua }
    }

    pub fn execute(&self, source: &str) -> Result<(), ScriptError> {
        self.lua.load(source).exec().map_err(ScriptError::from)
    }

    pub fn has_function(&self, name: &str) -> bool {
        self.lua
            .globals()
            .get::<mlua::Value>(name)
            .is_ok_and(|value| matches!(value, mlua::Value::Function(_)))
    }

    pub fn call_start(&self) -> Result<(), ScriptError> {
        if !self.has_function("on_start") {
            return Ok(());
        }
        let function: mlua::Function = self.lua.globals().get("on_start")?;
        function.call::<()>(()).map_err(ScriptError::from)
    }

    pub fn call_update(&self, entity: EntityId, delta: f32) -> Result<(), ScriptError> {
        let function: mlua::Function = self.lua.globals().get("on_update")?;
        function
            .call::<()>((entity.0, delta))
            .map_err(ScriptError::from)
    }
}

/// Minimal example used by the runtime smoke test.
pub fn example_script() -> &'static str {
    r#"
function on_start()
    print("Game started")
end

function on_update(entity, delta)
    _G.last_delta = delta
end
"#
}

pub fn transform_translation(transform: &Transform) -> glam::Vec3 {
    transform.translation
}

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
}

/// One problem found in a script.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptDiagnostic {
    /// The one-based line the problem was found on.
    pub line: u32,
    /// The message, without the file name and the line number.
    pub message: String,
    pub severity: DiagnosticSeverity,
}

/// Compiles a script without running it and reports the problems it finds.
///
/// The source is compiled with the name `script`, so a syntax error reads
/// `script:12: '=' expected near '='`. The line number is taken from that message.
pub fn diagnose(source: &str) -> Vec<ScriptDiagnostic> {
    let lua = Lua::new_with(StdLib::ALL_SAFE, LuaOptions::default()).expect("Lua runtime");
    match lua.load(source).set_name("script").into_function() {
        Ok(_) => Vec::new(),
        Err(error) => {
            let text = error.to_string();
            let (line, message) = split_location(&text);
            vec![ScriptDiagnostic {
                line,
                message,
                severity: DiagnosticSeverity::Error,
            }]
        }
    }
}

/// Turns a runtime error into a diagnostic with the line it happened on.
///
/// The Lua runtime reports the location inside the message, so the same splitter is
/// used as for the syntax errors.
pub fn runtime_diagnostic(error: &ScriptError) -> ScriptDiagnostic {
    let text = error.to_string();
    let (line, message) = split_location(&text);
    ScriptDiagnostic {
        line,
        message,
        severity: DiagnosticSeverity::Error,
    }
}

/// Splits `[string "script"]:12: message` into the line number and the message.
///
/// The chunk name is not always the same shape, so the line is found by looking for the
/// first `:<digits>:` in the text.
fn split_location(text: &str) -> (u32, String) {
    let bytes = text.as_bytes();
    let mut line = 1;
    let mut message = text.to_owned();
    for index in 0..bytes.len() {
        if bytes[index] != b':' {
            continue;
        }
        let digits_start = index + 1;
        let mut digits_end = digits_start;
        while digits_end < bytes.len() && bytes[digits_end].is_ascii_digit() {
            digits_end += 1;
        }
        if digits_end == digits_start || digits_end >= bytes.len() || bytes[digits_end] != b':' {
            continue;
        }
        if let Ok(parsed) = text[digits_start..digits_end].parse::<u32>() {
            line = parsed;
            message = text[digits_end + 1..].trim().to_owned();
            break;
        }
    }
    let message = message.trim_start_matches("syntax error:").trim();
    let message = if message.is_empty() {
        text.to_owned()
    } else {
        message.to_owned()
    };
    (line, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_script_exposes_update_hook() {
        let runtime = ScriptRuntime::new();
        runtime.execute(example_script()).unwrap();
        assert!(runtime.has_function("on_start"));
        assert!(runtime.has_function("on_update"));
        runtime.call_start().unwrap();
        runtime.call_update(EntityId(1), 1.0 / 60.0).unwrap();
    }

    #[test]
    fn a_valid_script_has_no_diagnostics() {
        assert!(diagnose(example_script()).is_empty());
    }

    #[test]
    fn a_syntax_error_reports_the_line() {
        let diagnostics = diagnose("local x = 1\nlocal y = =\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].severity, DiagnosticSeverity::Error);
        assert_eq!(diagnostics[0].line, 2);
        assert!(!diagnostics[0].message.is_empty());
    }

    #[test]
    fn an_unfinished_statement_reports_the_line() {
        let diagnostics = diagnose("function on_start()\n    print(\"a\"\nend\n");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].line, 3);
    }
}
