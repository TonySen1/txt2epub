# TXT to EPUB

把纯文本小说转成 EPUB 3 的桌面工具：Rust 核心 + GPUI 界面。

<img width="1120" height="750" alt="t2e" src="https://github.com/user-attachments/assets/0a7a720c-06b4-4577-806a-4a34dd1a389e" />

界面只有一个任务，所以只回答三件事——文件是什么、章节结构对不对、要不要开始转换。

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

常用参数：`--cover` 生成封面，`--indent 2` 首行缩进（em），`--no-justify` 关闭两端对齐，
`--max-chars 40000` 单章上限，`--by-size` 不识别标题按字数分卷，`--pattern '^第.{1,4}章'` 自定义标题正则。

## 桌面界面

```powershell
cargo run --offline -p t2e-app            # 空态启动
cargo run --offline -p t2e-app -- book.txt   # 预载文件
```

拖入 .txt（窗口任意位置放下即可）或点「打开 TXT」；左侧显示章节结构与排版预览，右侧调整元数据、章节识别、排版与封面，转换过程在状态栏实时显示进度。窗口最小尺寸 960×620。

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

## 许可证

本项目采用 **GNU General Public License v3.0**（GPL-3.0-only），协议全文见 [LICENSE](LICENSE)。

如需在闭源产品中使用本项目代码，需联系作者获取另行授权。
