# Sivi

A Markdown to PDF slide compiler that refuses any slide its master cannot hold.

## Installation

```sh
git clone https://github.com/34dipity/sivi.git
cd sivi
cargo install --locked --path crates/sivi
```

## Usage

```sh
sivi build deck.md
sivi check deck.md --format json
sivi theme list
sivi theme check themes/plain
sivi theme show plain
sivi fonts install "Noto Sans JP"
sivi code-themes --variant dark
sivi palette "#0b57d0" --mode dark
sivi ui deck.md
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE-APACHE) or the [Massachusetts Institute of Technology (MIT) license](LICENSE-MIT), at your option.

Contributions use both licenses unless you state other terms.
