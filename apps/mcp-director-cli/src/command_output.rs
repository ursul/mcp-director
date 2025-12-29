use crate::command_options::CommandOptions;
use serde_json::Value;
pub fn emit_text(options: CommandOptions, message: impl std::fmt::Display) {
    if !options.json {
        println!("{}", message);
    }
}

pub fn emit_json(options: CommandOptions, value: Value) {
    if options.json {
        println!("{}", value);
    }
}
