# Processing Existing Files

[Back to README](../README.md) | [Scanning Workflows](scanning.md) | [Searchable PDFs (OCR)](ocr.md)

Use `--input` (`-i`) to run existing PNG, JPEG, or PDF files through the exact same `sanely` pipeline—without a scanner connected.

## Examples

**Crop, straighten, and combine two existing ID photos onto one PDF page:**

```bash
sanely id --input front.png back.png --round-corners
```

**Rotate an existing PDF and add Turkish searchable text:**

```bash
sanely a4 --input old-scan.pdf --rotate 180 --lang tur
```

**Convert an existing scan to crisp black and white:**

```bash
sanely a4 --input page.png --bw
```

**Combine several scanned images into one multi-page PDF:**

```bash
sanely a4 --input page1.jpg page2.jpg page3.jpg -o ~/Documents/bundle.pdf
```

**Split multiple photos from one existing flatbed image:**

```bash
sanely photo --input raw-glass.png
```

## Notes

* PNG and JPEG files are handled 100% inside the `sanely` binary.
* PDF inputs are rendered to images safely via `pdftoppm` (poppler) inside a private temporary folder that is deleted automatically.

---

Next: [Global Settings](configuration.md)
