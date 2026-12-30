# Flint

## 目标环境

- Linux `x86_64`，`glibc 2.28+`（RHEL 8 系无 GPU 云桌面、X11、`fcitx`、常见系统代理）。
- 发布产物仅面向 Linux `x86_64`（`.tar.gz` 与 `.rpm`）。

## 基调与参考

- **代码实现**参考 [cpui](https://github.com/DEEIX-AI/cpui) 与 [Winc](https://github.com/DEEIX-AI/Winc)：控件能力、Theme token、X11/XIM 兼容等直接查实际源码，不靠猜测。
- **UI 与交互**参考 [Tinycast](https://github.com/abue-ammar/tinycast) 与 [Switchblade](https://github.com/anomalyco/switchblade)：改动前必须真实对照它们的源码、截图或实际运行表现；改完后渲染 Flint 的 2× 深/浅色截图实际核验，不拍脑袋画 UI。

## 提交前验证

```bash
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```
