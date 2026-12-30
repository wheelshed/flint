<div align="center">
  <img src="assets/flint.svg" width="72" height="72" alt="Flint logo" />
  <h1>Flint</h1>
  <p>更轻、更快的 Linux 桌面启动器，基于 <a href="https://github.com/DEEIX-AI/cpui">CPUI</a> 纯 CPU 渲染。</p>
  <p>
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark.png" />
      <source media="(prefers-color-scheme: light)" srcset="assets/search-light.png" />
      <img src="assets/search-dark.png" width="680" alt="Flint search" />
    </picture>
  </p>
</div>

## 特性

- **轻量原生**：Rust 单文件编译（安装包约 6 MB），纯 CPU 渲染、无浏览器运行时，主力机与无 GPU 低配环境都能流畅运行。
- **搜索与切窗**：模糊匹配应用名、命令与拼音，按频率排序；回车优先切回已开窗口，`Shift+Enter` 新开实例。
- **剪贴板历史**：记录文本、链接、代码与 PNG 图片，支持双栏预览、分类过滤与固定，自动跳过密码管理器。
- **常驻即用**：单实例托盘运行，支持浅/深色主题、自定义热键、开机自启与感知代理的内置更新。

## 安装

```bash
curl -fsSL https://raw.githubusercontent.com/wheelshed/flint/main/install.sh | sh
```

卸载运行 `~/.local/bin/flint --uninstall`。也提供 `.rpm` 与 `.tar.gz` 预编译包，见 [Releases](https://github.com/wheelshed/flint/releases/latest)。

预编译包支持 Linux `x86_64`（`glibc 2.28+`）；全局快捷键、窗口切回与剪贴板监听基于 X11。

## 快捷键

| 按键 | 作用 |
| --- | --- |
| `Alt+Space` | 唤起 / 隐藏窗口（可在设置中修改） |
| `↑` / `↓`、`Ctrl+P` / `Ctrl+N`、`Ctrl+K` / `Ctrl+J` | 上下选择 |
| `Enter` / `Shift+Enter` | 打开或切回已开窗口 / 强制新开 |
| `Ctrl+Backspace`、`Alt+Backspace`、`Ctrl+W` | 删除前一个词 |
| `Ctrl+Delete` / `Ctrl+U` / `Ctrl+L` | 删除后一个词 / 清空至行首 / 全选 |
| `Ctrl+Shift+V` | 打开或关闭剪贴板历史（内含 `Ctrl+P` 固定、`Ctrl+D` 删除、`Tab` 切分类） |
| `Ctrl+,` | 打开或关闭设置 |
| `Ctrl+R` | 重新扫描应用与图标 |
| `Esc` | 清空输入、返回或隐藏 |
| `Ctrl+Q` | 退出 |

## 剪贴板与设置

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

- 代码实现：[CPUI](https://github.com/DEEIX-AI/cpui)、[Winc](https://github.com/DEEIX-AI/Winc)
- 界面与交互：[Tinycast](https://github.com/abue-ammar/tinycast)、[Switchblade](https://github.com/anomalyco/switchblade)

## 协议

[Apache-2.0](LICENSE)
