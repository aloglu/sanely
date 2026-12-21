# sanely

A fast, secure, single-binary command-line scanning utility for Linux powered by SANE.

Scan documents, IDs, passports, and photographs with simple commands—including place-anywhere smart cropping, straightening, multi-page PDFs, optional searchable text (OCR), and processing of existing files.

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

## License

Released under the [MIT License](LICENSE).
