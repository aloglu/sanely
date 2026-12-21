use anyhow::Result;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL_CONDENSED;
use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table};
use dialoguer::console::Style as ConsoleStyle;
use dialoguer::theme::ColorfulTheme;
use dialoguer::Select;
use indicatif::{ProgressBar, ProgressStyle};
use owo_colors::{OwoColorize, Stream, Style};
use std::io::{self, IsTerminal, Write};
use std::time::Duration;

fn stdout_wants_color() -> bool {
    io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn sanely_prompt_theme() -> ColorfulTheme {
    ColorfulTheme {
        prompt_prefix: ConsoleStyle::new().bold().apply_to("?".to_string()),
        prompt_style: ConsoleStyle::new().bold(),
        success_prefix: ConsoleStyle::new().green().bold().apply_to("✓".to_string()),
        // Cyan is reserved strictly for active interactive focus.
        active_item_prefix: ConsoleStyle::new().cyan().bold().apply_to("❯".to_string()),
        active_item_style: ConsoleStyle::new().cyan().bold(),
        inactive_item_prefix: ConsoleStyle::new().apply_to(" ".to_string()),
        inactive_item_style: ConsoleStyle::new().dim(),
        values_style: ConsoleStyle::new().green(),
        hint_style: ConsoleStyle::new().dim(),
        ..ColorfulTheme::default()
    }
}

/// Creates a rounded Unicode table with plain bold headers (no decorative color).
pub fn new_table(headers: &[&str]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL_CONDENSED)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic);

    let styled = stdout_wants_color();
    let header_cells: Vec<Cell> = headers
        .iter()
        .map(|h| {
            let cell = Cell::new(*h);
            if styled {
                cell.add_attribute(Attribute::Bold)
            } else {
                cell
            }
        })
        .collect();
    table.set_header(header_cells);
    table
}

/// Creates a plain bold cell for primary identifiers (commands, preset names).
pub fn bold_cell(text: &str) -> Cell {
    let cell = Cell::new(text);
    if stdout_wants_color() {
        cell.add_attribute(Attribute::Bold)
    } else {
        cell
    }
}

/// Prints a clean key-value summary table (bold title, dimmed keys).
pub fn print_kv_box(title_text: &str, rows: &[(&str, String)]) {
    let style = Style::new().bold();
    println!(
        "{}",
        title_text.if_supports_color(Stream::Stdout, |t| t.style(style))
    );
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL_CONDENSED)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic);
    let colored = stdout_wants_color();
    for (k, v) in rows {
        let key_cell = if colored {
            Cell::new(*k).fg(Color::DarkGrey)
        } else {
            Cell::new(*k)
        };
        table.add_row(vec![key_cell, Cell::new(v)]);
    }
    println!("{table}");
}

pub fn print_success(msg: &str) {
    let style = Style::new().green().bold();
    let icon = "✓".if_supports_color(Stream::Stdout, |t| t.style(style));
    println!("{icon} {msg}");
}

pub fn print_note(msg: &str) {
    let style = Style::new().yellow().bold();
    let icon = "!".if_supports_color(Stream::Stdout, |t| t.style(style));
    println!("{icon} {msg}");
}

pub fn print_error(msg: &str) {
    let style = Style::new().red().bold();
    let icon = "✗".if_supports_color(Stream::Stderr, |t| t.style(style));
    eprintln!("{icon} {msg}");
}

pub fn title(text: &str) -> String {
    let style = Style::new().bold();
    format!(
        "{}",
        text.if_supports_color(Stream::Stdout, |t| t.style(style))
    )
}

pub fn dim(text: &str) -> String {
    format!(
        "{}",
        text.if_supports_color(Stream::Stdout, |t| t.dimmed())
    )
}

pub fn bold(text: &str) -> String {
    let style = Style::new().bold();
    format!(
        "{}",
        text.if_supports_color(Stream::Stdout, |t| t.style(style))
    )
}

/// Runs a blocking step with a braille spinner on interactive terminals (cyan = active work).
pub fn with_spinner<T, F>(message: &str, task: F) -> Result<T>
where
    F: FnOnce() -> Result<T>,
{
    if !io::stderr().is_terminal() {
        eprintln!("{message}");
        return task();
    }

    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan} {msg}")
            .unwrap_or_else(|_| ProgressStyle::default_spinner())
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏", "✓"]),
    );
    pb.set_message(message.to_string());
    pb.enable_steady_tick(Duration::from_millis(80));

    let res = task();
    pb.finish_and_clear();
    res
}

/// Strict case-insensitive yes/no prompt for destructive actions (yellow = caution).
/// Rejects empty Enter and any input other than "yes" or "no".
pub fn confirm_yes_no(prompt: &str) -> Result<bool> {
    let q_style = Style::new().yellow().bold();
    let p_style = Style::new().bold();
    let icon = "?".if_supports_color(Stream::Stdout, |t| t.style(q_style));
    let text = prompt.if_supports_color(Stream::Stdout, |t| t.style(p_style));
    let hint = dim("(yes/no)");

    loop {
        print!("{icon} {text} {hint}: ");
        io::stdout().flush()?;
        let mut line = String::new();
        let bytes = io::stdin().read_line(&mut line)?;
        if bytes == 0 {
            return Ok(false);
        }
        match line.trim().to_ascii_lowercase().as_str() {
            "yes" => return Ok(true),
            "no" => return Ok(false),
            _ => print_note("Please type 'yes' or 'no'."),
        }
    }
}

/// Interactive arrow-key menu prompt with highlighted active item (falls back to stdin if not a TTY).
pub fn select_option(prompt: &str, items: &[&str], default: usize) -> Result<usize> {
    if io::stdin().is_terminal() && io::stderr().is_terminal() {
        let theme = sanely_prompt_theme();
        let idx = Select::with_theme(&theme)
            .with_prompt(prompt)
            .items(items)
            .default(default)
            .interact()?;
        return Ok(idx);
    }

    println!("{prompt}");
    for (i, item) in items.iter().enumerate() {
        println!("  {}) {item}", i + 1);
    }
    print!("Choose [{}]: ", default + 1);
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(default);
    }
    if let Ok(num) = trimmed.parse::<usize>() {
        if num >= 1 && num <= items.len() {
            return Ok(num - 1);
        }
    }
    Ok(default)
}

/// Simple "press Enter when ready" prompt.
pub fn wait_for_enter(message: &str) -> Result<()> {
    let style = Style::new().bold();
    let icon = "→".if_supports_color(Stream::Stdout, |t| t.style(style));
    print!("{icon} {message}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(())
}
