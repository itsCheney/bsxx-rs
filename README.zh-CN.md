> [!WARNING]
> 早期阶段。游戏可无界面运行：图像、声音、窗口、各画面和原版存档都已可用。播放器也已有（`bsxx-player`，支持 Windows、macOS、Linux、Android 和 iOS，见 [docs/player.md](docs/player.md)），仍在早期。

# bsxx-rs

[English](README.md) | 简体中文

用 Rust 重新实现 BISHOP 的 BSXX 引擎。它读取原版游戏文件，需要自备游戏。引擎行为取自游戏文件，必要时参考引擎程序，但运行时本身从不加载该程序。

## 进度

格式读取部分支持 `BSAr` 封包、`BSS-Graphics` 图像和 `BSS-Composition` 容器，以及 `BSXScript` 2.0 / 3.x 脚本的结构（文件头、各表、标签、指令长度）。脚本虚拟机可无界面运行脚本并记录引擎指令（`bsxx-tool run`）。运行时负责绘制图层、转场、窗口和引擎画面（标题、设置、存读档、回想、鉴赏、地图、换装、状态），混音，并读写原版存档；`bsxx-tool snap` 运行游戏并把画面输出为 PNG。各游戏的进度见 [docs/games.md](docs/games.md)（英文）。

## 开始使用

需要 Rust 1.88 或更新版本。

```sh
cargo build --release
cargo run --release -p bsxx-tool -- check <游戏目录>
```

也可以直接用发行版的光盘镜像（`.iso`）代替目录，原地读取，不需要解压。

工具的命令见 [docs/cli.md](docs/cli.md)（英文）。

要游玩，用桌面播放器打开游戏目录或镜像（见 [docs/player.md](docs/player.md)，英文）：

```sh
cargo run --release -p bsxx-player -- <游戏目录或 .iso>
```

Windows、macOS、Linux、Android（APK）和 iOS（未签名 IPA）的构建在 [Releases 页面](https://github.com/itsCheney/bsxx-rs/releases)。手机和平板上，应用打开后是一个目录列表；把游戏目录（或 `.iso`）复制到设备上，再在列表里选中即可（见 [docs/player.md](docs/player.md#android-and-ios)，英文）。

## 文档

文档只有英文版：

- [Games](docs/games.md)：各游戏的进度。
- [File formats](docs/formats.md)：封包、图像和脚本格式，以及各部分的确定程度。
- [Script VM](docs/vm.md)：指令、引擎指令及其参数。
- [Sound](docs/sound.md)：声音指令、文件、混音、音量和淡入淡出。
- [Engine and games](docs/engine.md)：各游戏共用的部分、引擎的三代、由数据配置的画面、Lua。
- [Runtime](docs/runtime.md)：无界面运行时的现状，以及各部分的确定程度。
- [Open guesses](docs/guesses.md)：仍是推测的部分及原因。
- [Saves](docs/saves.md)：原版存档文件，以及运行时如何对应它们。
- [Traces](docs/trace.md)：和原程序对拍。
- [Engine builds](docs/builds/)：已分析程序的地址表。
- [Command line](docs/cli.md)：`bsxx-tool`。
- [Player](docs/player.md)：桌面、Android 和 iOS 上的播放器：按键、触摸、存档位置、字体、声音。
- [Third-party references](THIRD_PARTY.md)。

## 结构

| Crate | 内容 |
| --- | --- |
| `bsxx-format` | 文件格式。不含平台相关代码。 |
| `bsxx-vm` | 脚本虚拟机。引擎指令交还给调用方处理。不含平台相关代码。 |
| `bsxx-trace` | trace 文件和 trace 比对，用于和原程序对拍（[docs/trace.md](docs/trace.md)）。 |
| `bsxx-runtime` | 无窗口的引擎部分：图层、动作、转场、窗口、画面和存档；把画面绘制为 RGBA 图像。 |
| `bsxx-audio` | 声音：Ogg Vorbis 解码、软件混音器和声音指令的行为。无界面，不含声音设备。 |
| `bsxx-tool` | 查看游戏目录、无界面运行脚本、比对 trace 的命令行工具。 |
| `bsxx-player` | 播放器：运行时外面的窗口和声音输出。iOS 应用也是这个 crate。 |
| `bsxx-android` | Android 应用的入口（包着 `bsxx-player` 的 native activity）。 |

手机端的打包脚本在 `mobile/`（`build-apk.sh`、`build-ipa.sh`）。

## 项目规则

- 游戏数据绝不放进仓库：不放图像、脚本、声音、可执行文件或导出数据。测试使用代码里构造的小文件。
- 运行时从不需要也不加载可执行文件，复制保护不在范围内。
- 未知的操作码和引擎调用会连同参数一起报告，绝不为了让脚本继续而当作成功处理。

提交前运行 `cargo test --workspace`。

## 致谢

封包和图像格式参考了 [GARbro](https://github.com/morkt/GARbro)（MIT）。见 [THIRD_PARTY.md](THIRD_PARTY.md)。

## 许可证

GPL-3.0-or-later。见 [LICENSE](LICENSE)。

本许可证不授予对原版游戏及其程序、图像、声音或脚本的任何权利。
