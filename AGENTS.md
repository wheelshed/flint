# Flint

- **目标**：Linux `x86_64`（`glibc 2.28+`、X11、`fcitx`、无 GPU 云桌面），产物 `.tar.gz` / `.rpm`；仅发 `0.x.0` 版本。
- **视觉验收**：改动 UI 必须以 `1×` + `Noto Sans CJK` 渲染核验；通过后再刷新 `2×` `assets/*.png` 供 README 展示。
  ```bash
  FLINT_AUDIT_ONLY=1 FLINT_FONT="$HOME/.cache/wheelshed-audit-fonts/NotoSansCJKsc-Regular.otf" \
    FLINT_EXTRA_PREVIEWS=/tmp/flint-1x-audit cargo test export_assets_and_previews -- --ignored --nocapture
  ```
- **提交前**：`cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test`
