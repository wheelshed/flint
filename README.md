# Flint

极简纯 CPU 渲染键盘启动器（基于 [`cpui`](https://github.com/DEEIX-AI/cpui)），专为无 GPU 的 Linux X11 云桌面设计，预编译产物兼容 `glibc 2.28+`（RHEL 8 / CentOS 8 / NewStartOS / Debian 10 等）。

## 功能
- **`.desktop` 应用扫描与启动**：扫描系统与用户 `.desktop` 入口，自动去重并脱离父进程启动（支持终端应用）。
- **模糊搜索 + 拼音首字母 + 常用置顶**：支持应用名、全拼、拼音首字母、命令名匹配；使用频次与时间保存在 `~/.local/share/flint/history.json`。
- **设置页（`Ctrl+,`）**：
  - **全局快捷键**：预设一键切换或自定义组合键，免重启实时生效并检测冲突；配置保存在 `~/.config/flint/config.toml`。
  - **内置更新**：支持 **手动确认**（默认，底栏提示点击更新）与 **自动更新**（后台静默下载、SHA256 校验，窗口隐藏时自动热重启）。
- **双保险唤起**：支持进程内全局热键（默认 `Alt+Space`），也支持通过桌面系统快捷键绑定执行 `flint`（单实例自动切换显隐）。

## 快捷键
- `↑` / `↓` 或 `Ctrl+K` / `Ctrl+J` / `Ctrl+P` / `Ctrl+N`：上下选择
- `Enter` / 单击：打开并隐藏
- `Ctrl+,`：打开 / 关闭设置
- `Esc`：清空搜索 / 返回 / 隐藏
- `Ctrl+R`：刷新应用列表
- `Ctrl+Q`：退出

## 直接下载运行（Linux x86_64, glibc 2.28+）
在 [Releases](https://github.com/wheelshed/flint/releases) 下载 `flint-linux-x86_64.tar.gz`：

```bash
tar -xzf flint-linux-x86_64.tar.gz
chmod +x flint
./flint
```
