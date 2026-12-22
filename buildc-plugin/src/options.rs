use crate::message::{Map, Value};

pub fn text(options: &Map<String, Value>, name: &str) -> Result<Option<String>, String> {
    match options.get(name) {
        None => Ok(None),
        Some(Value::String(value)) if value.is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(other) => Err(format!(
            "buildc sent option `{name}` as {other}. That value is no string"
        )),
    }
}

pub fn required(options: &Map<String, Value>, name: &str) -> Result<String, String> {
    text(options, name)?.ok_or_else(|| format!("buildc sent no option `{name}`"))
}

pub fn flag(options: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    match options.get(name) {
        None => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(other) => Err(format!(
            "buildc sent option `{name}` as {other}. That value is no bool"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_string_reads_as_absent_and_a_wrong_type_is_refused() {
        let options: Map<String, Value> = [
            ("empty".to_string(), Value::from("")),
            ("ram".to_string(), Value::from("8G")),
            ("tpm".to_string(), Value::Bool(true)),
        ]
        .into_iter()
        .collect();
        assert_eq!(text(&options, "empty"), Ok(None));
        assert_eq!(required(&options, "ram"), Ok("8G".to_string()));
        assert!(required(&options, "missing").is_err());
        assert_eq!(flag(&options, "tpm"), Ok(Some(true)));
        assert!(flag(&options, "ram").is_err());
        assert!(text(&options, "tpm").is_err());
    }
}
