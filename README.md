# sanely

A Linux command-line scanner built on SANE, with presets, automatic cropping, multi-page PDFs, and optional OCR.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/aloglu/sanely/main/install.sh | sh
```

Requires SANE (`scanimage`) for hardware scanning. See [Installation](docs/installation.md) for source builds, optional tools, updating, and uninstalling.

## Quick Start

```bash
sanely a4                          # Scan an A4 document to PDF
sanely a4 --multi                  # Scan multiple pages into one PDF
sanely id                          # Scan front & back of an ID card onto one page
sanely photo                       # Scan and auto-split photos at 600 DPI
sanely a4 --lang tur               # Scan a searchable Turkish PDF (OCR)
```

Run `sanely` with no arguments for a short quick-start card, or `sanely --help` for all options.

## Documentation

| Guide | What It Covers |
| :--- | :--- |
| [Installation & Updates](docs/installation.md) | One-line install, source builds, system requirements, `update`, and `uninstall` |
| [Scanning Workflows](docs/scanning.md) | Documents, IDs, passports, photos, rotation, color modes, and corners |
| [Presets](docs/presets.md) | Built-in presets, creating, editing, deleting, and resetting presets |
| [Searchable PDFs (OCR)](docs/ocr.md) | Installing language packs, multi-language OCR, and accuracy tips |
| [Existing Files](docs/existing-files.md) | Cropping, rotating, converting, and OCR on existing PNG, JPEG, and PDF files |
| [Global Settings](docs/configuration.md) | Changing default folder, scanner, alignment corner, and OCR language |
| [Security & Privacy](docs/security.md) | Offline-by-default design, private temp files, and checksum verification |

## Credits

`sanely` builds on great open-source tools and Rust libraries:

* [SANE](https://gitlab.com/sane-project/backends) — Scanner hardware backend (`scanimage`)
* [Tesseract](https://github.com/tesseract-ocr/tesseract) — Optional searchable PDFs (OCR)
* [tessdata_best](https://github.com/tesseract-ocr/tessdata_best) — High-accuracy OCR language models
* [Poppler](https://gitlab.freedesktop.org/poppler/poppler) — Optional PDF rendering (`pdftoppm`)
* [clap](https://github.com/clap-rs/clap) — Command-line argument parsing
* [image](https://github.com/image-rs/image) — Image decoding, encoding, and processing
* [pdf-writer](https://github.com/typst/pdf-writer) — Pure-Rust PDF generation
* [indicatif](https://github.com/console-rs/indicatif) — Terminal spinners
* [dialoguer](https://github.com/console-rs/dialoguer) — Interactive terminal prompts
* [owo-colors](https://github.com/owo-colors/owo-colors) — Terminal text styling

## License

Released under the [MIT License](LICENSE).
