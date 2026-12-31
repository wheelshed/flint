# Flint

## 目标环境

- Linux `x86_64`，`glibc 2.28+`（RHEL 8 系无 GPU 云桌面、X11、`fcitx`、常见系统代理）。
- 发布产物仅面向 Linux `x86_64`（`.tar.gz` 与 `.rpm`）。
- **版本规则**：仅发布 `0.x.0` 版本（如 `v0.14.0` → `v0.15.0`），不发 `0.x.y` 小补丁版本。

## 基调与参考

- **视觉体系与组件实现**统一对齐 [CPUI](https://github.com/DEEIX-AI/cpui) 原生组件规范与 [Winc](https://github.com/DEEIX-AI/Winc) 设计语言（深色「Winc 夜航」`#1B1E24`、浅色「Winc 晴昼」`#FBFBFC`、带柔和蓝色调选中行、OKLCH 语法色、`r=8` 分组卡与 `r=6` 原生控件）：控件能力、Theme token、X11/XIM 兼容等直接查实际源码，不靠猜测，不手写与原生 CPUI 冲突的异形控件。
- **启动器交互与信息结构**参考 [Tinycast](https://github.com/abue-ammar/tinycast) 与 [Switchblade](https://github.com/anomalyco/switchblade) 的高效命令面板结构：改完后必须渲染 Flint 的 2× 深/浅色截图实际核验，不拍脑袋画 UI。

## 提交前验证

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```
