<div align="center">
  <img src="assets/flint.svg" width="72" height="72" alt="Flint logo" />
  <h1>Flint</h1>
  <p>更轻、更快的 Linux 桌面启动器。按下快捷键即刻搜索应用、切回已开窗口或检索剪贴板；基于 Rust 与 <a href="https://github.com/DEEIX-AI/cpui">cpui</a> 纯 CPU 渲染，无浏览器运行时，主力机上轻快不占显存，老旧电脑、虚拟机等低配环境也同样顺手。</p>
  <p>
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark.png" />
      <source media="(prefers-color-scheme: light)" srcset="assets/search-light.png" />
      <img src="assets/search-dark.png" width="680" alt="Flint search" />
    </picture>
  </p>
</div>

## 特性

- **原生、轻量、不挑硬件**：Rust 原生编译的单个程序（下载包约 6 MB），没有 Electron 或浏览器运行时；空闲时不重绘、低内存占用、即按即应。纯 CPU 渲染意味着主力机上不抢显存、少踩显卡驱动坑，没有 GPU 加速的老旧电脑、虚拟机和云桌面也能流畅运行。
- **搜索与切窗**：扫描 `.desktop` 应用与真实图标，支持应用名、命令、全拼及拼音首字母模糊匹配，按使用频率排序；回车优先切回已打开的窗口，避免重复启动，`Shift+Enter` 强制新开实例。
- **剪贴板历史**：按 `Ctrl+Shift+V`（或搜索 `cb` / `剪贴板`）查看文本、链接、代码与 PNG 图片记录，支持双栏预览、分类过滤、固定与去重，自动跳过密码管理器敏感项。
- **常驻即用**：单实例常驻系统托盘，支持浅/深色主题、自定义全局快捷键、XDG 开机自启，以及感知系统代理的 GitHub Releases 检查更新与热重启升级。

## 安装

预编译包支持 Linux `x86_64`，向下兼容至 `glibc 2.28+`（从 RHEL / AlmaLinux / Rocky 8、Debian 10、Ubuntu 18.10 到各类最新发行版均可直接运行）。全局快捷键、窗口切回与剪贴板监听目前基于 X11。

### 用户目录安装（推荐，免 sudo，支持应用内更新）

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
| `Ctrl+Shift+V` | 打开或关闭剪贴板历史（剪贴板内 `Ctrl+P` 固定、`Ctrl+D` 删除、`Tab` 切分类） |
| `Ctrl+,` | 打开或关闭设置 |
| `Ctrl+R` | 重新扫描应用与图标 |
| `Esc` | 清空输入、返回或隐藏 |
| `Ctrl+Q` | 退出 |

## 剪贴板与设置

按 `Ctrl+Shift+V`（或在搜索框输入 `cb` / `剪贴板`）打开剪贴板历史，按 `Ctrl+,` 进入设置：

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/clipboard-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/clipboard-light.png" />
    <img src="assets/clipboard-dark.png" width="680" alt="Flint clipboard" />
  </picture>
  <br /><br />
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/settings-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/settings-light.png" />
    <img src="assets/settings-dark.png" width="680" alt="Flint settings" />
  </picture>
</div>

## 参考

- 代码实现：[cpui](https://github.com/DEEIX-AI/cpui)、[Winc](https://github.com/DEEIX-AI/Winc)
- 界面与交互：[Tinycast](https://github.com/abue-ammar/tinycast)、[Switchblade](https://github.com/anomalyco/switchblade)
