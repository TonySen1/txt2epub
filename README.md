

## TXT to EPUB

一款现代化界面的把纯文本小说转成 EPUB 3 的桌面工具：Rust 核心 + GPUI 界面。

<img width="1120" height="719" alt="t2e" src="https://github.com/user-attachments/assets/6a5de894-2e00-46fe-b4d4-836b1eea0c68" />


## 架构

```
crates/
  t2e-core/   转换核心（无 UI 依赖，可单独复用）
  t2e-cli/    命令行工具 txt2epub.exe
  t2e-app/    GPUI 桌面界面
```

## 命令行

```powershell
cargo run --offline -p t2e-cli -- book.txt book.epub --title 书名 --author 作者 --cover
```

常用参数：`--cover` 生成封面，`--cover-image cover.jpg` 用指定图片当封面（PNG/JPEG），`--indent 2` 首行缩进（em），`--no-justify` 关闭两端对齐，
`--max-chars 40000` 单章上限，`--by-size` 不识别标题按字数分卷，`--pattern '^第.{1,4}章'` 自定义标题正则。

## 桌面界面

```powershell
cargo run --offline -p t2e-app            # 空态启动
cargo run --offline -p t2e-app -- book.txt   # 预载文件
```

拖入 .txt（窗口任意位置放下即可）或点「打开 TXT」；左侧显示章节结构与排版预览，右侧调整元数据、章节识别、排版与封面，转换过程在状态栏实时显示进度。窗口最小尺寸 960×620。

- **导入封面**：右栏「元数据」下方的「封面」区可「选择图片…」导入本地 PNG / JPEG 作为封面（原图按原字节嵌入 EPUB，不重编码）；导入的封面优先于「自动生成封面」。格式或体积不合规时在错误条给出原因。
- **更新检测**：启动 6 秒后静默检查一次 GitHub Releases 最新稳定版；结果、当前版本号（如 `v0.1.4`）显示在右下角状态栏。有新版本时显示「有新版本 vX.Y.Z」，点击用系统浏览器打开发布页手动下载；点击版本号可立即重新检查。只做检测，不自动下载或安装。
- **中英切换**：状态栏最右侧的「中 / EN」可即时切换界面语言（中文 / English），无需重启；状态文本、错误提示、更新提示、文件对话框标题与输入框占位一并切换，默认中文，不跨重启记忆。

## 构建

工作区已锁定依赖版本以适配本地 crates 缓存；`gpui-kit 0.9.0` 需要的 `gpui-pre-windows 0.3.11` 通过 `[patch.crates-io]` 指向固定 commit。

```powershell
cargo build --offline --release -p t2e-app
cargo test  --offline
```

产物：`target\release\t2e-app.exe`。

## 已知限制
- 章节识别是启发式规则，遇到排版非常规的文本可用 `--pattern` 指定正则。
- 封面依赖系统中文衬线字体（宋体/思源宋体）；找不到字体时只生成无封面书。
- 导入封面只接受 PNG / JPEG，上限 24 MB；更新检测只查询 GitHub 公共 API，失败时在右下角提示并可重试。

## 许可证

本项目采用 **GNU General Public License v3.0**（GPL-3.0-only），协议全文见 [LICENSE](LICENSE)。

如需在闭源产品中使用本项目代码，需联系作者获取另行授权。
