# Queen's Domain 存档编辑器

[English](README.md) | 简体中文

适用于 Windows/Linux 的本地桌面存档编辑器。存档只在本机读取和写入，不会上传。

## 当前功能

- 打开 `World*.sav`，验证 GVAS 格式与无损往返能力。
- 查看/编辑背包物品数量，包括将已存在的 0 数量条目改为拥有。
- 从游戏 `.pak` 文件载入物品名称，并按名称搜索、添加对应物品。
- 也可在高级选项中手动输入 `/Game/Items/...` 资源路径。
- 编辑已有武器等级。
- 设置三个饰品槽、三个投掷武器槽和三个主武器槽；装备物品会自动加入背包。
- 编辑已解锁传送点、已收集笔记和已访问存档点；可从本机游戏 PAK 添加尚未记录的条目。
- 未识别的世界进度路径和笔记数组中的 `"None"` 占位值会保留。
- 部分存档槽可能不包含全部世界进度字段。缺少的字段会保留原样，并在界面中标记为不可用，不会再阻止存档打开。
- 导出到新文件，并重新解析校验；不会覆盖源存档或已存在的目标文件。

目前可编辑背包、武器等级、九个装备槽及上述三类世界进度。其他存档字段、`Challenges` 和成就尚未支持。

## 使用

1. 关闭游戏，避免它在运行时覆盖存档。
2. 运行本工具，打开 `World0.sav` 或其他 `World*.sav`。
3. 点击“Load Game Data...”，选择游戏安装目录下 `QueensDomain/Content/Paks/QueensDomain-WindowsNoEditor.pak`，即可按名称搜索物品，并载入可编辑的世界进度条目。
4. 修改物品数量、武器等级、装备槽，或在“World Progress”页勾选想要解锁/收集/访问的条目。
5. 点击“Save As...”，可选择任意文件夹导出一个新的 `.sav` 文件。
6. 先备份存档目录，再用导出的文件替换对应 `World*.sav`；首次测试建议保留原始文件和备份。
7. 如果 Steam Cloud 提示冲突，选择保留刚导出的本地存档。

存档常见位置：

- Windows：`%LOCALAPPDATA%\QueensDomain\Saved\SaveGames\<SteamID>\`
- Steam/Proton：`~/.local/share/Steam/steamapps/compatdata/1799840/pfx/drive_c/users/steamuser/AppData/Local/QueensDomain/Saved/SaveGames/<SteamID>/`

部分 Steam 安装位置不同，按实际 Steam library 路径查找。

## 构建

需要 Rust stable 工具链及可用的图形桌面环境：

```sh
cd QD
cargo run --release
```

首次构建会从 crates.io 下载 Rust 依赖。Linux 桌面可能还需要系统的 X11/Wayland 图形库。

## 存档安全与兼容性

工具使用 `uesave` 读取和写入 UE4 GVAS。无法逐字节无损往返、关键字段格式不符或导出校验失败时会报错停止，不会修改源存档。“Save As...”可以将文件导出到任意文件夹；编辑器只会写入新的 `.sav` 文件，目标路径已存在时不会覆盖。

物品按游戏内部资源路径标识。按名称搜索时，编辑器从本地游戏 `.pak` 中读取物品数据和名称字符串，并将选中名称映射到存档所需的准确资源路径；不依赖 wiki 名称猜测。也可在高级选项中输入资源路径。

## 来源与许可

存档字段和资源路径的研究参考了 [Skryvvara/qd-tools](https://github.com/Skryvvara/qd-tools) 的 `qd-save-report`（MIT）；GVAS 读写由 [trumank/uesave](https://github.com/trumank/uesave) 提供（MIT）。第三方代码未复制进本工具，具体依赖与版本记录于 `Cargo.lock`。
