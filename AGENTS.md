# Flint

## 目标环境

- Linux `x86_64`，`glibc 2.28+`（RHEL 8 系无 GPU 云桌面、X11、`fcitx`、常见系统代理）。
- 发布产物仅面向 Linux `x86_64`（`.tar.gz` 与 `.rpm`）。
- **版本规则**：仅发布 `0.x.0` 版本（如 `v0.16.0` → `v0.17.0`），不发 `0.x.y` 小补丁版本。

## 基调与参考

- **视觉体系与组件实现（WheelShed 统一标准，与 Forge 对齐）**：对齐 [CPUI](https://github.com/DEEIX-AI/cpui) 原生组件规范与 [Winc](https://github.com/DEEIX-AI/Winc) 设计语言：
  - 深色「夜航」面向 1× 低对比度云桌面屏幕校准（主背景 `#12151A`、凹槽 `#0D1015`、设置卡片 `#1A1E26`、柔和蓝色选中行 `#213A61`、高可读文字 `#F1F4F9` / `#B2BAC8`、OKLCH 语法色）；浅色「晴昼」（主背景 `#FBFBFC`、卡片 `#F5F6F8`、天蓝选中行 `#DAE3F5`）。
  - 控件能力、Theme token、X11/XIM 兼容等直接查实际源码，不靠猜测，不手写与原生 CPUI 冲突的异形控件。
  - **设置页几何**：`r=8` 对称分组卡、`44px` 等高单行、`28px` 原生控件（`13px` 控件字号，保留 CPUI `Size::Medium` 的 `10px / 14px` 水平内边距，与 `36×20` 开关协调）；更新状态与 `curl --progress-bar` 实时下载进度（带 302 重定向防闪烁、失败直连重试与 `0o700` 缓存目录）直接呈现在按钮及搜索页左下角紧凑胶囊上，不堆砌冗余副标题。
- **启动器交互与信息结构**：参考 [Tinycast](https://github.com/abue-ammar/tinycast) 与 [Switchblade](https://github.com/anomalyco/switchblade) 的命令面板结构（`750×460`、整数 CJK 字阶 `16 / 15 / 14 / 12`）。
- **视觉验收**：改动 UI 后必须实际渲染并肉眼核验 **1× 与 2×** 深/浅色截图（`FLINT_EXTRA_PREVIEWS=/tmp/flint-previews cargo test export_assets_and_previews -- --ignored --nocapture`），不拍脑袋画 UI。

## 提交前验证

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```
