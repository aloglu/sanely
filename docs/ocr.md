# Searchable PDFs (OCR)

[Back to README](../README.md) | [Scanning Workflows](scanning.md) | [Existing Files](existing-files.md)

`sanely` uses Tesseract (optional system tool) to add an invisible searchable text layer to PDF scans while keeping your visible scan clean and untouched.

## Installing Language Packs

List currently installed OCR languages:

```bash
sanely ocr list
```

Download high-accuracy (`tessdata_best`) language packs over HTTPS into `~/.local/share/sanely/tessdata/` with no `sudo` required:

```bash
sanely ocr install tur
sanely ocr install deu
sanely ocr install fra
```

## Using OCR

Pass `--ocr` (uses your default language) or `--lang <LANG>` (implies `--ocr` automatically):

```bash
sanely a4 --ocr
sanely a4 --lang tur
sanely a4 --lang tur+eng
```

Make OCR permanent for a preset:

```bash
sanely preset edit a4 --lang tur
```

Change your default OCR language across all presets:

```bash
sanely config set language tur
```

## Orientation and Accuracy Tips

* **Auto-rotation:** When `--rotate` is not passed, `sanely` uses Tesseract orientation detection (`osd`) to rotate sideways or upside-down pages upright before reading text.
* **Manual rotation:** If you pass `--rotate 90` (or `180` / `270`), `sanely` rotates the page first and respects your chosen orientation.
* **Printed documents vs. ID cards:** Tesseract reads printed A4/A5 documents, letters, and invoices very well. Patterned plastic ID cards with tiny fonts and holograms are harder for Tesseract; scanning at `--dpi 600` can help, though accuracy on security-patterned cards remains limited.

---

Next: [Existing Files](existing-files.md)
