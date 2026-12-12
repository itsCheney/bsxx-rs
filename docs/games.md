# Games

| Game | Release | Script | Status |
| --- | --- | --- | --- |
| [館 ～官能奇譚～ インモラルエディション](games/yakata.md) | 2020 | 3.2 | All archives, pictures and the script read |
| 淫獄の放課後 | 2023 | | Not checked yet |
| 侵蝕 | 2023 | | Not checked yet |
| キョウセイ支配 | 2024 | | Not checked yet |
| 淫獄の放課後2 | 2025 | | Not checked yet |
| 放課後3 ～狙われた純潔～ | 2016 | | Not checked yet |

"Read" means `bsxx-tool check` opens every archive and decodes every picture and script without errors. Nothing runs yet.

Tests that need a game read its `data` folder from `BSXX_GAME`:

```sh
BSXX_GAME=<game>/data cargo test --release -p bsxx-format --test game
```
