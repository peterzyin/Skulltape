//! Any answer as text for people, so that a new operation needs nothing here.
use serde_json::{Map, Value};

pub fn text(answer: &Value) -> String {
    let Value::Object(fields) = answer else {
        return short(answer);
    };
    let width = fields.keys().map(|k| k.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (name, value) in fields {
        let label = name.replace('_', " ");
        match rows(value) {
            Some(rows) => out += &format!("{label}\n{}", table(&rows)),
            None => out += &format!("{label:<width$}  {}\n", short(value)),
        }
    }
    out.trim_end().into()
}

/// A list of objects becomes a table.
fn rows(value: &Value) -> Option<Vec<&Map<String, Value>>> {
    let rows: Vec<_> = value
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .collect();
    (!rows.is_empty()).then_some(rows)
}

fn table(rows: &[&Map<String, Value>]) -> String {
    let mut columns: Vec<&String> = vec![];
    for name in rows.iter().flat_map(|r| r.keys()) {
        if !columns.contains(&name) {
            columns.push(name);
        }
    }
    let mut lines = vec![columns
        .iter()
        .map(|c| c.replace('_', " "))
        .collect::<Vec<_>>()];
    lines.extend(rows.iter().map(|r| {
        columns
            .iter()
            .map(|c| r.get(*c).map_or(String::new(), short))
            .collect()
    }));
    let widths: Vec<usize> = (0..columns.len())
        .map(|i| {
            lines
                .iter()
                .map(|l| l[i].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    lines
        .iter()
        .map(|cells| {
            let cells: Vec<_> = cells
                .iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect();
            format!("  {}\n", cells.join("  ").trim_end())
        })
        .collect()
}

fn short(value: &Value) -> String {
    match value {
        Value::Null => "none".into(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) if a.is_empty() => "none".into(),
        Value::Array(a) => a.iter().map(short).collect::<Vec<_>>().join(", "),
        Value::Object(o) => o
            .iter()
            .map(|(k, v)| match v {
                Value::Object(_) => format!("{k}: {}", short(v)),
                _ => format!("{} {}", k.replace('_', " "), short(v)),
            })
            .collect::<Vec<_>>()
            .join(if o.values().any(Value::is_object) {
                "; "
            } else {
                ", "
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_answer_as_text() {
        let answer = json!({
            "id": "m1_r3", "trim": null, "tracks": {"game": {"on": true, "volume": 100}, "mic": {"on": false, "volume": 50}},
            "kills": [{"at": 6.0, "weapon": "ak47"}, {"at": 12.5, "weapon": "awp", "headshot": true}], "warnings": [],
        });
        let want = "id        m1_r3\n\
                    trim      none\n\
                    tracks    game: on yes, volume 100; mic: on no, volume 50\n\
                    kills\n  at    weapon  headshot\n  6.0   ak47\n  12.5  awp     yes\n\
                    warnings  none";
        assert_eq!(text(&answer), want);
    }
}
