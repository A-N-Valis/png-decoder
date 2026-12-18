# png-decoder

A custom PNG decoder that decodes PNG images into 16-bit RGBA pixels and exports them in PAM format.

## Support

- All standard PNG colour types and bit depths.
- Non-interlaced and Adam7 interlaced images.
- Transparency through alpha channel and `tRNS`.
- 16-bit RGBA PAM output.

## Usage

Decode a PNG image:

```
cargo run --release -- <input_path> <output_path>
```

View the output on Linux using ImageMagick:

```
display <output_path>
```

## Dependencies

- `anyhow` — Error handling.
- `fdeflate` — ZLIB decompression.
