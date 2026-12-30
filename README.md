# Flint

极简纯 CPU 渲染键盘启动器（基于 [`cpui`](https://github.com/DEEIX-AI/cpui)），专为无 GPU 的 Linux X11 云桌面设计，预编译产物兼容 `glibc 2.28+`（RHEL 8 / CentOS 8 / NewStartOS / Debian 10 等）。

## 功能
- **`.desktop` 应用扫描与启动**：扫描系统与用户 `.desktop` 入口，自动去重并脱离父进程启动（支持终端应用）。
- **模糊搜索 + 拼音首字母 + 常用置顶**：支持应用名、全拼、拼音首字母、命令名匹配；使用频次与时间保存在 `~/.local/share/flint/history.json`。
- **设置页（`Ctrl+,`）**：
  - **全局快捷键**：预设一键切换或自定义组合键，免重启实时生效并检测冲突；配置保存在 `~/.config/flint/config.toml`。
  - **开机自启**：一键开关（遵循 XDG Autostart 规范，无需 `sudo`）。
  - **内置更新**：
    - 用户态安装（`--install`）：支持 **手动确认**（默认）与 **自动更新**（后台静默下载、SHA256 校验、隐藏时无感热重启）。
    - RPM 系统安装：支持点击更新后拉起 `pkexec dnf install` 授权升级。

## 安装方式（二选一）

### 方式 A：用户态安装（推荐：免 sudo + 图标/自启 + 支持全自动免密更新）
```bash
curl -fsSL https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.tar.gz \
  | tar -xz -C /tmp flint && /tmp/flint --install && rm -f /tmp/flint
```
会自动安装到 `~/.local/bin/flint`，写入应用图标、开始菜单和开机自启，并立即在后台启动（可直接关闭终端）。卸载运行 `~/.local/bin/flint --uninstall`。

### 方式 B：RPM 安装（系统级 `dnf` 管理，含图标/菜单/开机自启）
```bash
curl -fsSL -o /tmp/flint.rpm \
  https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.rpm && \
sudo dnf install -y /tmp/flint.rpm && rm -f /tmp/flint.rpm
```

## 快捷键
- `Alt+Space`：全局唤起 / 隐藏（可在设置中修改）
- `↑` / `↓` 或 `Ctrl+K` / `Ctrl+J` / `Ctrl+P` / `Ctrl+N`：上下选择
- `Enter` / 单击：打开并隐藏
- `Ctrl+,`：打开 / 关闭设置
- `Esc`：清空搜索 / 返回 / 隐藏
- `Ctrl+R`：刷新应用列表
- `Ctrl+Q`：退出
