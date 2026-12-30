<div align="center">
  <img src="assets/flint.svg" width="72" height="72" alt="Flint logo" />
  <h1>Flint</h1>
  <p>面向无 GPU Linux X11 桌面的轻量应用启动器，基于 <a href="https://github.com/DEEIX-AI/cpui">cpui</a> 纯 CPU 渲染，预编译包兼容 <code>glibc 2.28+</code>。</p>
  <p>
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark.png" />
      <source media="(prefers-color-scheme: light)" srcset="assets/search-light.png" />
      <img src="assets/search-dark.png" width="680" alt="Flint search" />
    </picture>
  </p>
</div>

## 做了什么

- 扫描 `.desktop` 应用与图标，支持名称、命令、全拼及拼音首字母模糊匹配，按使用频率排序。
- 回车优先切回 X11 上已打开的窗口，避免重复启动；`Shift+Enter` 强制新开实例。
- 常驻系统托盘，单实例运行，支持修改全局快捷键、浅/深色主题与 XDG 开机自启。
- 内置 GitHub Releases 更新检查与升级，自动读取环境或桌面系统代理（`gsettings` / `kioslaverc`）。

## 安装

### 用户目录安装（推荐，免 sudo，支持应用内静默更新）

```bash
pkill -x flint 2>/dev/null || true
curl -fsSL https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.tar.gz \
  | tar -xz -C /tmp flint && /tmp/flint --install && rm -f /tmp/flint
```

卸载：

```bash
~/.local/bin/flint --uninstall
```

### RPM 安装

```bash
curl -fsSL -o /tmp/flint.rpm \
  https://github.com/wheelshed/flint/releases/latest/download/flint-linux-x86_64.rpm \
  && sudo dnf install -y /tmp/flint.rpm && rm -f /tmp/flint.rpm
```

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `Alt+Space` | 唤起 / 隐藏窗口（可在设置中修改） |
| `↑` / `↓`、`Ctrl+P` / `Ctrl+N`、`Ctrl+K` / `Ctrl+J` | 上下选择 |
| `Enter` / `Shift+Enter` | 打开或切回已开窗口 / 强制新开 |
| `Ctrl+Backspace`、`Alt+Backspace`、`Ctrl+W` | 删除前一个词 |
| `Ctrl+Delete` / `Ctrl+U` / `Ctrl+L` | 删除后一个词 / 清空至行首 / 全选 |
| `Ctrl+,` | 打开或关闭设置 |
| `Ctrl+R` | 重新扫描应用与图标 |
| `Esc` | 清空输入、返回或隐藏 |
| `Ctrl+Q` | 退出 |

## 设置

按 `Ctrl+,` 或点击右下角入口进入设置，可调整快捷键、主题、开机自启、更新策略与代理：

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/settings-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/settings-light.png" />
    <img src="assets/settings-dark.png" width="680" alt="Flint settings" />
  </picture>
</div>

## 参考

- 代码实现：[cpui](https://github.com/DEEIX-AI/cpui)、[Winc](https://github.com/DEEIX-AI/Winc)
- 界面与交互：[Tinycast](https://github.com/abue-ammar/tinycast)、[Switchblade](https://github.com/anomalyco/switchblade)
