# Global Settings

[Back to README](../README.md) | [Presets](presets.md)

Global settings control defaults shared across all presets. They are stored in `~/.config/sanely/config.toml`.

## Commands

```bash
sanely config show                      # View active settings
sanely config set folder ~/Scans        # Change default save folder
sanely config set scanner "pixma:..."   # Set default scanner (from `sanely devices`)
sanely config set corner top-right      # Set scanner alignment corner (top-left or top-right)
sanely config set language tur          # Set default OCR language
sanely config unset scanner             # Reset scanner back to auto-detect
sanely config path                      # Print settings file location
sanely config init                      # Write a fresh starter settings file
```

## Available Settings

| Key | Aliases | Default | Description |
| :--- | :--- | :--- | :--- |
| `folder` | `output-dir`, `save` | `~/Documents` | Default folder where output files are saved |
| `scanner` | `device` | `(auto-detect)` | SANE device ID to use when multiple scanners exist |
| `corner` | — | `top-left` | Physical corner used in fast `--corner` mode |
| `language` | `lang`, `ocr-lang` | `eng` | Default Tesseract language for `--ocr` |

---

Next: [Security & Privacy](security.md)
