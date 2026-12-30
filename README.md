# Flint

极简纯 CPU 渲染键盘启动器（基于 [`cpui`](https://github.com/DEEIX-AI/cpui)），专为无 GPU 的 Linux X11 云桌面设计，预编译产物兼容 `glibc 2.28+`（RHEL 8 / CentOS 8 / NewStartOS / Debian 10 等）。

## 功能
- **`.desktop` 应用扫描 + 真实图标**：自动扫描系统与用户 `.desktop` 入口，后台异步加载真实 PNG/SVG 应用图标（无图标时优雅回退到柔和首字徽章）。
- **模糊搜索 + 拼音首字母 + 常用置顶**：支持应用名、全拼、拼音首字母、命令名匹配；使用频次与时间保存在 `~/.local/share/flint/history.json`。
- **X11 智能窗口切换**：已打开的应用名称旁显示绿点标识，回车直接把原窗口切到前台（不重复新开）；按 `Shift+Enter` 强制新开窗口。
- **右下角系统托盘**：点击切换显隐，右键快捷打开设置、刷新应用、检查更新或退出。
- **设置页（`Ctrl+,`）**：
  - **外观**：支持 `跟随系统` / `浅色` / `深色` 即时切换。
  - **全局快捷键**：预设一键切换或自定义组合键，免重启实时生效并检测冲突。
  - **开机自启**：一键开关（遵循 XDG Autostart 规范，无需 `sudo`）。
  - **内置更新 + 系统代理**：自动识别环境变量、`gsettings` / `kioslaverc` 系统代理或自定义代理；用户态安装支持 **手动确认**（默认）与 **自动更新**，RPM 安装支持点击拉起 `pkexec dnf` 授权升级。

## 安装 / 覆盖升级（二选一）

### 方式 A：用户态一键安装（推荐：免 sudo + 图标/自启 + 支持全自动免密更新）
```bash
pkill -x flint 2>/dev/null || true
curl -fsSL https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.tar.gz \
  | tar -xz -C /tmp flint && /tmp/flint --install && rm -f /tmp/flint
```
卸载运行 `~/.local/bin/flint --uninstall`。

### 方式 B：RPM 安装（系统级 `dnf` 管理）
```bash
curl -fsSL -o /tmp/flint.rpm \
  https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.rpm && \
sudo dnf install -y /tmp/flint.rpm && rm -f /tmp/flint.rpm
```

## 快捷键
- `Alt+Space`：全局唤起 / 隐藏（可在设置中修改）
- `↑` / `↓` 或 `Ctrl+K` / `Ctrl+J` / `Ctrl+P` / `Ctrl+N`：上下选择
- `Enter` / 单击：打开或切换至已开窗口（`Shift+Enter` 强制新开）
- `Ctrl+Backspace` / `Alt+Backspace` / `Ctrl+W`：删除前一个词
- `Ctrl+Delete`：删除后一个词
- `Ctrl+U`：清空至光标
- `Ctrl+L`：全选搜索框
- `Ctrl+,`：打开 / 关闭设置
- `Esc`：清空搜索 / 返回 / 隐藏
- `Ctrl+R`：刷新应用列表与图标
- `Ctrl+Q`：退出
