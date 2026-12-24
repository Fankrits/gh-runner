use anyhow::Result;
use comfy_table::{Table, presets::UTF8_BORDERS_ONLY};
use serde::Serialize;

/// Prints rows as a table, or as JSON when `json` is set.
pub fn rows<T: Serialize, const N: usize>(
    json: bool,
    headers: [&str; N],
    items: &[T],
    row: impl Fn(&T) -> [String; N],
) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(items)?);
        return Ok(());
    }
    let mut table = Table::new();
    table.load_style(UTF8_BORDERS_ONLY).set_header(headers);
    for item in items {
        table.add_row(row(item));
    }
    println!("{table}");
    Ok(())
}
