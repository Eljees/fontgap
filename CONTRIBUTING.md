# Contributing

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

`src/text.rs` reads files, `src/font.rs` asks the font, `src/main.rs` says the result. A new kind of file needs a line in `each_kind_of_file` in `tests/cli.rs`, with a key, a comment and a tag that must not be reported. The tests make their own small fonts, so please add no font files.
