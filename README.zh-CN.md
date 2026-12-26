# bsxx-rs

[![CI](https://github.com/itsCheney/bsxx-rs/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/itsCheney/bsxx-rs/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/itsCheney/bsxx-rs)](https://github.com/itsCheney/bsxx-rs/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

[English](README.md) | **简体中文**

用 Rust 跨平台重新实现 BISHOP 自 2012 年起使用的 BSXX 引擎。

**进度：** 开发中。2012 到 2025 年的 21 款游戏可以打开并运行，各游戏的检查程度不同，见 [docs/games.md](docs/games.md)（英文）。

## 截图

<table>
  <tr><th colspan="2">館 ～官能奇譚～ インモラルエディション</th></tr>
  <tr><td><img src="docs/screenshots/yakata-scene.webp" width="400" alt="对话窗口"></td><td><img src="docs/screenshots/yakata-config.webp" width="400" alt="设置画面"></td></tr>
  <tr><td align="center">对话窗口</td><td align="center">设置画面</td></tr>
  <tr><th>侵蝕</th><th>放課後3 ～狙われた純潔～</th></tr>
  <tr><td><img src="docs/screenshots/shinshoku-scene.webp" width="400" alt="背景（隐藏窗口）"></td><td><img src="docs/screenshots/houkago3-scene.webp" width="400" alt="对话窗口和游戏菜单"></td></tr>
  <tr><td align="center">背景（隐藏窗口）</td><td align="center">对话窗口和游戏菜单</td></tr>
  <tr><th colspan="2">Android 和 iOS 应用</th></tr>
  <tr><td><img src="docs/screenshots/app-library.webp" width="400" alt="游戏库"></td><td><img src="docs/screenshots/app-game.webp" width="400" alt="游戏画面和触摸按钮"></td></tr>
  <tr><td align="center">游戏库</td><td align="center">游戏画面和触摸按钮</td></tr>
</table>

游戏版权归各自的制作方所有，不包含在本仓库中。应用的截图取自桌面窗口。

## 游玩

需要自备游戏。bsxx-rs 可从 [Releases](https://github.com/itsCheney/bsxx-rs/releases/latest) 下载。

- **Windows、macOS、Linux：** 运行 `bsxx-player <游戏目录>`，也可以直接打开光盘镜像（`.iso` 或 `.mdf`）。
- **Android 8 及以上：** 安装 APK，把游戏复制到设备上，再在应用里选择所在的文件夹。
- **iOS、iPadOS 14 及以上：** IPA 未签名，请用 AltStore、SideStore 或 Sideloadly 安装。游戏放进“文件”App 里本应用的文件夹。

存档采用原版格式，写在游戏自己的 `save` 目录里。

| 按键 | 作用 |
| --- | --- |
| 单击、Enter、空格 | 继续 |
| 按住 Ctrl | 快进 |
| 右键 | 隐藏窗口，或关闭当前画面 |
| 滚轮向上、Page Up | 对话记录 |
| Alt+Enter、F11 | 全屏 |
| Esc | 退出（会先确认），或结束影片 |

其他按键、触摸手势和字体选项见 [docs/player.md](docs/player.md)（英文）。

## 构建

需要 Rust 1.88 或更新版本，以及 C 编译器。Linux 还需要 ALSA 头文件（`libasound2-dev`）。

```sh
git clone https://github.com/itsCheney/bsxx-rs
cd bsxx-rs
cargo run --release -p bsxx-player -- <游戏目录或镜像>
```

`bsxx-tool` 用来查看游戏文件、无窗口运行游戏和比对 trace（[docs/cli.md](docs/cli.md)，英文）：

```sh
cargo run --release -p bsxx-tool -- check <游戏目录或镜像>
```

提交前运行 `cargo test --workspace`。手机端的打包脚本在 `mobile/`。

## 文档

文档只有英文版。

- [各游戏进度](docs/games.md)、[播放器](docs/player.md)、[命令行工具](docs/cli.md)
- [引擎与游戏](docs/engine.md)、[运行时](docs/runtime.md)、[脚本虚拟机](docs/vm.md)、[声音](docs/sound.md)
- [文件格式](docs/formats.md)、[存档](docs/saves.md)
- [Trace 比对](docs/trace.md)、[尚未确认的推测](docs/guesses.md)
- 引擎版本：[2012](docs/builds/engine-2012.md)、[2014 至 2020](docs/builds/engine-2014-20.md)、[2022 至 2025](docs/builds/engine-2022-25.md)、[侵蝕的地址表](docs/builds/snskdl-2023.md)

## 结构

| Crate | 内容 |
| --- | --- |
| `bsxx-format` | 文件格式：封包、图像、脚本、存档、光盘镜像 |
| `bsxx-vm` | 脚本虚拟机，引擎指令交还给调用方处理 |
| `bsxx-runtime` | 无窗口的引擎：图层、转场、窗口、各画面、存档、Lua |
| `bsxx-audio` | Ogg Vorbis 解码、混音器和声音指令 |
| `bsxx-movie` | MPEG-1 影片 |
| `bsxx-player` | 桌面播放器和手机应用 |
| `bsxx-android` | Android 应用的入口 |
| `bsxx-tool` | 命令行工具 |
| `bsxx-trace` | trace 文件及其比对 |

## 项目规则

- 游戏数据绝不放进仓库：不放脚本、声音、程序或导出数据，图像只有 `docs/screenshots/` 里的截图。测试使用代码里构造的小文件。
- 运行时从不运行游戏自带的程序，复制保护不在范围内。
- 未知的操作码和引擎调用会连同参数一起报告，绝不当作成功处理。

## 致谢与许可证

封包和图像格式参考了 [GARbro](https://github.com/morkt/GARbro)（MIT），部分脚本文件头字段来自 [BSXScript_Tool](https://github.com/crskycode/BSXScript_Tool)。影片由 [PL_MPEG](https://github.com/phoboslab/pl_mpeg) 解码，Lua 脚本由 [Lua 5.2](https://www.lua.org/) 运行。见 [THIRD_PARTY.md](THIRD_PARTY.md)。

GPL-3.0-or-later，见 [LICENSE](LICENSE)。本许可证不授予对原版游戏及其程序、图像、声音或脚本的任何权利。
