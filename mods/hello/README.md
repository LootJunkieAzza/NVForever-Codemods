# Hello

The smallest working NVForever code mod. When the game loads it, it writes one
line to the log (a greeting, its own id and version, the API version, the frame
and the game hour); when the game closes it writes a goodbye.

It asks for no permissions, so it shows what every code mod can do without the
player granting anything. Copy this folder to start your own mod: change `id`,
`name` and `function-prefix` in `codemod.toml` and the folder name to match.

Build it on its own with Rust's `wasm32-wasip2` target:

```sh
rustup target add wasm32-wasip2
cargo build --release --target wasm32-wasip2
```

The component is `target/wasm32-wasip2/release/hello.wasm`; the release
workflow packages it as `mod.wasm`.
