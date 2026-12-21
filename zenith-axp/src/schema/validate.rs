//! Runtime JSON Schema validation mapping failures to [`axp_core::Error::InvalidParams`].

use std::borrow::Cow;

use axp_core::Error as AxpError;
use serde_json::Value;

/// Validates incoming JSON `params` against a capability's declared `input_schema`.
pub(crate) fn validate_params_against_schema(
    capability_name: &str,
    params: &Value,
    input_schema: &Value,
) -> Result<(), AxpError> {
    if input_schema.get("type").and_then(Value::as_str) != Some("object") {
        return Ok(());
    }
    if params.is_null() {
        let has_required = input_schema
            .get("required")
            .and_then(Value::as_array)
            .is_some_and(|r| !r.is_empty());
        if has_required {
            return Err(AxpError::InvalidParams {
                reason: format!("capability `{capability_name}` expects a JSON object for params"),
            });
        }
        let empty = Value::Object(serde_json::Map::new());
        return validate_with_axp_core(capability_name, &empty, input_schema);
    }
    if !params.is_object() {
        return Err(AxpError::InvalidParams {
            reason: format!("capability `{capability_name}` expects a JSON object for params"),
        });
    }
    validate_with_axp_core(capability_name, params, input_schema)
}

fn validate_with_axp_core(
    capability_name: &str,
    instance: &Value,
    schema: &Value,
) -> Result<(), AxpError> {
    let effective: Cow<'_, Value> = if schema.get("additionalProperties").is_none()
        && schema.get("type").and_then(Value::as_str) == Some("object")
    {
        let mut strict = schema.clone();
        if let Some(obj) = strict.as_object_mut() {
            obj.insert("additionalProperties".to_owned(), Value::Bool(false));
        }
        Cow::Owned(strict)
    } else {
        Cow::Borrowed(schema)
    };
    axp_core::validate_schema(&effective, instance).map_err(|err| AxpError::InvalidParams {
        reason: format!("capability `{capability_name}` {err}"),
    })?;
    validate_exclusive_bounds(capability_name, &effective, instance, "")
}

fn validate_exclusive_bounds(
    capability_name: &str,
    schema: &Value,
    instance: &Value,
    path: &str,
) -> Result<(), AxpError> {
    if let Some(num) = instance.as_f64() {
        let label = if path.is_empty() { "params" } else { path };
        if let Some(excl_min) = schema.get("exclusiveMinimum").and_then(Value::as_f64)
            && num <= excl_min
        {
            return Err(AxpError::InvalidParams {
                reason: format!(
                    "capability `{capability_name}` parameter `{label}` must be > {excl_min}"
                ),
            });
        }
        if let Some(excl_max) = schema.get("exclusiveMaximum").and_then(Value::as_f64)
            && num >= excl_max
        {
            return Err(AxpError::InvalidParams {
                reason: format!(
                    "capability `{capability_name}` parameter `{label}` must be < {excl_max}"
                ),
            });
        }
    }
    if let Some(arr) = instance.as_array()
        && let Some(item_schema) = schema.get("items")
    {
        for (idx, item) in arr.iter().enumerate() {
            let item_path = if path.is_empty() {
                format!("[{idx}]")
            } else {
                format!("{path}[{idx}]")
            };
            validate_exclusive_bounds(capability_name, item_schema, item, &item_path)?;
        }
    }
    if let Some(obj) = instance.as_object()
        && let Some(props) = schema.get("properties").and_then(Value::as_object)
    {
        for (key, val) in obj {
            if let Some(prop_schema) = props.get(key) {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                validate_exclusive_bounds(capability_name, prop_schema, val, &child_path)?;
            }
        }
    }
    Ok(())
}
