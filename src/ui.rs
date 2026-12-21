use anyhow::Result;
use comfy_table::presets::NOTHING;
use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table, TableComponent};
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
        active_item_prefix: ConsoleStyle::new().cyan().bold().apply_to("❯".to_string()),
        active_item_style: ConsoleStyle::new().cyan().bold(),
        inactive_item_prefix: ConsoleStyle::new().apply_to(" ".to_string()),
        inactive_item_style: ConsoleStyle::new().dim(),
        values_style: ConsoleStyle::new().green(),
        hint_style: ConsoleStyle::new().dim(),
        ..ColorfulTheme::default()
    }
}

/// Creates a compact, borderless table with only a single thin rule under bold headers.
pub fn new_table(headers: &[&str]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(NOTHING)
        .set_style(TableComponent::HeaderLines, '─')
        .set_style(TableComponent::MiddleHeaderIntersections, '─')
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

/// Creates a cyan cell for primary runnable identifiers (preset names).
pub fn command_cell(text: &str) -> Cell {
    let cell = Cell::new(text);
    if stdout_wants_color() {
        cell.fg(Color::Cyan)
    } else {
        cell
    }
}

/// Prints a clean indented key-value section (bold heading, dimmed aligned lowercase keys).
pub fn print_section(heading: &str, rows: &[(&str, String)]) {
    let h_style = Style::new().bold();
    println!(
        "{}",
        heading.if_supports_color(Stream::Stdout, |t| t.style(h_style))
    );
    let max_key = rows.iter().map(|(k, _)| k.len()).max().unwrap_or(0);
    for (k, v) in rows {
        let padded = format!("{k:<max_key$}");
        println!("  {}  {v}", dim(&padded));
    }
}

/// Prints multiple indented command groups sharing one unified column alignment.
pub fn print_command_groups(groups: &[(&str, &[(&str, &str)])]) {
    let h_style = Style::new().bold();
    let max_cmd = groups
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|(c, _)| c.len()))
        .max()
        .unwrap_or(0);

    for (idx, (heading, rows)) in groups.iter().enumerate() {
        if idx > 0 {
            println!();
        }
        println!(
            "{}",
            heading.if_supports_color(Stream::Stdout, |t| t.style(h_style))
        );
        for (cmd, desc) in *rows {
            let padded = format!("{cmd:<max_cmd$}");
            println!("  {}  {desc}", command(&padded));
        }
    }
}

/// Prints a simple indented list under a bold heading (no repeated key labels).
pub fn print_list_section(heading: &str, items: &[String]) {
    let h_style = Style::new().bold();
    println!(
        "{}",
        heading.if_supports_color(Stream::Stdout, |t| t.style(h_style))
    );
    for item in items {
        println!("  {item}");
    }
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

pub fn command(text: &str) -> String {
    format!(
        "{}",
        text.if_supports_color(Stream::Stdout, |t| t.cyan())
    )
}

/// Runs a blocking step with a braille spinner on interactive terminals.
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
