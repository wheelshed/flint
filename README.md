<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/flint-dark.svg" />
    <img src="assets/flint.svg" width="72" height="72" alt="Flint" />
  </picture>
  <h1>Flint</h1>
  <p>更轻、更快的 Linux 桌面启动器，基于 <a href="https://github.com/DEEIX-AI/cpui">CPUI</a> 纯 CPU 渲染。</p>
  <p>
    <a href="https://github.com/wheelshed/flint/actions/workflows/ci.yml"><img src="https://github.com/wheelshed/flint/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License" /></a>
    <a href="https://github.com/wheelshed/flint/releases/latest"><img src="https://img.shields.io/github/v/release/wheelshed/flint?color=orange" alt="Release" /></a>
  </p>
  <p>
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/search-dark.png" />
      <source media="(prefers-color-scheme: light)" srcset="assets/search-light.png" />
      <img src="assets/search-dark.png" width="680" alt="Flint 应用搜索" />
    </picture>
  </p>
</div>

## 特点

- **原生**：Rust 单文件编译，不依赖 Electron 或浏览器运行时；全局快捷键、窗口切回、系统托盘与剪贴板均直接调用系统接口。
- **轻量**：预编译压缩包约 6 MB，纯 CPU 渲染、不占显存、不依赖 GPU 加速，主力机与无 GPU 低配环境都能流畅运行。
- **快搜与切窗**：扫描 `.desktop` 应用与真实图标，支持应用名、命令、全拼及首字母模糊匹配并按频率排序；回车优先切回最近活跃窗口，`Shift+Enter` 强制新开实例。
- **剪贴板历史**：记录文本、链接、代码与 PNG 图片，支持双栏预览、分类过滤、固定与去重，自动跳过密码管理器与常见密钥。
- **常驻即用**：单实例常驻托盘，支持浅/深色主题、自定义热键、XDG 开机自启，以及感知系统代理的 GitHub Releases 内置更新。

## 安装

```bash
curl -fsSL https://raw.githubusercontent.com/wheelshed/flint/main/install.sh | sh
```

卸载运行 `~/.local/bin/flint --uninstall`。也提供 `.rpm` 与 `.tar.gz` 预编译包，见 [Releases](https://github.com/wheelshed/flint/releases/latest)。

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

## 界面

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/clipboard-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/clipboard-light.png" />
    <img src="assets/clipboard-dark.png" width="680" alt="Flint 剪贴板历史" />
  </picture>
  <br /><br />
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/settings-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset="assets/settings-light.png" />
    <img src="assets/settings-dark.png" width="680" alt="Flint 设置" />
  </picture>
</div>

## 平台

| 平台 | 最低要求 | 说明 |
| --- | --- | --- |
| Linux `x86_64` | `glibc 2.28+` | 已验证；全局快捷键、窗口切回与剪贴板监听基于 X11 |

## 鸣谢

Flint 的代码实现与界面交互参考了以下项目：

- [CPUI](https://github.com/DEEIX-AI/cpui)
- [Winc](https://github.com/DEEIX-AI/Winc)
- [Tinycast](https://github.com/abue-ammar/tinycast)
- [Switchblade](https://github.com/anomalyco/switchblade)

## 许可

采用 [Apache License 2.0](LICENSE) 许可。
