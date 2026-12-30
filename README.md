# Flint

极简纯 CPU 渲染键盘启动器（基于 [`cpui`](https://github.com/DEEIX-AI/cpui)），专为无 GPU 的 Linux X11 云桌面设计，预编译产物兼容 `glibc 2.28+`（RHEL 8 / CentOS 8 / NewStartOS / Debian 10 等）。

## 功能
- **`.desktop` 应用扫描与启动**：扫描系统与用户 `.desktop` 入口，自动去重并脱离父进程启动（支持终端应用）。
- **模糊搜索 + 拼音首字母 + 常用置顶**：
  - 使用 `nucleo-matcher` 模糊匹配应用名、全拼、拼音首字母、命令名与描述（全程敲英文即可秒搜中文应用）。
  - 在 `~/.local/share/flint/history.json` 记录使用频次与时间（Frecency），高频项自动靠前。
- **双保险唤起**：
  - 默认注册全局热键 `Alt+Space`（可通过环境变量 `FLINT_HOTKEY` 修改，例如 `FLINT_HOTKEY=ctrl-space`）。
  - 内置 `SingleInstance`：若桌面环境抢占了全局热键，直接在系统快捷键里绑定运行 `flint`，再次触发会自动唤醒/隐藏已常驻的窗口。

## 快捷键
- `↑` / `↓` 或 `Ctrl+K` / `Ctrl+J` / `Ctrl+P` / `Ctrl+N`：上下选择
- `Enter` / 鼠标点击：启动并隐藏
- `Esc`：有输入先清空，清空后隐藏
- `Ctrl+R`：重新扫描 `.desktop` 应用
- `Ctrl+Q`：彻底退出后台常驻进程

## 直接下载运行（Linux x86_64, glibc 2.28+）
在 [Releases](https://github.com/wheelshed/flint/releases) 下载 `flint-linux-x86_64.tar.gz`：

```bash
tar -xzf flint-linux-x86_64.tar.gz
chmod +x flint
./flint
```

## 从源码构建
需要 Rust >= 1.89（edition 2024）：

```bash
cargo build --release
./target/release/flint
```
