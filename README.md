# TXT to EPUB

把纯文本小说转成 EPUB 3 的桌面工具：Rust 核心 + GPUI 界面。

界面只有一个任务，所以只回答三件事——文件是什么、章节结构对不对、要不要开始转换。

## 架构

```
crates/
  t2e-core/   转换核心（无 UI 依赖，可单独复用）
  t2e-cli/    命令行工具 txt2epub.exe
  t2e-app/    GPUI 桌面界面
```

核心是一条单向流水线，每层只依赖上一层：

1. `encoding` 解码：BOM 优先 → UTF-16 零字节启发 → 严格 UTF-8 校验 → chardetng 统计推测（GB18030/Big5 兜底）。
2. `text` 规范化：统一换行、清行首空白、识别硬折行（长度直方图）、剔除页码/站点尾巴、识别分隔线。
3. `chapter` 结构识别：候选标题规则引擎（第 N 章 / 卷 / 楔子 / 番外 / Chapter N / 数字标题）→ 文档级校验（目录语义判据、“目录”标签行剔除、数字标题需成段）→ 分卷与切分（短章并入上限 1/4、超长章按段落切成“（一）（二）”）。
4. `epub` 打包：自带 ZIP 容器（mimetype 首条且存储、deflate 正文、CRC32），输出 `container.xml` / `content.opf` / `nav.xhtml` / `toc.ncx` / `book.css` / 每章 XHTML。
5. `cover` 封面：1200×1800 纸质扉页 SVG（纸色底 + 单条砖红横线 + 宋体书名 + 雅黑作者），用 resvg 栅格化为 PNG；字体缺失时优雅跳过。

`Document` 是门面：`load → outline → preview → convert`，转换状态通过 `Progress` 回调上报，`cancel` 模块提供进程级取消。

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

## 验证情况

- `cargo test --offline`：核心 19 项 + 应用 5 项（含"读文件 → 识别章节 → 写 EPUB"端到端）全部通过。
- UTF-8 与 GB18030 两份 30 章样本均识别为 30 章，目录与页码标记被剔除，GBK 样本解出的正文与 UTF-8 版一致。
- 生成的 EPUB 用 Python 校验：mimetype 为 zip 第一条且未压缩、`content.opf` / `nav.xhtml` / `toc.ncx` 均可被 XML 解析、manifest 条目全部存在、nav 链接数与 spine 章节数一致。
- release 版界面用 PrintWindow 截图核对：空态与载入态均正常渲染，无布局溢出。

## 许可证

本项目采用 **GNU General Public License v3.0**（GPL-3.0-only），协议全文见 [LICENSE](LICENSE)。

这是一份**传染性（copyleft）**开源协议，与 MIT 之类的宽松协议不同，使用时请注意：

- 你可以自由使用、修改、分发本软件，商业使用也不受限制。
- 一旦你分发本软件或其衍生作品（含修改版、集成本项目代码的软件），**整体必须以 GPL-3.0 开源并提供完整源码**，不能改成闭源分发。
- 分发时须保留版权声明与协议文本，并说明你做了哪些修改。
- 仅在自己内部使用、不分发，则不触发开源义务。
- 本软件按"现状"提供，不附带任何担保。

如需在闭源产品中使用本项目代码，需联系作者获取另行授权。